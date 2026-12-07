use std::collections::BTreeSet;

use procraft_engine::geom::{Homography, Vec2};
use procraft_engine::outside::{At, BYTES, MOST_TILES, Paint, SIDE, Tile, Tiles};

use super::*;

pub enum OutsideTransform<'a> {
    Projective { forward: Homography, back: Homography },
    Mesh(&'a [[f32; 4]]),
}

pub(super) struct Pipelines {
    layout: wgpu::BindGroupLayout,
    pub(super) transform: wgpu::RenderPipeline,
    pub(super) mesh: wgpu::RenderPipeline,
    output: OutputPipelines,
}

pub(super) struct OutputPipelines {
    project: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
}

impl OutputPipelines {
    fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule) -> Self {
        let project = blended_pipeline(
            device,
            None,
            layout,
            shader,
            "off-canvas transform",
            ("vs_transform", "fs_transform_tile"),
            LAYER_FORMAT,
            Some(PREMULTIPLIED_OVER),
        );
        Self { project, mesh: mesh_pipeline(device, None, layout, shader, "vs_mesh_tile") }
    }

    fn plain(device: &wgpu::Device, canvas: &super::Pipelines) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("off-canvas transform"),
            bind_group_layouts: &[Some(&canvas.transform_layout), Some(&canvas.uniform_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("off-canvas transform"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/transform.wgsl").into()),
        });
        Self::new(device, &layout, &shader)
    }
}

pub(crate) fn outside_transform_source() -> String {
    include_str!("../shaders/transform.wgsl")
        .replace("return vec4<f32>(0.0); // off canvas", "return outside_texel(i);")
        + include_str!("../shaders/transform_outside.wgsl")
}

impl Pipelines {
    fn new(device: &wgpu::Device, canvas: &super::Pipelines) -> Self {
        let binding = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("off-canvas tiles"),
            entries: &[
                binding(0, wgpu::TextureSampleType::Float { filterable: false }, wgpu::TextureViewDimension::D2Array),
                binding(1, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2),
            ],
        });
        let pipeline = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("transform with off-canvas tiles"),
            bind_group_layouts: &[Some(&canvas.transform_layout), Some(&canvas.uniform_layout), Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("transform with off-canvas tiles"),
            source: wgpu::ShaderSource::Wgsl(outside_transform_source().into()),
        });
        let transform = blended_pipeline(
            device,
            None,
            &pipeline,
            &shader,
            "transform with off-canvas tiles",
            ("vs_transform", "fs_transform"),
            LAYER_FORMAT,
            Some(PREMULTIPLIED_OVER),
        );
        let mesh = mesh_pipeline(device, None, &pipeline, &shader, "vs_mesh");
        let output = OutputPipelines::new(device, &pipeline, &shader);
        Self { layout, transform, mesh, output }
    }

    fn upload(&self, gpu: &Gpu, paint: &Tiles) -> Result<wgpu::BindGroup, GpuError> {
        let limits = gpu.device.limits();
        let side = SIDE as u32;
        let count = paint.len() as u32;
        // in two pages at least: OpenGL ES makes a texture of one layer a plain 2D one, which an
        // array's view of it then reads as nothing (each page holds half, so little goes unused)
        let most = (limits.max_texture_dimension_2d.min(8192) / side).max(1);
        let per_page = count.div_ceil(2).max(1);
        let across = most.min(per_page);
        let down = per_page.div_ceil(across).min(most);
        let pages = count.div_ceil(across * down).max(2);
        if pages > limits.max_texture_array_layers {
            return Err(GpuError::Failed("too much off-canvas paint for this graphics device".into()));
        }
        let atlas = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("off-canvas source tiles"),
            size: wgpu::Extent3d { width: across * side, height: down * side, depth_or_array_layers: pages },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LAYER_FORMAT,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let slots = (paint.len() * 2).next_power_of_two();
        let wide = slots.min(128);
        let mut keys = vec![[0u32; 4]; slots];
        for (i, (&(x, y), tile)) in paint.iter().enumerate() {
            let rgba = tile.pixels().ok_or_else(|| GpuError::Failed("an off-canvas tile is damaged".into()))?;
            let i = i as u32;
            let (left, top, page) = ((i % across) * side, (i / across % down) * side, i / (across * down));
            gpu.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: left, y: top, z: page },
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                extent(side, side),
            );
            let (x, y) = (x as u32, y as u32);
            let mut slot = ((x >> 7).wrapping_mul(0x9e3779b1) ^ (y >> 7).wrapping_mul(0x85ebca77)) as usize;
            loop {
                slot &= slots - 1;
                if let Some(entry) = keys.get_mut(slot).filter(|entry| matches!(entry, [_, _, _, 0])) {
                    *entry = [x, y, left | top << 16, page + 1];
                    break;
                }
                slot += 1;
            }
        }
        let high = slots / wide;
        let index = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("off-canvas tile index"),
            size: extent(wide as u32, high as u32),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        gpu.write_texture(
            copy_at(&index, 0, 0),
            bytemuck::cast_slice(&keys),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(wide as u32 * 16),
                rows_per_image: Some(high as u32),
            },
            extent(wide as u32, high as u32),
        );
        let atlas = atlas.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let index = index.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("off-canvas source"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&index) },
            ],
        }))
    }
}

impl Canvas {
    fn outside_source_data<'a>(
        &'a self,
        gpu: &Gpu,
        t: &'a Transforming,
    ) -> Result<Option<(&'a Pipelines, &'a wgpu::BindGroup)>, GpuError> {
        let Some(paint) = t.retained.as_ref().filter(|_| !t.masked) else { return Ok(None) };
        let tiles = paint.tiles().map_err(|e| GpuError::Failed(e.to_owned()))?;
        if tiles.is_empty() {
            return Ok(None);
        }
        let pipes = self.pipelines.outside.get_or_init(|| Pipelines::new(&gpu.device, &self.pipelines));
        t.outside
            .get_or_init(|| pipes.upload(gpu, tiles))
            .as_ref()
            .map(|bind| Some((pipes, bind)))
            .map_err(|e| GpuError::Failed(e.to_string()))
    }

    pub(super) fn outside_source<'a>(
        &'a self,
        gpu: &Gpu,
        t: &'a Transforming,
    ) -> Option<(&'a Pipelines, &'a wgpu::BindGroup)> {
        self.outside_source_data(gpu, t).ok().flatten()
    }

    /// A transform that cuts off what it moves past the canvas's edge: the paint its layers kept
    /// off the canvas before goes with it as it ends (undone with it).
    pub fn drop_outside(&mut self) {
        self.outside_changed = self
            .transforming
            .iter()
            .chain(&self.transform_more)
            .filter(|t| t.retained.is_some() && !t.masked)
            .map(|t| (t.layer, None))
            .collect();
    }

    /// The visible result has already been drawn. Only output tiles beyond the canvas are baked here.
    pub fn keep_outside(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        transform: OutsideTransform<'_>,
        resample: Resample,
        visible: IRect,
    ) -> Result<(), GpuError> {
        let mut changed = Vec::new();
        let canvas = self.full();
        let filter = match resample {
            Resample::Nearest => 0.0,
            Resample::Bilinear => 1.0,
            Resample::Bicubic => 2.0,
        };
        let reach = filter as i32;
        let mut mesh = None;
        for t in self.transforming.iter().chain(&self.transform_more) {
            let Some(layer) = doc.layer(t.layer) else { continue };
            let old = t.retained.as_ref().map(|p| p.tiles()).transpose().map_err(|e| GpuError::Failed(e.to_owned()))?;
            let visible = if layer.kind == LayerKind::Mask { canvas } else { visible };
            let mut occupied = Vec::new();
            if !visible.is_empty() {
                occupied.push(visible);
            }
            if !t.masked
                && let Some(paint) = old
            {
                occupied.extend(paint.values().map(Tile::bounds));
            }
            let mut tiles = BTreeSet::new();
            for area in occupied.into_iter().map(|r| grow(r, reach)) {
                match transform {
                    OutsideTransform::Projective { forward, .. } => {
                        let points = corners(area);
                        let [_, _, _, _, _, _, g, h, i] = forward.to_f32();
                        let w = points.map(|p| g * p.x + h * p.y + i);
                        if w.iter().any(|&v| v > 0.0) && w.iter().any(|&v| v <= 0.0) {
                            return Err(GpuError::Failed(
                                "the transform sends part of the paint beyond finite coordinates".into(),
                            ));
                        }
                        let [Some(a), Some(b), Some(c), Some(d)] = points.map(|p| forward.apply(p)) else {
                            return Err(GpuError::Failed(
                                "the transform sends part of the paint beyond finite coordinates".into(),
                            ));
                        };
                        add_tiles(&mut tiles, bounds([a, b, c, d]), canvas)?;
                    }
                    OutsideTransform::Mesh(vertices) => {
                        for [a, b, c] in vertices.as_chunks::<3>().0 {
                            if let Some(target) = mesh_bounds(area, [*a, *b, *c]) {
                                add_tiles(&mut tiles, target, canvas)?;
                            }
                        }
                    }
                }
            }
            if tiles.is_empty() {
                if old.is_some() && !t.masked {
                    changed.push((t.layer, None));
                }
                continue;
            }

            let device = &gpu.device;
            let mesh = match transform {
                OutsideTransform::Mesh(vertices) if !vertices.is_empty() && !tiles.is_empty() => {
                    Some(mesh.get_or_insert_with(|| {
                        let bytes = bytemuck::cast_slice(vertices);
                        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("off-canvas warp"),
                            size: bytes.len() as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        gpu.queue.write_buffer(&buffer, 0, bytes);
                        (buffer, vertices.len() as u32)
                    }))
                }
                _ => None,
            };
            let source = self.outside_source_data(gpu, t)?;
            let (output, bind) = match source {
                Some((pipes, bind)) => (&pipes.output, Some(bind)),
                None => (
                    self.pipelines.outside_output.get_or_init(|| OutputPipelines::plain(device, &self.pipelines)),
                    None,
                ),
            };
            let pipeline = if mesh.is_some() { &output.mesh } else { &output.project };
            let old = old.filter(|_| t.masked);
            let kept = old.cloned().unwrap_or_default();
            if kept.keys().chain(&tiles).collect::<BTreeSet<_>>().len() > MOST_TILES {
                return Err(GpuError::Failed("the transform would put too much paint outside the canvas".into()));
            }
            let tiles: Vec<_> = tiles.into_iter().collect();
            let pending = Arc::new(Paint::pending(tiles.len()));
            let finish = Arc::clone(&pending);
            let (send, receive) = mpsc::sync_channel(4);
            std::thread::Builder::new()
                .name("off-canvas paint".into())
                .spawn(move || {
                    // (finished even if reading back fails outright: the layer's paint waits on it)
                    let packed =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| collect_tiles(kept, canvas, receive)))
                            .unwrap_or_else(|_| Err(GpuError::Failed("reading off-canvas paint back stopped".into())));
                    finish.finish(packed.map_err(|e| e.to_string()));
                })
                .map_err(|e| GpuError::Failed(e.to_string()))?;
            let [a, b, c, d, e, f, g, h, i] = match transform {
                OutsideTransform::Projective { back, .. } => back.to_f32(),
                OutsideTransform::Mesh(_) => [0.0; 9],
            };
            for batch in tiles.chunks(16) {
                let side = SIDE as u32;
                let rows = side * batch.len() as u32;
                let target = texture(gpu, "off-canvas result", side, rows, LAYER_FORMAT);
                let view = target.create_view(&wgpu::TextureViewDescriptor::default());
                let (buffer, uniforms) = uniforms(device, &self.pipelines.uniform_layout, batch.len() as u64);
                let mut data = UniformData::default();
                let mut encoder = device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("keep off-canvas paint") });
                {
                    let mut pass = render_pass(
                        &mut encoder,
                        "keep off-canvas paint",
                        &view,
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    );
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &t.bind, &[]);
                    if let Some(bind) = bind {
                        pass.set_bind_group(2, bind, &[]);
                    }
                    for (n, &(x, y)) in batch.iter().enumerate() {
                        let top = (side as usize * n) as f32;
                        let offset = data.push(&TransformUniform {
                            r0: [a, b, c, 0.0],
                            r1: [d, e, f, 0.0],
                            r2: [g, h, i, 0.0],
                            p: [filter, self.width as f32, self.height as f32, if t.masked { 1.0 } else { 0.0 }],
                            tile: [x as f32, y as f32, side as f32, top],
                        });
                        pass.set_viewport(0.0, top, side as f32, side as f32, 0.0, 1.0);
                        pass.set_bind_group(1, &uniforms, &[offset]);
                        if let Some((vertices, n)) = &mesh {
                            pass.set_vertex_buffer(0, vertices.slice(..));
                            pass.draw(0..*n, 0..1);
                        } else {
                            pass.draw(0..3, 0..1);
                        }
                    }
                }
                gpu.queue.write_buffer(&buffer, 0, &data.data);
                gpu.queue.submit([encoder.finish()]);
                send.send((batch.to_vec(), start_reading(gpu, &target, side, rows)))
                    .map_err(|e| GpuError::Failed(e.to_string()))?;
            }
            changed.push((t.layer, Some(pending)));
        }
        self.outside_changed = changed;
        Ok(())
    }
}

fn collect_tiles(
    mut kept: Tiles,
    canvas: IRect,
    pending: mpsc::Receiver<(Vec<At>, Readback)>,
) -> Result<Tiles, GpuError> {
    for (batch, read) in pending {
        let rgba = read.pixels()?;
        for (at, bytes) in batch.into_iter().zip(rgba.as_chunks::<BYTES>().0) {
            let mut rgba = bytes.to_vec();
            if let Some(before) = kept.get(&at).and_then(Tile::pixels) {
                over(&mut rgba, &before);
            }
            if let Some(tile) = Tile::new(at, rgba, canvas) {
                kept.insert(at, tile);
            }
        }
    }
    Ok(kept)
}

fn over(moved: &mut [u8], before: &[u8]) {
    for (over, under) in moved.as_chunks_mut::<4>().0.iter_mut().zip(before.as_chunks::<4>().0) {
        let clear = u16::from(255 - over[3]);
        for (over, under) in over.iter_mut().zip(under) {
            *over = over.saturating_add(((u16::from(*under) * clear + 127) / 255) as u8);
        }
    }
}

fn grow(r: IRect, reach: i32) -> IRect {
    IRect::new(
        r.x0.saturating_sub(reach),
        r.y0.saturating_sub(reach),
        r.x1.saturating_add(reach),
        r.y1.saturating_add(reach),
    )
}

fn corners(r: IRect) -> [Vec2; 4] {
    [
        Vec2::new(r.x0 as f32, r.y0 as f32),
        Vec2::new(r.x1 as f32, r.y0 as f32),
        Vec2::new(r.x1 as f32, r.y1 as f32),
        Vec2::new(r.x0 as f32, r.y1 as f32),
    ]
}

fn bounds<const N: usize>(points: [Vec2; N]) -> IRect {
    let (mut left, mut top, mut right, mut bottom) =
        (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in points {
        left = left.min(p.x);
        top = top.min(p.y);
        right = right.max(p.x);
        bottom = bottom.max(p.y);
    }
    IRect::new(left.floor() as i32, top.floor() as i32, right.ceil() as i32, bottom.ceil() as i32)
}

fn mesh_bounds(area: IRect, [a, b, c]: [[f32; 4]; 3]) -> Option<IRect> {
    let source = |[_, _, x, y]: [f32; 4]| Vec2::new(x, y);
    let target = |[x, y, _, _]: [f32; 4]| Vec2::new(x, y);
    (!bounds([source(a), source(b), source(c)]).intersect(area).is_empty())
        .then(|| bounds([target(a), target(b), target(c)]))
}

fn add_tiles(tiles: &mut BTreeSet<At>, r: IRect, canvas: IRect) -> Result<(), GpuError> {
    if r.is_empty() || r.intersect(canvas) == r {
        return Ok(());
    }
    let inside = r.intersect(canvas);
    let parts = if inside.is_empty() {
        [r, IRect::EMPTY, IRect::EMPTY, IRect::EMPTY]
    } else {
        [
            IRect::new(r.x0, r.y0, r.x1, inside.y0),
            IRect::new(r.x0, inside.y1, r.x1, r.y1),
            IRect::new(r.x0, inside.y0, inside.x0, inside.y1),
            IRect::new(inside.x1, inside.y0, r.x1, inside.y1),
        ]
    };
    for part in parts.into_iter().filter(|r| !r.is_empty()) {
        let y0 = part.y0.div_euclid(SIDE);
        let y1 = (part.y1 - 1).div_euclid(SIDE);
        let x0 = part.x0.div_euclid(SIDE);
        let x1 = (part.x1 - 1).div_euclid(SIDE);
        if i64::from(y1 - y0 + 1) * i64::from(x1 - x0 + 1) > MOST_TILES as i64
            || x1 >= i32::MAX / SIDE
            || y1 >= i32::MAX / SIDE
        {
            return Err(GpuError::Failed("the transform would put too much paint outside the canvas".into()));
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                tiles.insert((x * SIDE, y * SIDE));
            }
        }
        if tiles.len() > MOST_TILES {
            return Err(GpuError::Failed("the transform would put too much paint outside the canvas".into()));
        }
    }
    Ok(())
}
