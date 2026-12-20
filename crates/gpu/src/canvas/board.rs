//! The pictures laid in the canvas's space, over the art and anywhere around it (see
//! `procraft_engine::board`), and the box and nodes they are arranged by: drawn by the display in
//! its own pass, over the canvas and under the glass, so a frame with them takes no pass more than
//! one without. They are no part of the composite, so nothing read, saved or exported from the
//! canvas has them.
//!
//! All of it is made only once there is a picture to show: with none, a canvas holds nothing of
//! this and its frames are as they were.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use procraft_engine::document::Document;
use procraft_engine::geom::Affine;

use super::{Canvas, Op, PREMULTIPLIED_OVER, SLOT, Target, UNIFORM_SIZE, ViewLook};
use crate::Gpu;

/// The id the next texture, or set of pictures, takes.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A picture's pixels on the GPU, with its smaller levels.
pub struct BoardTexture {
    bind: wgpu::BindGroup,
    width: u32,
    height: u32,
    bytes: u64,
}

/// What a picture `width` x `height` takes on the GPU with its smaller levels.
pub fn board_texture_bytes(width: u32, height: u32) -> u64 {
    (0..levels_of(width, height)).map(|k| u64::from((width >> k).max(1)) * u64::from((height >> k).max(1)) * 4).sum()
}

fn levels_of(width: u32, height: u32) -> u32 {
    u32::BITS - width.max(height).max(1).leading_zeros()
}

/// `rgba` (`w` x `h`) half as big each way, each pixel the mean of those it covers.
fn halved(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    let row = |y: usize| rgba.get(y * w * 4..(y + 1) * w * 4).unwrap_or_default();
    for y in 0..nh {
        let (a, b) = (row((y * 2).min(h - 1)), row((y * 2 + 1).min(h - 1)));
        for x in 0..nw {
            let (p, q) = ((x * 2).min(w - 1) * 4, (x * 2 + 1).min(w - 1) * 4);
            for c in 0..4 {
                let at = |r: &[u8], i: usize| r.get(i + c).copied().map_or(0, u32::from);
                out.push(((at(a, p) + at(a, q) + at(b, p) + at(b, q) + 2) / 4) as u8);
            }
        }
    }
    out
}

impl BoardTexture {
    /// `rgba` (premultiplied sRGB rows from the top, `width` x `height`) on the GPU; none if it
    /// isn't a picture that size, or is one bigger than the GPU takes. From any thread.
    pub fn new(gpu: &Gpu, width: u32, height: u32, rgba: Vec<u8>) -> Option<BoardTexture> {
        let most = gpu.max_texture_size();
        let fits = width > 0 && height > 0 && width <= most && height <= most;
        if !fits || rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return None;
        }
        let drawing = Drawing::on(gpu);
        let levels = levels_of(width, height);
        let texture = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("board picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (mut w, mut h, mut level) = (width, height, rgba);
        for k in 0..levels {
            if k > 0 {
                level = halved(&level, w as usize, h as usize);
                (w, h) = ((w / 2).max(1), (h / 2).max(1));
            }
            gpu.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: k,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &level,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("board picture"),
            layout: &drawing.sampled,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&drawing.sampler) },
            ],
        });
        Some(BoardTexture { bind, width, height, bytes: board_texture_bytes(width, height) })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// What it takes on the GPU.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl std::fmt::Debug for BoardTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardTexture").field("size", &self.size()).finish_non_exhaustive()
    }
}

/// A picture as it shows.
#[derive(Clone, Debug)]
pub struct BoardQuad {
    pub texture: Arc<BoardTexture>,
    /// Its size, its own pixels as it came (its texture may hold it smaller), and the map from
    /// them to canvas pixels.
    pub size: [f32; 2],
    pub place: Affine,
    /// What shows of it: left, top, width and height, shares of it.
    pub crop: [f32; 4],
    pub opacity: f32,
    pub saturation: f32,
}

/// Part of what the pictures are arranged by: a line, or (its ends together) a disc, with a rim of
/// another colour. Target pixels; colours sRGB with their alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardMark {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub half: f32,
    pub rim: f32,
    pub colour: [f32; 4],
    pub rim_colour: [f32; 4],
}

/// The pictures a canvas shows over itself, bottom first, ready to draw.
pub struct BoardShown {
    /// Another for each set made.
    id: u64,
    quads: Vec<BoardQuad>,
    buffer: wgpu::Buffer,
}

impl std::fmt::Debug for BoardShown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardShown").field("id", &self.id).field("quads", &self.quads).finish_non_exhaustive()
    }
}

impl BoardShown {
    /// `quads` ready to draw; none without any.
    pub fn new(gpu: &Gpu, quads: Vec<BoardQuad>) -> Option<Arc<BoardShown>> {
        if quads.is_empty() {
            return None;
        }
        let instances: Vec<[f32; 16]> = quads
            .iter()
            .map(|q| {
                let m = q.place;
                let whole = [q.texture.width as f32, q.texture.height as f32] == q.size;
                let ([w, h], [x, y, cw, ch]) = (q.size, q.crop);
                let shows = [q.opacity, q.saturation, if whole { 1.0 } else { 0.0 }, 0.0];
                let [o, s, f, z] = shows;
                [m.a, m.b, m.c, m.d, m.e, m.f, w, h, x, y, cw, ch, o, s, f, z]
            })
            .collect();
        let buffer = super::buffer_init(&gpu.device, "board pictures", bytemuck::cast_slice(&instances), INSTANCES);
        Some(Arc::new(BoardShown { id: NEXT.fetch_add(1, Ordering::Relaxed), quads, buffer }))
    }

    pub fn quads(&self) -> &[BoardQuad] {
        &self.quads
    }
}

const INSTANCES: wgpu::BufferUsages = wgpu::BufferUsages::VERTEX.union(wgpu::BufferUsages::COPY_DST);
const INSTANCE: u64 = size_of::<[f32; 16]>() as u64;

/// What the shader is told of the view (`BoardView` in board.wgsl).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    m0: [f32; 4],
    m1: [f32; 4],
    size: [f32; 4],
    c: [[f32; 4]; 3],
    l: [[f32; 4]; 3],
}

const _: () = assert!(size_of::<ViewUniform>() as u64 <= UNIFORM_SIZE);

/// How the pictures are drawn on a device, for every canvas on it: made as the first is.
pub(crate) struct Drawing {
    device: wgpu::Device,
    module: wgpu::ShaderModule,
    sampled: wgpu::BindGroupLayout,
    uniform: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pictures: wgpu::PipelineLayout,
    marks: wgpu::PipelineLayout,
    made: Mutex<Vec<(wgpu::TextureFormat, wgpu::RenderPipeline, wgpu::RenderPipeline)>>,
}

impl Drawing {
    /// Those for `gpu`'s device, made the first time they are asked for.
    fn on(gpu: &Gpu) -> Arc<Drawing> {
        Arc::clone(gpu.board.get_or_init(|| Arc::new(Drawing::new(&gpu.device))))
    }

    fn new(device: &wgpu::Device) -> Drawing {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("board"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/board.wgsl").into()),
        });
        let sampled = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("board picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let uniform = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("board view"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(UNIFORM_SIZE),
                },
                count: None,
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("board picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let pictures = layout("board pictures", &[Some(&uniform), Some(&sampled)]);
        let marks = layout("board marks", &[Some(&uniform)]);
        let made = Mutex::new(Vec::new());
        Drawing { device: device.clone(), module, sampled, uniform, sampler, pictures, marks, made }
    }

    /// The pictures' pipeline and the marks' for a target of `format`.
    fn pipelines(
        &self,
        cache: Option<&wgpu::PipelineCache>,
        format: wgpu::TextureFormat,
    ) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, pictures, marks)) = made.iter().find(|(f, ..)| *f == format) {
            return (pictures.clone(), marks.clone());
        }
        let pipeline = |label, layout: &wgpu::PipelineLayout, (vs, fs): (&str, &str)| {
            crate::render_pipeline(
                &self.device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &self.module,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: INSTANCE,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![
                                0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4
                            ],
                        })],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &self.module,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(PREMULTIPLIED_OVER),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache,
                },
            )
        };
        let pictures = pipeline("board picture", &self.pictures, ("vs_picture", "fs_picture"));
        let marks = pipeline("board mark", &self.marks, ("vs_mark", "fs_mark"));
        made.push((format, pictures.clone(), marks.clone()));
        (pictures, marks)
    }
}

/// Where the pictures are drawn in a render: each with a view of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Where {
    /// The target itself, the marks over them.
    Display = 0,
    /// The small scene the panels' glass blurs, and the windows'.
    Panels = 1,
    Windows = 2,
}

/// What a canvas holds to draw its pictures, while it has any.
#[derive(Default)]
pub(super) struct BoardDraw {
    shown: Option<Arc<BoardShown>>,
    /// sRGB to the colours of what they are drawn on, a matrix in linear light (none: the same).
    convert: Option<[[f32; 3]; 3]>,
    marks: Vec<BoardMark>,
    marks_buffer: Option<wgpu::Buffer>,
    views: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    /// Each view as it was last sent (see [`Where`]): the same again isn't, so a frame of a stroke
    /// sends nothing for them.
    sent: [Option<ViewUniform>; 3],
    /// The pipelines for the format last drawn on.
    pipelines: Option<(wgpu::TextureFormat, wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

impl BoardDraw {
    /// The set of pictures shown, to tell the glass over them from one over others (0: none).
    pub(super) fn id(&self) -> u64 {
        self.shown.as_ref().map_or(0, |s| s.id)
    }

    /// Draws them in `pass`, a target of the format they were made ready for, as seen at `place`
    /// (see [`Canvas::board_ready`]).
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, place: Where) {
        let (Some((_, pictures, marks)), Some((_, views))) = (&self.pipelines, &self.views) else { return };
        let offset = (place as u64 * SLOT) as u32;
        if let Some(shown) = &self.shown {
            pass.set_pipeline(pictures);
            pass.set_bind_group(0, views, &[offset]);
            for (at, quad) in (0u64..).zip(&shown.quads) {
                pass.set_bind_group(1, &quad.texture.bind, &[]);
                // (a slice of its own each: OpenGL ES draws no instances but from the first)
                pass.set_vertex_buffer(0, shown.buffer.slice(at * INSTANCE..(at + 1) * INSTANCE));
                pass.draw(0..6, 0..1);
            }
        }
        if place == Where::Display
            && let Some(buffer) = self.marks_buffer.as_ref().filter(|_| !self.marks.is_empty())
        {
            let n = self.marks.len();
            pass.set_pipeline(marks);
            pass.set_bind_group(0, views, &[offset]);
            pass.set_vertex_buffer(0, buffer.slice(..n as u64 * INSTANCE));
            pass.draw(0..6, 0..n as u32);
        }
    }
}

impl Canvas {
    /// The pictures shown over the canvas from the next render on (none: none), `convert` taking
    /// sRGB to the target's colours. On every target until told otherwise, so told before each.
    pub fn set_board(&mut self, shown: Option<Arc<BoardShown>>, convert: Option<[[f32; 3]; 3]>) {
        self.board.shown = shown;
        self.board.convert = convert;
    }

    /// The box and nodes drawn over the pictures from the next render on, target pixels.
    pub fn set_board_marks(&mut self, gpu: &Gpu, marks: &[BoardMark]) {
        if self.board.marks == marks {
            return;
        }
        self.board.marks = marks.to_vec();
        let instances: Vec<[f32; 16]> = marks
            .iter()
            .map(|m| {
                let ([x0, y0], [x1, y1], [r, g, b, a], [s, t, u, v]) = (m.from, m.to, m.colour, m.rim_colour);
                [x0, y0, x1, y1, m.half, m.rim, 0.0, 0.0, r, g, b, a, s, t, u, v]
            })
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        // the same buffer while they fit it: a box dragged sends a few hundred bytes a frame
        match self.board.marks_buffer.as_ref().filter(|b| b.size() >= bytes.len() as u64) {
            Some(buffer) if !bytes.is_empty() => gpu.queue.write_buffer(buffer, 0, bytes),
            Some(_) => {}
            None if bytes.is_empty() => {}
            None => {
                self.board.marks_buffer = Some(super::buffer_init(&gpu.device, "board marks", bytes, INSTANCES));
            }
        }
    }

    /// The pictures made ready to be drawn at `place` through `to_screen` on `size` pixels of
    /// `target`'s format and colours, before the pass that draws them is begun. Nothing without
    /// any.
    pub(super) fn board_ready(
        &mut self,
        gpu: &Gpu,
        place: Where,
        target: &Target<'_>,
        to_screen: Affine,
        size: (u32, u32),
    ) {
        let marked = place == Where::Display && !self.board.marks.is_empty();
        if self.board.shown.is_none() && !marked {
            return;
        }
        let drawing = Drawing::on(gpu);
        if self.board.pipelines.as_ref().is_none_or(|(format, ..)| *format != target.format) {
            let (pictures, marks) = drawing.pipelines(self.pipelines.cache.as_ref(), target.format);
            self.board.pipelines = Some((target.format, pictures, marks));
        }
        let (buffer, _) = self.board.views.get_or_insert_with(|| super::uniforms(&gpu.device, &drawing.uniform, 3));
        let m = to_screen;
        let row = |r: Option<[f32; 3]>, on: f32| r.map_or([0.0; 4], |[a, b, c]| [a, b, c, on]);
        let convert = self.board.convert;
        let look: Option<ViewLook> = target.look;
        // (its own pixels show as squares only where the target shows it, not in a small scene)
        let crisp = if place == Where::Display { target.crisp_from } else { f32::INFINITY };
        let view = ViewUniform {
            m0: [m.a, m.b, m.c, m.d],
            m1: [
                m.e,
                m.f,
                if target.format.is_srgb() { 1.0 } else { 0.0 },
                if crisp.is_finite() { crisp } else { 1e9 },
            ],
            size: [2.0 / size.0.max(1) as f32, 2.0 / size.1.max(1) as f32, if look.is_some() { 1.0 } else { 0.0 }, 0.0],
            c: [row(convert.map(|c| c[0]), 1.0), row(convert.map(|c| c[1]), 0.0), row(convert.map(|c| c[2]), 0.0)],
            l: look.unwrap_or_default(),
        };
        if let Some(sent) = self.board.sent.get_mut(place as usize)
            && sent.replace(view) != Some(view)
        {
            gpu.queue.write_buffer(buffer, place as u64 * SLOT, bytemuck::bytes_of(&view));
        }
    }

    /// The document's pictures changed since `before` (how it was): an undo step back to it.
    /// Nothing of the canvas's own changes, so its caches stay.
    pub fn record_board(&mut self, before: Document) {
        self.end_stroke();
        self.ops.push(Op::RecordChosen(Box::new(before)));
    }

    /// The history as it will be once the queued work is laid, to tell whether anything was done,
    /// undone or redone since: how many steps undo has, how many redo has, and how many were ever
    /// made.
    pub fn history_at(&self) -> (usize, usize, u64) {
        let ahead = self.history_ahead();
        let queued = self.ops.iter().filter(|op| super::makes_step(op)).count() as u64;
        (ahead.undo, ahead.redo, self.steps_made + queued)
    }

    /// Every document the history keeps, undone or still to undo, and those queued to join it.
    pub fn history_documents(&self) -> impl Iterator<Item = &Document> {
        let queued = self.ops.iter().filter_map(|op| match op {
            Op::Record(d) | Op::RecordChosen(d) => Some(&**d),
            _ => None,
        });
        self.undo.iter().chain(&self.redo).filter_map(|s| s.doc.as_deref()).chain(queued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_s_levels_go_down_to_a_pixel_and_hold_a_third_more() {
        assert_eq!((levels_of(1, 1), levels_of(2048, 3), levels_of(2047, 5)), (1, 12, 11));
        let whole = 2048.0 * 2048.0 * 4.0;
        let held = board_texture_bytes(2048, 2048) as f64;
        assert!(held / whole < 1.334, "{held}");
        // 20 of the largest kept, as the GPU holds them
        println!(
            "20 pictures of 2048 x 2048: {:.0} MB; of 1024: {:.0} MB; of 1000: {:.0} MB",
            20.0 * held / 1e6,
            20.0 * board_texture_bytes(1024, 1024) as f64 / 1e6,
            20.0 * board_texture_bytes(1000, 1000) as f64 / 1e6
        );
    }

    #[test]
    fn a_level_is_the_mean_of_the_one_before() {
        // 2 x 2 of 0, 100, 200 and 255 in red
        let rgba = [[0, 9, 9, 255], [100, 9, 9, 255], [200, 9, 9, 255], [255, 9, 9, 255]].concat();
        assert_eq!(halved(&rgba, 2, 2), [139, 9, 9, 255]);
        // a strip keeps its one pixel across
        assert_eq!(halved(&rgba, 1, 4).len(), 2 * 4);
        assert_eq!(halved(&rgba, 4, 1), [[50, 9, 9, 255], [228, 9, 9, 255]].concat());
    }
}
