//! 3D painting's view of a model: its triangles drawn textured (each part's albedo over its base
//! colour) and lit, seen by a camera orbiting it, into a target with a depth buffer of its own.

use procraft_engine::geom::{IRect, apart};
use procraft_engine::mesh::Mesh;

use crate::canvas::{draw_within, scissor};
use crate::lighting::{CUBE_LEVELS, Lighting};
use crate::{Gpu, GpuError, SelectionLook, SurroundGrid, read_texture};
use procraft_engine::environment::Equirect;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ALBEDO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// A projected stroke's pixels, as a canvas keeps a stroke (on a GPU that can't draw into half
/// floats, 8 bits a channel: it is kept by a blend by max, never built up).
const STROKE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What a layer is drawn into as the camera sees it: as a layer is held.
const SEEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// What coverage carried onto a texture is read back from.
const COVERAGE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Each screen pixel's distance to the nearest surface (on a GPU that can't draw into floats, or
/// reads what it draws into them back as nothing, a float's bytes in 8 bits a channel: see
/// `project.wgsl` and [`distance_format`]).
const DISTANCE: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// How far the distances start: none nearer than this.
const FAR: f32 = 1e30;
/// Where a part's triangles lie in its texture.
const ISLANDS: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// A stroke's grain in a part's texture's space: one grey per texel.
const GRAIN: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// How far past its islands a projected stroke is grown (texels; as the shader's `DILATE`).
const DILATE: i32 = 2;
/// The samples a pixel of the model as it shows takes, its edges the average of theirs (see
/// [`live_samples`]).
const SAMPLES: u32 = 4;
/// How many texels in a row, at most, a pixel of a slanting surface takes the average of.
const ANISOTROPY: u16 = 8;
/// A stroke is carried on again where it reaches in squares of a texture, this many to its side.
const CARRY_TILES: u32 = 64;
/// The most parts of a texture a stroke is carried on again in at once, and the most triangles
/// drawn for them all: past it, once in the rectangle about them.
const CARRY_PARTS: usize = 16;
const CARRY_TRIANGLES: usize = 400_000;
/// How far round what changed on the screen its surfaces are looked for (pixels): what is carried
/// is read between pixels.
const CARRY_ROUND: f32 = 2.0;
/// A stroke's footprint is told in tiles: this many across a texture at most, each a multiple
/// of 8 texels (as the shader's groups are) and 8 at least.
const FOOTPRINT_TILES: u32 = 32;
/// A brush's tiling is in canvas pixels; on a model each pixel counts as this many framing units
/// (the model's largest side counted as 4).
const TILE_UNITS_PER_PIXEL: f32 = 0.00225;

/// What a stroke on a model's colour lays down in its roughness or metalness: the brush's
/// `amount` (0..1), through its `source` if it has one (grey, white taking the amount, made with
/// [`material_source`]), one tile of it every `tile` canvas pixels, seen from the model's three
/// axes: fixed to the model, or (`follows_camera`) to the camera, as a stroke's grain is.
pub struct MaterialLook<'a> {
    pub amount: f32,
    pub source: Option<&'a wgpu::TextureView>,
    pub tile: f32,
    pub follows_camera: bool,
}

/// A stroke's grain on a model: its image (grey, made with [`material_source`]), one tile of it
/// every `tile` canvas pixels, read along the model's three axes, fixed to the model or (as
/// brushes have it unless set otherwise) to the camera.
pub struct GrainLook<'a> {
    pub source: &'a wgpu::TextureView,
    pub tile: f32,
    pub follows_camera: bool,
}

/// A brush's material source (`side` square grey pixels) as [`MaterialLook`] takes it; none if
/// the pixels aren't that size.
pub fn material_source(gpu: &Gpu, side: u32, pixels: &[u8]) -> Option<wgpu::TextureView> {
    (side > 0 && pixels.len() == (side as usize) * (side as usize)).then(|| grey_view(gpu, side, pixels))
}

/// `side` square grey `pixels` as a texture.
fn grey_view(gpu: &Gpu, side: u32, pixels: &[u8]) -> wgpu::TextureView {
    let texture = gpu.texture_with_data(
        &wgpu::TextureDescriptor {
            label: Some("material source"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        pixels,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// A model is framed as if its largest side were this long, seen from this far off, with this
/// field of view (radians) across the screen's shorter side.
const FRAMED_SIDE: f32 = 4.0;
const FRAMED_DISTANCE: f32 = 8.0;
const FIELD_OF_VIEW: f32 = 0.8727;
/// The most lights a model is lit by.
pub const MOST_LIGHTS: usize = 4;
/// The Lighting Studio's camera as it first opens: tilted this far down (radians) and this far
/// back (in the framing's units, the model's largest side counted as 4).
const STUDIO_PITCH: f32 = 0.716;
const STUDIO_DISTANCE: f32 = 22.0;
/// The studio's floor under the model: its radius and a grid cell's side, and each light's cube
/// (framing units).
const FLOOR_RADIUS: f32 = 9.5;
const FLOOR_CELL: f32 = 1.0;
const CUBE_SIDE: f32 = 0.8;

/// A light shining on the model: its place (in the framing's units from the model's middle, along
/// the studio's axes: see [`MeshView::light_turn`]), its colour (linear RGB) and its intensity (0 to 1; its radiance is the
/// intensity^4 x 50 of its colour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub place: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
}

impl Light {
    /// The lights a model starts with: white, one high on the left in front, one high on the right.
    pub const DEFAULTS: [Light; 2] = [
        Light { place: [-2.0, 5.0, 2.0], color: [1.0; 3], intensity: 0.36 },
        Light { place: [3.0, 4.0, 0.0], color: [1.0; 3], intensity: 0.30 },
    ];
}
/// The light of a model before it is given an environment: the same soft grey all round.
const NEUTRAL_LIGHT: f32 = 0.6;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VertexGpu {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    /// Each light's place in the camera's space, and its radiance; how many there are.
    lights: [[f32; 4]; MOST_LIGHTS],
    radiances: [[f32; 4]; MOST_LIGHTS],
    sh: [[f32; 4]; 9],
    params: [f32; 4],
    projection: [f32; 4],
    convert: [[f32; 4]; 3],
    counts: [f32; 4],
    /// The environment's axes from the camera's (rows).
    turn: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct StudioUniform {
    view_proj: [[f32; 4]; 4],
    floor: [f32; 4],
    cubes: [[f32; 4]; MOST_LIGHTS],
    colors: [[f32; 4]; MOST_LIGHTS],
    target: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectUniform {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 4],
    eye: [f32; 4],
    picture: [[f32; 4]; 2],
}

/// What is carried onto a part.
#[derive(Clone, Copy)]
enum Carried<'a> {
    /// A stroke as drawn on the screen.
    Stroke,
    /// Screen coverage, read back as bytes.
    Coverage,
    /// A picture: its pixels from the window's, x then y (a·x + b·y + c).
    Picture([[f32; 3]; 2]),
    /// The layer as seen on the screen, changed there: this was how it looked.
    Laid(&'a wgpu::TextureView),
}

/// A stroke on the screen to carry onto a model (see [`MeshView::carry_stroke`]).
#[derive(Clone, Copy, Debug)]
pub struct StrokeCarry<'a> {
    /// The part it goes on.
    pub part: usize,
    /// The stroke as drawn so far, premultiplied, on a screen of `size`; or with `was`, the
    /// part's layer as the camera sees it, changed since it was `was` ([`MeshView::draw_seen`]).
    pub stroke: &'a wgpu::TextureView,
    pub was: Option<&'a wgpu::TextureView>,
    pub size: (u32, u32),
    /// Where all of it lies on the screen.
    pub bounds: IRect,
    /// Where it has changed since it was last carried; none for a stroke's first time.
    pub fresh: Option<IRect>,
}

/// Where a stroke is carried on, not to all of the texture: `parts` of it (none meeting another),
/// the rest left as it is, or cleared if it is carried `afresh`.
#[derive(Clone, Copy)]
struct Only<'a> {
    parts: &'a [IRect],
    afresh: bool,
}

/// What a camera makes of a model's points: clip space from the model's.
type Seen = [[f32; 4]; 4];
/// Vertices as a camera sees them, and runs of indices, with that camera.
type SeenVertices = (Seen, Vec<[f32; 4]>);
type SeenRuns = (Seen, Vec<std::ops::Range<u32>>);

/// What decides where a stroke on the screen lands: carried on again where only the stroke has
/// changed, all of this is as it was.
#[derive(Clone, PartialEq)]
struct Landing {
    view_proj: Seen,
    size: (u32, u32),
    part: usize,
    painted: Vec<std::ops::Range<u32>>,
    shown: Vec<std::ops::Range<u32>>,
    through: bool,
    within: Option<wgpu::TextureView>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniform {
    /// Grain space from the model's (columns): framing units about its middle, or about the
    /// camera.
    space: [[f32; 4]; 4],
    /// The amount, a source tile's side (grain space units), 1 with a source.
    look: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartUniform {
    base: [f32; 4],
    /// Roughness and metalness, and whether it has a normal map and an occlusion map (1 or 0).
    material: [f32; 4],
}

/// The maps a model's file brings for a part and that are shown as they are (not painted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceMap {
    /// Tangent-space normals (RGB, 0.5 the middle; green up the texture's v).
    Normal,
    /// Ambient occlusion: how much of the environment's light reaches each point (grey).
    Occlusion,
}

/// Where the camera is: turned by `rotation` about `target`, `distance` from it, seeing `fov`
/// (radians) across the screen's shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: [f32; 3],
    /// A unit quaternion (i, j, k, real); unturned, the camera sits on +z looking along -z, up +y.
    pub rotation: [f32; 4],
    pub distance: f32,
    pub fov: f32,
}

impl Orbit {
    /// Facing the model's front (from +z) square on, its middle in the middle, as far back as a
    /// model scaled to a largest side of 4 is seen from 8 off.
    pub fn framing(mesh: &Mesh) -> Orbit {
        let (lo, hi) = mesh.bounds().unwrap_or(([-1.0; 3], [1.0; 3]));
        let target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        Orbit { target, rotation: UNTURNED, distance: FRAMED_DISTANCE * Orbit::unit(mesh), fov: FIELD_OF_VIEW }
    }

    /// The camera turned `yaw` about the upright axis, then tilted `pitch` up (radians).
    pub fn rotation_of(yaw: f32, pitch: f32) -> [f32; 4] {
        quaternion_mul(axis_angle([0.0, 1.0, 0.0], yaw), axis_angle([1.0, 0.0, 0.0], -pitch))
    }

    /// Turns the model under a drag of (`dx`, `dy`) (right and down; any length) by `angle`
    /// radians, like a trackball: about the axis across the drag, the camera the other way.
    pub fn turn(&mut self, dx: f32, dy: f32, angle: f32) {
        let length = (dx * dx + dy * dy).sqrt();
        if !(length > 0.0 && length.is_finite() && angle.is_finite()) {
            return;
        }
        let axis = [dy / length, dx / length, 0.0];
        self.rotation = normalized_quaternion(quaternion_mul(self.rotation, axis_angle(axis, -angle)));
    }

    /// The camera carried `angle` radians round the world's upright axis through the target (the
    /// model seen spinning the other way), as a turntable does.
    pub fn spun(&self, angle: f32) -> Orbit {
        let turn = axis_angle([0.0, 1.0, 0.0], angle);
        Orbit { rotation: normalized_quaternion(quaternion_mul(turn, self.rotation)), ..*self }
    }

    /// The camera's right and up, in the world.
    pub fn right(&self) -> [f32; 3] {
        rotate_by(self.rotation, [1.0, 0.0, 0.0])
    }

    pub fn up(&self) -> [f32; 3] {
        rotate_by(self.rotation, [0.0, 1.0, 0.0])
    }

    /// The model's length that counts as one in framing: its largest side over 4.
    pub fn unit(mesh: &Mesh) -> f32 {
        let (lo, hi) = mesh.bounds().unwrap_or(([-1.0; 3], [1.0; 3]));
        let largest = hi.iter().zip(lo).map(|(h, l)| h - l).fold(0.0f32, f32::max);
        (largest / FRAMED_SIDE).max(1e-6)
    }

    /// The field of view top to bottom on a view `aspect` wide to its height.
    pub fn fov_y(&self, aspect: f32) -> f32 {
        if aspect >= 1.0 { self.fov } else { 2.0 * ((self.fov / 2.0).tan() / aspect.max(1e-3)).atan() }
    }

    /// The line of sight through window point (`x`, `y`) of a `width` × `height` view: from the
    /// camera, along a unit direction.
    pub fn sight(&self, x: f32, y: f32, width: u32, height: u32) -> ([f32; 3], [f32; 3]) {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let aspect = w / h;
        let reach = (self.fov_y(aspect) / 2.0).tan();
        let (across, up) = ((x / w * 2.0 - 1.0) * reach * aspect, (1.0 - y / h * 2.0) * reach);
        let along = rotate_by(self.rotation, [across, up, -1.0]);
        (self.eye(), normalize(along))
    }

    /// The camera's place.
    pub fn eye(&self) -> [f32; 3] {
        let back = rotate_by(self.rotation, [0.0, 0.0, self.distance]);
        let t = self.target;
        [t[0] + back[0], t[1] + back[1], t[2] + back[2]]
    }

    /// Clip space from world space, for a view `aspect` wide to its height.
    pub fn view_proj(&self, aspect: f32) -> [[f32; 4]; 4] {
        let near = (self.distance * 0.01).max(1e-4);
        let far = self.distance * 10.0 + 1.0;
        let aspect = aspect.max(1e-3);
        mul(perspective(self.fov_y(aspect), aspect, near, far), look_at(self.eye(), self.target, self.up()))
    }
}

struct PartGpu {
    first: u32,
    count: u32,
    /// Its own albedo texture, while it shows one given as pixels ([`MeshView::set_albedo`]).
    texture: Option<wgpu::Texture>,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// What it shows: its albedo, its roughness and metalness painted over the material's, and
    /// its normal and occlusion maps.
    views: [wgpu::TextureView; 5],
    /// The normal and occlusion maps, once given.
    maps: [Option<wgpu::Texture>; 2],
    /// The albedo with its smaller levels, once given, so a far or slanting surface shows it
    /// filtered rather than speckled.
    mips: Option<Levels>,
}

/// An albedo's copy with its smaller levels: each level's view, all of them, and the albedo they
/// were last made from.
struct Levels {
    each: Vec<wgpu::TextureView>,
    all: wgpu::TextureView,
    of: Option<wgpu::TextureView>,
}

/// What the model is drawn with beside its target, for a size of it: the depth, and the samples
/// that are averaged into the target (none where a pixel is one sample).
struct Attachments {
    size: (u32, u32),
    depth: wgpu::TextureView,
    samples: Option<wgpu::TextureView>,
}

/// How many samples a pixel of the model takes drawn into `format` on `gpu`: [`SAMPLES`] where it
/// draws and averages that many in the format, with depth; else one. A weak GPU's one too, unless
/// the samples never leave its tiles' own memory: written out and read back, they are four times
/// a frame's bytes.
fn live_samples(gpu: &Gpu, format: wgpu::TextureFormat) -> u32 {
    let flags = |format| gpu.adapter.get_texture_format_features(format).flags;
    samples_of(flags(format), flags(DEPTH), gpu.is_weak(), stays_in_tiles(gpu))
}

fn samples_of(
    colour: wgpu::TextureFormatFeatureFlags,
    depth: wgpu::TextureFormatFeatureFlags,
    weak: bool,
    in_tiles: bool,
) -> u32 {
    use wgpu::TextureFormatFeatureFlags as Flags;
    let drawn = colour.contains(Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE);
    if drawn && depth.contains(Flags::MULTISAMPLE_X4) && (in_tiles || !weak) { SAMPLES } else { 1 }
}

/// Whether what a pass alone uses takes no memory on `gpu` (a tablet's, which draws in tiles).
fn stays_in_tiles(gpu: &Gpu) -> bool {
    gpu.adapter.get_info().transient_saves_memory == Some(true)
}

fn multisample(samples: u32) -> wgpu::MultisampleState {
    wgpu::MultisampleState { count: samples, ..Default::default() }
}

impl Attachments {
    fn new(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat, samples: u32) -> Attachments {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if stays_in_tiles(gpu) {
            usage |= wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        }
        let make = |label, format| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
        };
        Attachments {
            size,
            depth: make("mesh depth", DEPTH),
            samples: (samples > 1).then(|| make("mesh samples", format)),
        }
    }
}

/// A model on the GPU, ready to draw.
pub struct MeshView {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<PartGpu>,
    pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    view_bind: wgpu::BindGroup,
    /// The samples a pixel of it takes as it shows (see [`live_samples`]).
    samples: u32,
    /// The depth and samples for each size the model was last drawn at (the window, and small
    /// under frosted panels).
    attachments: Vec<Attachments>,
    texture_size: u32,
    part_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The model as the CPU keeps it, to tell which texels a projected stroke can reach.
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    triangles: Vec<[u32; 3]>,
    projector: Option<Projector>,
    /// Its vertices as a camera last saw them (clip space), for telling so.
    on_screen: Option<SeenVertices>,
    /// How the stroke being carried on was last carried, and the squares it has reached so far (a
    /// bit each: see [`carry_tiles`]).
    carried: Option<(Landing, Vec<u32>)>,
    /// Strokes are carried on whole each time, and an albedo's levels all made again: for tests
    /// comparing the two.
    carries_whole: bool,
    /// The texels drawn as strokes were carried on and levels made, all told.
    texels_drawn: u64,
    /// What builds the albedos' smaller levels.
    mipper: Option<Mipper>,
    /// What finds which tiles of a texture a stroke reaches.
    footprint: Option<Footprint>,
    /// The same in a fragment pass, on a GPU without compute passes.
    footprint_marks: Option<FootprintMarks>,
    /// The environment it is lit by, and the layout and samplers to bind it with.
    lighting: Lighting,
    view_layout: wgpu::BindGroupLayout,
    cube_sampler: wgpu::Sampler,
    table_sampler: wgpu::Sampler,
    /// The environment drawn behind the model, and how bright the light is taken.
    backdrop: Option<wgpu::RenderPipeline>,
    exposure: f32,
    /// Without the environment behind it, the canvas's surround grid is, if given; and what draws it.
    grid: Option<SurroundGrid>,
    grid_draw: Option<GridDraw>,
    /// The model's middle and the height of its lowest point (the studio's floor), in the world.
    middle: [f32; 3],
    floor: f32,
    /// What draws the Lighting Studio's floor and lights.
    studio_draw: Option<StudioDraw>,
    /// The lights it is lit by (at most [`MOST_LIGHTS`]).
    pub lights: Vec<Light>,
    /// The light (the lights and the environment) stays with the camera as the model is turned:
    /// it shines as it did seen from the studio's camera turned so (a unit quaternion).
    pub light_turn: [f32; 4],
    /// A channel with nothing painted in it.
    blank: wgpu::TextureView,
    /// Each submesh's part and its run of indices, and whether it is hidden.
    submeshes: Vec<(usize, u32, u32)>,
    hidden: Vec<bool>,
    /// The submeshes that take no strokes (see [`MeshView::set_painted`]).
    unpainted: Vec<bool>,
    /// The framing's unit (the model's largest side over 4): the lights stand that far apart.
    unit: f32,
    /// What it draws into.
    format: wgpu::TextureFormat,
    /// The textures' colours to the target's (rows, in linear light), if they differ.
    convert: Option<[[f32; 3]; 3]>,
    pub orbit: Orbit,
    /// Strokes reach every surface under them, not only the nearest.
    pub paint_through: bool,
    /// Strokes reach only this (the selection, in the texture's space) if given.
    pub within: Option<wgpu::TextureView>,
    /// The selection shown on the model, if there is one.
    pub selection: Option<ShownSelection>,
    selection_draw: Option<SelectionDraw>,
}

/// The surround grid's pipeline and its uniform.
struct GridDraw {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GridUniform {
    v0: [f32; 4],
    v1: [f32; 4],
    v2: [f32; 4],
}

impl GridDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> GridDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh surround"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/surround.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh surround"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh surround"),
            size: std::mem::size_of::<GridUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh surround"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh surround"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh surround"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_surround"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_surround"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        GridDraw { pipeline, buffer, bind }
    }
}

/// The Lighting Studio's floor and lights' pipelines and their uniform.
struct StudioDraw {
    floor: wgpu::RenderPipeline,
    cubes: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl StudioDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> StudioDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/studio.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("studio"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio"),
            size: std::mem::size_of::<StudioUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("studio"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str, vs: &str, fs: &str, write: bool, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: multisample(samples),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let floor = pipeline(
            "studio floor",
            "vs_floor",
            "fs_floor",
            false,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let cubes = pipeline("studio lights", "vs_cube", "fs_cube", true, None);
        StudioDraw { floor, cubes, buffer, bind }
    }
}

/// What the distances to the nearest surface are kept in on `gpu`: floats where it draws into them
/// and reads them back as drawn, else 8 bits a channel holding a float's bytes. (On OpenGL ES
/// without filtering for 32-bit floats, as a PowerVR Rogue GE8320's, the floats read as nothing:
/// every surface would seem behind something nearer, and a stroke lay nothing. See
/// `float_reads.rs`.)
fn distance_format(gpu: &Gpu) -> wgpu::TextureFormat {
    if gpu.draws(DISTANCE) && gpu.reads_floats_back(DISTANCE) { DISTANCE } else { wgpu::TextureFormat::Rgba8Unorm }
}

/// What carrying strokes onto the model takes: its pipelines, and the nearest surface's distance
/// for each screen pixel (with a depth buffer to find it), the screen's size.
struct Projector {
    /// What projected strokes and the distances are drawn in here (see [`STROKE`], [`DISTANCE`]).
    stroke_format: wgpu::TextureFormat,
    distance_format: wgpu::TextureFormat,
    distance_pipeline: wgpu::RenderPipeline,
    project_pipeline: wgpu::RenderPipeline,
    picture_pipeline: wgpu::RenderPipeline,
    laid_pipeline: wgpu::RenderPipeline,
    seen_pipeline: wgpu::RenderPipeline,
    seen_hiding_pipeline: wgpu::RenderPipeline,
    islands_pipeline: wgpu::RenderPipeline,
    dilate_pipeline: wgpu::RenderPipeline,
    coverage_pipeline: wgpu::RenderPipeline,
    /// What may be reached when there is no selection: everywhere.
    everywhere: wgpu::TextureView,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    /// What carries a stroke's coverage into a roughness or metalness: its pipeline, the layout
    /// of its look, a uniform for each of the two (so both can be drawn in one submission), the
    /// sources' sampler (tiling) and white for no source.
    material_pipeline: wgpu::RenderPipeline,
    material_layout: wgpu::BindGroupLayout,
    material_uniforms: [wgpu::Buffer; 2],
    source_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    /// What reads a stroke's grain along the model's axes into the texture's space: its pipeline,
    /// the dilation into the grain's own format, its uniform, and the picture it makes (the
    /// texture's size; viewed whole and as an array of one, as a canvas reads grains).
    grain_pipeline: wgpu::RenderPipeline,
    grain_dilate_pipeline: wgpu::RenderPipeline,
    grain_uniform: wgpu::Buffer,
    grain: Option<(wgpu::TextureView, wgpu::TextureView)>,
    screen: Option<(wgpu::Texture, wgpu::TextureView, wgpu::TextureView)>,
    /// The camera and the runs of indices the screen's distances were last found for.
    seen: Option<SeenRuns>,
    /// What clears a part of a projected stroke, before it is projected there again.
    clear_pipeline: wgpu::RenderPipeline,
    /// The stroke as projected, before it is grown past the islands (the texture's size).
    scratch: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Each part's islands, once drawn.
    islands: Vec<Option<(wgpu::Texture, wgpu::TextureView)>>,
}

impl MeshView {
    /// `mesh` on the GPU, each part with an albedo texture `texture_size` square (empty: its base
    /// colour shows, white to begin with), to draw into targets of `format`.
    pub fn new(gpu: &Gpu, mesh: &Mesh, texture_size: u32, format: wgpu::TextureFormat) -> MeshView {
        MeshView::with_samples(gpu, mesh, texture_size, format, live_samples(gpu, format))
    }

    /// [`MeshView::new`] drawing `samples` (1 or 4) a pixel, whatever the GPU does; with 1, its
    /// textures read once a pixel however it slants: for tests.
    #[doc(hidden)]
    pub fn with_samples(
        gpu: &Gpu,
        mesh: &Mesh,
        texture_size: u32,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> MeshView {
        let device = &gpu.device;
        let vertices: Vec<VertexGpu> =
            mesh.vertices.iter().map(|v| VertexGpu { position: v.position, normal: v.normal, uv: v.uv }).collect();
        let indices: Vec<u32> = mesh.triangles.iter().flatten().copied().collect();
        let vertex_buffer = crate::canvas::buffer_init(
            device,
            "mesh vertices",
            bytemuck::cast_slice(&vertices),
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = crate::canvas::buffer_init(
            device,
            "mesh indices",
            bytemuck::cast_slice(&indices),
            wgpu::BufferUsages::INDEX,
        );
        let texture_entry = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh view"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1, wgpu::TextureViewDimension::Cube),
                sampler_entry(2),
                texture_entry(3, wgpu::TextureViewDimension::D2),
                sampler_entry(4),
            ],
        });
        let part_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh part"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                map_entry(3),
                map_entry(4),
                map_entry(5),
                map_entry(6),
            ],
        });
        // nothing painted in a channel: the material's own value shows
        let blank = gpu
            .texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("mesh blank map"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ALBEDO,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                &[0, 0, 0, 0],
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh view"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cube_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("environment radiance"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let table_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("brdf table"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lighting = Lighting::new(gpu, &Equirect::uniform([NEUTRAL_LIGHT; 3]));
        let view_bind = view_bind(device, &view_layout, &view_buffer, &lighting, &cube_sampler, &table_sampler);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mesh albedo"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            // (one where the GPU has none: wgpu sees to it)
            anisotropy_clamp: if samples == 1 || gpu.is_weak() { 1 } else { ANISOTROPY },
            ..Default::default()
        });
        let side = texture_size.clamp(1, gpu.max_texture_size());
        let parts = mesh
            .parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                // the material's own colour, roughness and metalness under what is painted
                let ([r, g, b], roughness, metallic) = mesh.surface(i);
                let uniform = crate::canvas::buffer_init(
                    device,
                    "mesh part",
                    bytemuck::bytes_of(&PartUniform {
                        base: [r, g, b, 1.0],
                        material: [roughness, metallic, 0.0, 0.0],
                    }),
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                // nothing painted yet: its base colour shows through a clear albedo
                let views = [blank.clone(), blank.clone(), blank.clone(), blank.clone(), blank.clone()];
                let bind = part_bind(device, &part_layout, &sampler, &views, &uniform);
                PartGpu {
                    first: (p.first * 3) as u32,
                    count: (p.count * 3) as u32,
                    texture: None,
                    uniform,
                    bind,
                    views,
                    maps: [None, None],
                    mips: None,
                }
            })
            .collect();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(&view_layout), Some(&part_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &crate::lighting::radiance_constants(gpu),
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // the environment behind the model: drawn first, over everything, under the model
        let backdrop = MeshView::backdrop_pipeline(gpu, &view_layout, format, samples);
        MeshView {
            vertices: vertex_buffer,
            indices: index_buffer,
            parts,
            pipeline,
            view_buffer,
            view_bind,
            samples,
            attachments: Vec::new(),
            texture_size: side,
            part_layout,
            sampler,
            positions: mesh.vertices.iter().map(|v| v.position).collect(),
            uvs: mesh.vertices.iter().map(|v| v.uv).collect(),
            triangles: mesh.triangles.clone(),
            projector: None,
            on_screen: None,
            carried: None,
            carries_whole: false,
            texels_drawn: 0,
            mipper: None,
            footprint: None,
            footprint_marks: None,
            lighting,
            view_layout,
            cube_sampler,
            table_sampler,
            backdrop: Some(backdrop),
            exposure: 1.0,
            grid: None,
            grid_draw: None,
            middle: mesh
                .bounds()
                .map_or([0.0; 3], |(lo, hi)| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]),
            floor: mesh.bounds().map_or(-1.0, |(lo, _)| lo[1]),
            studio_draw: None,
            lights: Light::DEFAULTS.to_vec(),
            light_turn: UNTURNED,
            blank,
            submeshes: mesh.submeshes.iter().map(|m| (m.part, (m.first * 3) as u32, (m.count * 3) as u32)).collect(),
            hidden: vec![false; mesh.submeshes.len()],
            unpainted: Vec::new(),
            unit: Orbit::unit(mesh),
            format,
            convert: None,
            orbit: Orbit::framing(mesh),
            paint_through: false,
            within: None,
            selection: None,
            selection_draw: None,
        }
    }

    /// Takes the textures' colours into the target's (rows of a matrix in linear light) from now
    /// on, or none when they are the same.
    pub fn set_convert(&mut self, convert: Option<[[f32; 3]; 3]>) {
        self.convert = convert;
    }

    /// The model as [`MeshView::render`] draws it, `width` × `height`, read back as RGBA8 in the
    /// textures' own colours (for a thumbnail). Waits for the GPU.
    pub fn picture(&mut self, gpu: &Gpu, width: u32, height: u32, clear: [f64; 4]) -> Result<Vec<u8>, GpuError> {
        let (width, height) = (width.max(1), height.max(1));
        let target = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("model picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("model picture") });
        let convert = self.convert.take();
        self.render(gpu, &mut encoder, &view, width, height, clear);
        gpu.queue.submit([encoder.finish()]);
        self.convert = convert;
        let mut rgba = read_texture(gpu, &target, width, height)?;
        if matches!(self.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb) {
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        Ok(rgba)
    }

    /// Submesh `index` on its own, seen from where the camera looks at the model now, filling a
    /// `side` square with a little room round it, on nothing (RGBA8): its row's picture.
    pub fn submesh_picture(&mut self, gpu: &Gpu, index: usize, side: u32) -> Result<Vec<u8>, GpuError> {
        let Some(&(_, first, count)) = self.submeshes.get(index) else {
            return Ok(vec![0; (side * side * 4) as usize]);
        };
        // its corners' middle and how far they reach from it
        let tris = self.triangles.get(first as usize / 3..(first + count) as usize / 3).unwrap_or(&[]);
        let corners: Vec<[f32; 3]> =
            tris.iter().flatten().filter_map(|&i| self.positions.get(i as usize).copied()).collect();
        let (lo, hi) = corners.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
        });
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let reach = corners
            .iter()
            .map(|p| ((p[0] - middle[0]).powi(2) + (p[1] - middle[1]).powi(2) + (p[2] - middle[2]).powi(2)).sqrt())
            .fold(0.0f32, f32::max)
            .max(1e-6);
        let kept = (self.orbit, self.hidden.clone(), self.backdrop.take(), self.grid.take());
        self.orbit = Orbit { target: middle, distance: reach * 1.15 / (self.orbit.fov / 2.0).sin(), ..self.orbit };
        for (k, h) in self.hidden.iter_mut().enumerate() {
            *h = k != index;
        }
        let picture = self.picture(gpu, side, side, [0.0; 4]);
        (self.orbit, self.hidden, self.backdrop, self.grid) = kept;
        picture
    }

    pub fn part_count(&self) -> usize {
        self.parts.len()
    }

    /// The side of each part's texture.
    pub fn texture_size(&self) -> u32 {
        self.texture_size
    }

    /// Part `part`'s albedo: premultiplied RGBA8, the texture's size square, rows top down.
    /// False if there is no such part or the pixels aren't that size.
    pub fn set_albedo(&mut self, gpu: &Gpu, part: usize, rgba: &[u8]) -> bool {
        let side = self.texture_size;
        let Some(p) = self.parts.get_mut(part) else { return false };
        if rgba.len() != (side as usize) * (side as usize) * 4 {
            return false;
        }
        // its own texture, made the first time and shown from now on in place of any other
        let texture = p.texture.get_or_insert_with(|| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some("mesh albedo"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        p.views[0] = texture.create_view(&wgpu::TextureViewDescriptor::default());
        p.mips = None;
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
        gpu.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
            wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        );
        true
    }

    /// Part `part` shows `albedo` from now on (premultiplied, any size): a texture set's canvas
    /// as composited, say, so the model shows its layers and the stroke being drawn.
    pub fn set_albedo_view(&mut self, gpu: &Gpu, part: usize, albedo: &wgpu::TextureView) {
        let Some(p) = self.parts.get_mut(part) else { return };
        p.views[0] = albedo.clone();
        p.texture = None;
        // (its levels no longer kept as the albedo changes)
        if let Some(levels) = p.mips.as_mut() {
            levels.of = None;
        }
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Part `part`'s roughness (`channel` 1) or metalness (2) painted over its material's from
    /// now on: `map` premultiplied, its grey taking the place of the material's value as far as
    /// it covers (any size); none, the material's own everywhere.
    pub fn set_channel_view(&mut self, gpu: &Gpu, part: usize, channel: usize, map: Option<&wgpu::TextureView>) {
        let Some(p) = self.parts.get_mut(part) else { return };
        let Some(slot) = p.views.get_mut(channel).filter(|_| channel == 1 || channel == 2) else { return };
        *slot = map.unwrap_or(&self.blank).clone();
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Shades part `part` by its `kind` of map from now on: `rgba` (`side` square, RGBA8); none,
    /// without one.
    pub fn set_surface_map(&mut self, gpu: &Gpu, part: usize, kind: SurfaceMap, map: Option<(u32, &[u8])>) {
        let Some(p) = self.parts.get_mut(part) else { return };
        let k = match kind {
            SurfaceMap::Normal => 0,
            SurfaceMap::Occlusion => 1,
        };
        let texture =
            map.filter(|(side, rgba)| *side > 0 && rgba.len() == (*side as usize).pow(2) * 4).map(|(side, rgba)| {
                gpu.texture_with_data(
                    &wgpu::TextureDescriptor {
                        label: Some("mesh surface map"),
                        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    rgba,
                )
            });
        let view = texture
            .as_ref()
            .map_or_else(|| self.blank.clone(), |t| t.create_view(&wgpu::TextureViewDescriptor::default()));
        let shown = if texture.is_some() { 1.0f32 } else { 0.0 };
        if let (Some(v), Some(slot)) = (p.views.get_mut(3 + k), p.maps.get_mut(k)) {
            *v = view;
            *slot = texture;
        }
        // its flag: the material's third or fourth number
        gpu.queue.write_buffer(&p.uniform, 24 + 4 * k as u64, bytemuck::bytes_of(&shown));
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Shows `albedo` (premultiplied RGBA8, the texture size square) on part `part` through
    /// smaller copies of itself made now, so a far or slanting surface shows it filtered. Called
    /// again whenever the albedo changes: only within `changed` where that is all that has since
    /// it was last given, all of them for none (or another albedo than the last).
    pub fn set_albedo_filtered(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        albedo: &wgpu::TextureView,
        changed: Option<&[IRect]>,
    ) {
        let side = self.texture_size;
        let mipper = self.mipper.get_or_insert_with(|| Mipper::new(gpu));
        let Some(p) = self.parts.get_mut(part) else { return };
        let levels = p.mips.get_or_insert_with(|| {
            let count = u32::BITS - side.max(1).leading_zeros();
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("albedo levels"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let each = (0..count)
                .map(|level| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect();
            Levels { each, all: texture.create_view(&wgpu::TextureViewDescriptor::default()), of: None }
        });
        let shown = levels.of.as_ref() == Some(albedo);
        let mut rects = match changed.filter(|_| shown && !self.carries_whole) {
            Some(changed) => changed.to_vec(),
            None => vec![IRect::from_size(side, side)],
        };
        // the albedo into the first level, then each level a quarter of the one before
        let mut source = albedo;
        for (level, target) in levels.each.iter().enumerate() {
            let size = side.checked_shr(level as u32).unwrap_or(0).max(1);
            let full = IRect::from_size(size, size);
            for r in &mut rects {
                if level > 0 {
                    // every texel that has one of the changed under it
                    *r = IRect::new(
                        r.x0.div_euclid(2),
                        r.y0.div_euclid(2),
                        r.x1.saturating_add(1).div_euclid(2),
                        r.y1.saturating_add(1).div_euclid(2),
                    );
                }
                *r = r.intersect(full);
            }
            rects.retain(|r| !r.is_empty());
            if rects.is_empty() {
                break;
            }
            self.texels_drawn += rects.iter().map(|r| r.area()).sum::<u64>();
            let load =
                if rects.contains(&full) { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
            let bind = mipper.bind(gpu, source);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("albedo level"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if level == 0 { &mipper.copy } else { &mipper.halve });
            pass.set_bind_group(0, &bind, &[]);
            draw_within(&mut pass, &rects);
            drop(pass);
            source = target;
        }
        if shown {
            return;
        }
        p.views[0] = levels.all.clone();
        levels.of = Some(albedo.clone());
        // its own texture, if it had one, is shown no more
        p.texture = None;
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// The colour part `part` shows where nothing is painted.
    pub fn set_base(&mut self, gpu: &Gpu, part: usize, color: [f32; 3]) {
        if let Some(p) = self.parts.get(part) {
            gpu.queue.write_buffer(&p.uniform, 0, bytemuck::bytes_of(&[color[0], color[1], color[2], 1.0]));
        }
    }

    /// Part `part`'s roughness and metalness (0..1).
    pub fn set_material(&mut self, gpu: &Gpu, part: usize, roughness: f32, metallic: f32) {
        if let Some(p) = self.parts.get(part) {
            let m = [roughness.clamp(0.0, 1.0), metallic.clamp(0.0, 1.0)];
            gpu.queue.write_buffer(&p.uniform, 16, bytemuck::bytes_of(&m));
        }
    }

    /// Lights the model by `lighting` from now on.
    pub fn set_lighting(&mut self, gpu: &Gpu, lighting: Lighting) {
        self.view_bind = view_bind(
            &gpu.device,
            &self.view_layout,
            &self.view_buffer,
            &lighting,
            &self.cube_sampler,
            &self.table_sampler,
        );
        self.lighting = lighting;
    }

    /// How bright the light is taken (1 as it is).
    pub fn set_exposure(&mut self, exposure: f32) {
        if exposure.is_finite() {
            self.exposure = exposure.max(0.0);
        }
    }

    /// The grid drawn over the clear colour while the environment doesn't show behind the model.
    pub fn set_grid(&mut self, grid: Option<SurroundGrid>) {
        self.grid = grid;
    }

    /// Whether the environment shows behind the model (else the clear colour does).
    pub fn show_environment(&mut self, gpu: &Gpu, shown: bool) {
        if shown == self.backdrop.is_some() {
            return;
        }
        // made again when wanted: the pipeline is cheap beside the frame
        self.backdrop = shown.then(|| MeshView::backdrop_pipeline(gpu, &self.view_layout, self.format, self.samples));
    }

    fn backdrop_pipeline(
        gpu: &Gpu,
        view_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> wgpu::RenderPipeline {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh backdrop"),
            bind_group_layouts: &[Some(view_layout)],
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh backdrop"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_backdrop"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_backdrop"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Draws the model into `target` (`width` × `height`), cleared to `clear` first.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        clear: [f64; 4],
    ) {
        self.draw(gpu, encoder, target, (width, height), clear, None);
    }

    /// Draws the Lighting Studio into `target` (`width` × `height`), cleared to `clear` first: the
    /// model seen through `orbit` on its round floor, each light a cube.
    #[allow(clippy::too_many_arguments)]
    pub fn render_studio(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        clear: [f64; 4],
        orbit: Orbit,
    ) {
        self.draw(gpu, encoder, target, (width, height), clear, Some(orbit));
    }

    /// Hides submesh `index` (or shows it again): not drawn, and not painted.
    pub fn set_hidden(&mut self, index: usize, hidden: bool) {
        if let Some(h) = self.hidden.get_mut(index) {
            *h = hidden;
        }
    }

    /// Whether submesh `index` takes strokes (shown or not, it still hides what is behind it).
    pub fn set_painted(&mut self, index: usize, painted: bool) {
        self.unpainted.resize(self.submeshes.len(), false);
        if let Some(u) = self.unpainted.get_mut(index) {
            *u = !painted;
        }
    }

    /// The runs of indices of part `part` that take strokes: what's shown of it, less the
    /// submeshes set not to.
    fn painted_ranges(&self, part: usize) -> Vec<std::ops::Range<u32>> {
        if !self.unpainted.iter().any(|u| *u) {
            return self.shown_ranges(part);
        }
        let shown = |k: usize| !self.hidden.get(k).copied().unwrap_or(false);
        let takes = |k: usize| !self.unpainted.get(k).copied().unwrap_or(false);
        let mine = self.submeshes.iter().enumerate().filter(|(_, (at, _, _))| *at == part);
        mine.filter(|(k, _)| shown(*k) && takes(*k)).map(|(_, (_, first, count))| *first..*first + *count).collect()
    }

    /// The runs of indices of part `part` that are shown: all of it, unless a submesh in it is
    /// hidden.
    fn shown_ranges(&self, part: usize) -> Vec<std::ops::Range<u32>> {
        let Some(p) = self.parts.get(part) else { return Vec::new() };
        let mine = || self.submeshes.iter().zip(&self.hidden).filter(move |((at, _, _), _)| *at == part);
        if !mine().any(|(_, &h)| h) {
            return std::iter::once(p.first..p.first + p.count).collect();
        }
        mine().filter(|(_, h)| !**h).map(|((_, first, count), _)| *first..*first + *count).collect()
    }

    /// The studio's camera as it first opens: the model from in front, high up and far back.
    pub fn studio_orbit(&self) -> Orbit {
        Orbit {
            target: self.middle,
            rotation: Orbit::rotation_of(0.0, STUDIO_PITCH),
            distance: STUDIO_DISTANCE * self.unit,
            fov: FIELD_OF_VIEW,
        }
    }

    /// The model upright, turned `yaw` about its upright axis, seen from `pitch` above level and
    /// `distance` back (framing units), its middle in the middle.
    pub fn upright_orbit(&self, yaw: f32, pitch: f32, distance: f32) -> Orbit {
        Orbit {
            target: self.middle,
            rotation: Orbit::rotation_of(yaw, pitch),
            distance: distance * self.unit,
            fov: FIELD_OF_VIEW,
        }
    }

    /// The picture of the model as `orbit` sees it at `width` × `height` (RGBA8), on `clear`,
    /// with or without the environment behind it (never the surround's grid).
    pub fn picture_from(
        &mut self,
        gpu: &Gpu,
        orbit: Orbit,
        width: u32,
        height: u32,
        clear: [f64; 4],
        environment: bool,
    ) -> Result<Vec<u8>, GpuError> {
        let kept = (self.orbit, self.grid.take(), self.backdrop.is_some());
        self.orbit = orbit;
        if !environment {
            self.backdrop = None;
        }
        let picture = self.picture(gpu, width, height, clear);
        self.orbit = kept.0;
        self.grid = kept.1;
        if kept.2 && self.backdrop.is_none() {
            self.backdrop = Some(MeshView::backdrop_pipeline(gpu, &self.view_layout, self.format, self.samples));
        }
        picture
    }

    /// Where `light` stands in the world.
    fn light_world(&self, light: &Light) -> [f32; 3] {
        let m = self.middle;
        let p = light.place;
        [m[0] + p[0] * self.unit, m[1] + p[1] * self.unit, m[2] + p[2] * self.unit]
    }

    /// Light `index` on a `width` × `height` screen seen through `orbit`: its middle and about how
    /// far its cube reaches from it (pixels); none if it is behind the camera.
    pub fn light_on_screen(&self, orbit: &Orbit, index: usize, width: u32, height: u32) -> Option<[f32; 3]> {
        let light = self.lights.get(index)?;
        self.place_on_screen(orbit, light.place, width, height)
    }

    /// A light's `place` (framing units from the model's middle) on a `width` × `height` screen
    /// seen through `orbit`, as [`MeshView::light_on_screen`] gives it.
    pub fn place_on_screen(&self, orbit: &Orbit, place: [f32; 3], width: u32, height: u32) -> Option<[f32; 3]> {
        let at = self.light_world(&Light { place, color: [1.0; 3], intensity: 0.0 });
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let depth = orbit_depth(orbit, at);
        if depth <= orbit.distance * 0.01 {
            return None;
        }
        let m = orbit.view_proj(w / h);
        let clip = transform(m, at);
        if clip[3] <= 0.0 {
            return None;
        }
        let (x, y) = ((clip[0] / clip[3] + 1.0) / 2.0 * w, (1.0 - clip[1] / clip[3]) / 2.0 * h);
        let per_pixel = 2.0 * depth * (orbit.fov_y(w / h) / 2.0).tan() / h;
        Some([x, y, CUBE_SIDE * self.unit * 0.8 / per_pixel])
    }

    /// Moves light `index` by (`dx`, `dy`) pixels (right and down) on a `width` × `height` screen
    /// seen through `orbit`: across the plane facing the camera at the light's depth.
    pub fn move_light(&mut self, orbit: &Orbit, index: usize, dx: f32, dy: f32, width: u32, height: u32) {
        let Some(light) = self.lights.get(index).copied() else { return };
        let place = self.moved_place(orbit, light.place, dx, dy, width, height);
        if let Some(l) = self.lights.get_mut(index) {
            l.place = place;
        }
    }

    /// A light's `place` dragged by (`dx`, `dy`) pixels, as [`MeshView::move_light`] moves it.
    pub fn moved_place(&self, orbit: &Orbit, place: [f32; 3], dx: f32, dy: f32, width: u32, height: u32) -> [f32; 3] {
        let at = self.light_world(&Light { place, color: [1.0; 3], intensity: 0.0 });
        let depth = orbit_depth(orbit, at).max(orbit.distance * 0.05);
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let per_unit = 2.0 * depth * (orbit.fov_y(w / h) / 2.0).tan() / h / self.unit;
        let (right, up) = (orbit.right(), orbit.up());
        let mut out = place;
        for (k, p) in out.iter_mut().enumerate() {
            if let (Some(r), Some(u)) = (right.get(k), up.get(k)) {
                *p += (dx * r - dy * u) * per_unit;
            }
        }
        out
    }

    fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        (width, height): (u32, u32),
        clear: [f64; 4],
        studio: Option<Orbit>,
    ) {
        let orbit = studio.unwrap_or(self.orbit);
        let (width, height) = (width.max(1), height.max(1));
        let light_worlds: Vec<[f32; 3]> = self.lights.iter().take(MOST_LIGHTS).map(|l| self.light_world(l)).collect();
        let shown_by_part: Vec<Vec<std::ops::Range<u32>>> =
            (0..self.parts.len()).map(|i| self.shown_ranges(i)).collect();
        let samples = self.samples;
        let found = self.attachments.iter().position(|a| a.size == (width, height));
        let at = found.unwrap_or_else(|| {
            if self.attachments.len() >= 2 {
                self.attachments.remove(0);
            }
            self.attachments.push(Attachments::new(gpu, (width, height), self.format, samples));
            self.attachments.len() - 1
        });
        let Some(attached) = self.attachments.get(at) else { return };
        let aspect = width as f32 / height as f32;
        let view = look_at(orbit.eye(), orbit.target, orbit.up());
        // the lights stand about the model, seen as from the studio's camera (itself, in the studio)
        let turn = studio.map_or(self.light_turn, |o| o.rotation);
        let back = [-turn[0], -turn[1], -turn[2], turn[3]];
        let middle = transform(view, self.middle);
        let mut lights = [[0.0; 4]; MOST_LIGHTS];
        let mut radiances = [[0.0; 4]; MOST_LIGHTS];
        let shown = self.lights.len().min(MOST_LIGHTS);
        for (k, light) in self.lights.iter().enumerate() {
            let radiance = light.intensity.clamp(0.0, 1.0).powi(4) * 50.0;
            if let (Some(l), Some(r)) = (lights.get_mut(k), radiances.get_mut(k)) {
                let [x, y, z] = rotate_by(back, light.place.map(|p| p * self.unit));
                *l = [middle[0] + x, middle[1] + y, middle[2] + z, 1.0];
                *r = [light.color[0] * radiance, light.color[1] * radiance, light.color[2] * radiance, 0.0];
            }
        }
        let f = 1.0 / (orbit.fov_y(aspect) / 2.0).tan();
        let uniform = ViewUniform {
            view_proj: orbit.view_proj(aspect),
            view,
            lights,
            radiances,
            sh: self.lighting.sh,
            params: [self.exposure, (CUBE_LEVELS - 1) as f32, width as f32, height as f32],
            projection: [f / aspect, f, 0.0, 0.0],
            convert: self.convert.map_or([[0.0; 4]; 3], |m| m.map(|r| [r[0], r[1], r[2], 1.0])),
            counts: [shown as f32, 0.0, 0.0, 0.0],
            turn: {
                let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| rotate_by(turn, axis));
                [[x[0], y[0], z[0], 0.0], [x[1], y[1], z[1], 0.0], [x[2], y[2], z[2], 0.0]]
            },
        };
        gpu.queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&uniform));
        // the surround's grid where no environment shows
        let grid = match (self.backdrop.is_none(), self.grid) {
            (true, Some(g)) => {
                let format = self.format;
                let draw = self.grid_draw.get_or_insert_with(|| GridDraw::new(gpu, format, samples));
                let srgb = if format.is_srgb() { 1.0 } else { 0.0 };
                let u = GridUniform {
                    v0: [g.spacing, g.origin[0], g.origin[1], g.width],
                    v1: [g.color[0], g.color[1], g.color[2], srgb],
                    v2: [clear[0] as f32, clear[1] as f32, clear[2] as f32, g.top],
                };
                gpu.queue.write_buffer(&draw.buffer, 0, bytemuck::bytes_of(&u));
                Some(&*draw)
            }
            _ => None,
        };
        // the studio's floor and lights, with the camera it is seen through
        let studio_draw = match studio {
            Some(o) => {
                let format = self.format;
                let mut cubes = [[0.0; 4]; MOST_LIGHTS];
                let mut colors = [[0.0; 4]; MOST_LIGHTS];
                for (k, (light, w)) in self.lights.iter().zip(&light_worlds).enumerate() {
                    if let (Some(c), Some(col)) = (cubes.get_mut(k), colors.get_mut(k)) {
                        *c = [w[0], w[1], w[2], CUBE_SIDE * self.unit];
                        let s = light.color.map(linear_to_srgb);
                        *col = [s[0], s[1], s[2], 1.0];
                    }
                }
                let u = StudioUniform {
                    view_proj: o.view_proj(aspect),
                    floor: [self.floor, FLOOR_RADIUS * self.unit, FLOOR_CELL * self.unit, 0.0],
                    cubes,
                    colors,
                    target: [if format.is_srgb() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                };
                let draw = self.studio_draw.get_or_insert_with(|| StudioDraw::new(gpu, format, samples));
                gpu.queue.write_buffer(&draw.buffer, 0, bytemuck::bytes_of(&u));
                Some(&*draw)
            }
            None => None,
        };
        // the selection over its part, not in the studio
        let selection_draw = match self.selection.as_ref().filter(|_| studio.is_none()) {
            Some(shown) => {
                let format = self.format;
                let draw = self.selection_draw.get_or_insert_with(|| SelectionDraw::new(gpu, format, samples));
                let bind = draw.bind(gpu, shown, orbit.view_proj(aspect));
                Some((&*draw, bind, shown.part))
            }
            None => None,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                // (the samples averaged into the target as the pass ends, and gone)
                view: attached.samples.as_ref().unwrap_or(target),
                depth_slice: None,
                resolve_target: attached.samples.as_ref().map(|_| target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0], g: clear[1], b: clear[2], a: clear[3] }),
                    store: if attached.samples.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &attached.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(draw) = grid {
            pass.set_pipeline(&draw.pipeline);
            pass.set_bind_group(0, &draw.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        pass.set_bind_group(0, &self.view_bind, &[]);
        if let Some(backdrop) = &self.backdrop {
            pass.set_pipeline(backdrop);
            pass.draw(0..3, 0..1);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for (p, shown) in self.parts.iter().zip(&shown_by_part) {
            pass.set_bind_group(1, &p.bind, &[]);
            for range in shown {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if let Some((draw, bind, part)) = &selection_draw {
            pass.set_pipeline(&draw.pipeline);
            pass.set_bind_group(0, bind, &[]);
            for range in shown_by_part.get(*part).into_iter().flatten() {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if let Some(draw) = studio_draw {
            pass.set_bind_group(0, &draw.bind, &[]);
            pass.set_pipeline(&draw.floor);
            pass.draw(0..6, 0..1);
            pass.set_pipeline(&draw.cubes);
            pass.draw(0..36, 0..shown as u32);
        }
    }
}

/// The parts of run `range` outside all of `runs` (runs that lie inside it or apart from it).
fn without(range: std::ops::Range<u32>, runs: &[std::ops::Range<u32>]) -> Vec<std::ops::Range<u32>> {
    let mut sorted: Vec<&std::ops::Range<u32>> =
        runs.iter().filter(|r| r.start < range.end && r.end > range.start).collect();
    sorted.sort_by_key(|r| r.start);
    let (mut out, mut at) = (Vec::new(), range.start);
    for r in sorted {
        if r.start > at {
            out.push(at..r.start);
        }
        at = at.max(r.end);
    }
    if at < range.end {
        out.push(at..range.end);
    }
    out
}

/// The selection as it shows on a model: its coverage in part `part`'s texture, a byte a texel,
/// and how it looks.
#[derive(Clone, Debug)]
pub struct ShownSelection {
    pub mask: wgpu::TextureView,
    pub part: usize,
    pub look: SelectionLook,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SelectionUniform {
    view_proj: [[f32; 4]; 4],
    /// The bands' period and drift in pixels, their coverage, and 0 for bands or 1 for a colour.
    look: [f32; 4],
    /// The colour (sRGB), how much of it covers what's selected, 1 when the target encodes sRGB.
    colour: [f32; 4],
}

/// What draws the selection over its part of the model.
struct SelectionDraw {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    sampler: wgpu::Sampler,
    srgb: f32,
}

impl SelectionDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> SelectionDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("selection on the model"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_selection.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("selection on the model"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selection on the model"),
            size: std::mem::size_of::<SelectionUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("selection on the model"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("selection on the model"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_over"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_over"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let srgb = if format.is_srgb() { 1.0 } else { 0.0 };
        SelectionDraw { pipeline, layout, buffer, sampler, srgb }
    }

    /// `shown`'s bindings, seen through `view_proj`.
    fn bind(&self, gpu: &Gpu, shown: &ShownSelection, view_proj: [[f32; 4]; 4]) -> wgpu::BindGroup {
        // a tint can't multiply over the model here: a half cover stands in for it
        let (look, colour) = match shown.look {
            SelectionLook::Stripes(s) => ([s.period, s.drift, s.coverage, 0.0], [0.0; 3]),
            SelectionLook::Tint(c) => ([1.0, 0.0, 0.5, 1.0], c),
            SelectionLook::Fill(c) => ([1.0, 0.0, 1.0, 1.0], c),
        };
        let u = SelectionUniform { view_proj, look, colour: [colour[0], colour[1], colour[2], self.srgb] };
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&u));
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("selection on the model"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shown.mask) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }
}

/// A part's bindings: its albedo, the sampler, its uniform, and its roughness and metalness maps.
fn part_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    views: &[wgpu::TextureView; 5],
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let [albedo, roughness, metallic, normal, occlusion] = views;
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh part"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(albedo) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(roughness) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(metallic) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(normal) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(occlusion) },
        ],
    })
}

/// A part's channel map at `binding`, sampled as its albedo is.
fn map_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// How far in front of the camera `at` is, along its view.
fn orbit_depth(orbit: &Orbit, at: [f32; 3]) -> f32 {
    let eye = orbit.eye();
    let t = orbit.target;
    let forward = [t[0] - eye[0], t[1] - eye[1], t[2] - eye[2]];
    let length = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt().max(1e-9);
    ((at[0] - eye[0]) * forward[0] + (at[1] - eye[1]) * forward[1] + (at[2] - eye[2]) * forward[2]) / length
}

/// A linear-light value as sRGB.
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl MeshView {
    /// Carries `stroke` (premultiplied, drawn on a `width` × `height` screen, inside `bounds`) onto
    /// part `part` as the camera sees it, into `target` (the part's texture, its size square, the
    /// stroke format): each texel takes the stroke where its surface lands on the screen, if no
    /// other surface is nearer there. Returns the texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    pub fn project_stroke(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        bounds: IRect,
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> IRect {
        self.carry_whole(gpu, encoder, part, stroke, bounds, (width, height), target, Carried::Stroke)
    }

    /// Draws a layer of part `part` (`layer`: its texture, premultiplied) as the camera sees it into
    /// `target` (a `width` × `height` RGBA8 texture), clear where it doesn't show: where a stroke
    /// changing what's under it is drawn, to be carried back with [`MeshView::carry_stroke`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_seen(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        layer: &wgpu::TextureView,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        let (width, height) = (width.max(1), height.max(1));
        let view_proj = self.orbit.view_proj(width as f32 / height as f32);
        let painted = self.painted_ranges(part);
        // what hides it: every shown surface that isn't it
        let mut hiding: Vec<std::ops::Range<u32>> = Vec::new();
        for i in 0..self.parts.len() {
            hiding.extend(self.shown_ranges(i).into_iter().flat_map(|r| without(r, &painted)));
        }
        let depth = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("seen depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        gpu.queue.write_buffer(
            &projector.uniform,
            0,
            bytemuck::bytes_of(&ProjectUniform {
                view_proj,
                screen: [width as f32, height as f32, 0.0, 0.0],
                eye: [0.0; 4],
                picture: [[0.0; 4]; 2],
            }),
        );
        let bind = projector.bind(gpu, layer, None);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("seen layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&projector.seen_hiding_pipeline);
        for range in hiding {
            pass.draw_indexed(range, 0, 0..1);
        }
        pass.set_pipeline(&projector.seen_pipeline);
        for range in painted {
            pass.draw_indexed(range, 0, 0..1);
        }
    }

    /// Carries a stroke being drawn on the screen (as `carry` tells it) onto its part as the
    /// camera sees it, into `target` (the part's stroke texture, its size square), as
    /// [`MeshView::project_stroke`] does; or a layer as seen on the screen (drawn there by
    /// [`MeshView::draw_seen`] and changed since), the texels where it changed marked to take the
    /// layer's place. Where only the stroke has changed since it was last carried, only the texels
    /// under what changed are carried again, the rest of `target` left as it was, which must be as
    /// that carry left it. Returns the parts of the texture carried again, none meeting another;
    /// see [`MeshView::carried_parts`] for all the stroke has reached.
    pub fn carry_stroke(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        carry: &StrokeCarry<'_>,
        target: &wgpu::TextureView,
    ) -> Vec<IRect> {
        let size = (carry.size.0.max(1), carry.size.1.max(1));
        let carried = carry.was.map_or(Carried::Stroke, Carried::Laid);
        let part = carry.part;
        let view_proj = self.orbit.view_proj(size.0 as f32 / size.1 as f32);
        let landing = Landing {
            view_proj,
            size,
            part,
            painted: self.painted_ranges(part),
            shown: (0..self.parts.len()).flat_map(|i| self.shown_ranges(i)).collect(),
            through: self.paint_through,
            within: self.within.clone(),
        };
        let before = self.carried.take().filter(|_| carry.fresh.is_some());
        if self.carries_whole {
            let reach = self.carry_whole(gpu, encoder, part, carry.stroke, carry.bounds, size, target, carried);
            let mut squares = self.no_squares();
            self.mark_squares(&mut squares, reach);
            self.carried = Some((landing, squares));
            return if reach.is_empty() { Vec::new() } else { vec![reach] };
        }
        let (again, all, afresh) = match (carry.fresh, before) {
            (Some(fresh), Some((was, reached))) if was == landing => {
                let again = self.squares_under(&landing, fresh);
                let all = reached.iter().zip(&again).map(|(a, b)| a | b).collect();
                (again, all, false)
            }
            // a stroke's first time; or the model has turned under it, say: all of it as it lands
            // now, and gone from where it did
            (_, before) => {
                let mut all = self.squares_under(&landing, carry.bounds);
                if let Some((_, reached)) = before.filter(|(was, _)| was.part == part) {
                    all.iter_mut().zip(&reached).for_each(|(a, b)| *a |= b);
                }
                (all.clone(), all, true)
            }
        };
        let parts = self.square_parts(&again);
        self.carried = Some((landing, all));
        if afresh || !parts.is_empty() {
            let only = Only { parts: &parts, afresh };
            self.project_into(gpu, encoder, part, carry.stroke, size, target, carried, Some(only));
        }
        parts
    }

    /// The parts of its texture the stroke being carried on has reached so far, none meeting
    /// another (see [`MeshView::carry_stroke`]).
    pub fn carried_parts(&self) -> Vec<IRect> {
        self.carried.as_ref().map_or_else(Vec::new, |(_, squares)| self.square_parts(squares))
    }

    /// Carries strokes on whole each time and makes an albedo's levels all again (`on`), as before
    /// they were only where something changed: for tests comparing the two.
    #[doc(hidden)]
    pub fn carry_whole_each_time(&mut self, on: bool) {
        self.carries_whole = on;
    }

    /// The texels drawn as strokes and their materials were carried onto textures and as albedos'
    /// levels were made, all told: for tests of how much of a texture a change draws again.
    #[doc(hidden)]
    pub fn texels_drawn(&self) -> u64 {
        self.texels_drawn
    }

    /// The texels of `drawn` (none: all of a texture) drawn once more.
    fn count_drawn(&mut self, drawn: Option<&[IRect]>) {
        let side = u64::from(self.texture_size);
        let texels = drawn.map_or(side * side, |parts| parts.iter().map(|part| part.area()).sum());
        self.texels_drawn = self.texels_drawn.saturating_add(texels);
    }

    /// Carries `stroke` onto all of part `part` (see [`MeshView::project_into`]). Returns the
    /// texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    fn carry_whole(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        bounds: IRect,
        (width, height): (u32, u32),
        target: &wgpu::TextureView,
        carried: Carried<'_>,
    ) -> IRect {
        let (width, height) = (width.max(1), height.max(1));
        if !self.project_into(gpu, encoder, part, stroke, (width, height), target, carried, None) {
            return IRect::EMPTY;
        }
        let reach = self.reach(part, self.orbit.view_proj(width as f32 / height as f32), bounds, width, height);
        if reach.is_empty() {
            return reach;
        }
        let grown = IRect::new(reach.x0 - DILATE, reach.y0 - DILATE, reach.x1 + DILATE, reach.y1 + DILATE);
        grown.intersect(IRect::from_size(self.texture_size, self.texture_size))
    }

    /// No squares of a texture marked (see [`carry_tiles`]).
    fn no_squares(&self) -> Vec<u32> {
        let (_, across) = carry_tiles(self.texture_size);
        vec![0; (across * across).div_ceil(32) as usize]
    }

    /// Marks the squares of a texture `area` (texels) lies in.
    fn mark_squares(&self, squares: &mut [u32], area: IRect) {
        let (tile, across) = carry_tiles(self.texture_size);
        let area = area.intersect(IRect::from_size(self.texture_size, self.texture_size));
        if area.is_empty() {
            return;
        }
        let at = |v: i32| v.max(0) as u32 / tile;
        for y in at(area.y0)..=at(area.y1 - 1) {
            for x in at(area.x0)..=at(area.x1 - 1) {
                let t = y * across + x;
                if let Some(word) = squares.get_mut((t / 32) as usize) {
                    *word |= 1 << (t % 32);
                }
            }
        }
    }

    /// The squares marked, as few parts of the texture as is worth it, none meeting another.
    fn square_parts(&self, squares: &[u32]) -> Vec<IRect> {
        let (tile, across) = carry_tiles(self.texture_size);
        let spare = 2 * u64::from(tile) * u64::from(tile);
        apart(tile_rects(squares, across, tile, self.texture_size), spare, CARRY_PARTS)
    }

    /// The squares of the texture that what lies within `area` of the screen lands in, as
    /// `landing` has it: each triangle that takes strokes cut to `area` on the screen, the texels
    /// what is left of it covers and those strokes are grown into past them.
    fn squares_under(&mut self, landing: &Landing, area: IRect) -> Vec<u32> {
        let mut squares = self.no_squares();
        if area.is_empty() {
            return squares;
        }
        if self.on_screen.as_ref().is_none_or(|(seen, _)| *seen != landing.view_proj) {
            let clip = self.positions.iter().map(|p| transform(landing.view_proj, *p)).collect();
            self.on_screen = Some((landing.view_proj, clip));
        }
        let Some((_, clip)) = &self.on_screen else { return squares };
        let side = self.texture_size as f32;
        let (width, height) = (landing.size.0 as f32, landing.size.1 as f32);
        let across = |x: f32| x / width * 2.0 - 1.0;
        let up = |y: f32| 1.0 - y / height * 2.0;
        let (left, right) = (across(area.x0 as f32 - CARRY_ROUND), across(area.x1 as f32 + CARRY_ROUND));
        let (low, high) = (up(area.y1 as f32 + CARRY_ROUND), up(area.y0 as f32 - CARRY_ROUND));
        // how far inside each edge of the area a point is, and in front of the camera
        let inside = |c: &[f32; 4]| {
            let [x, y, _, w] = *c;
            [x - left * w, right * w - x, y - low * w, high * w - y, w - 1e-6]
        };
        let corner = |i: u32| Some(Corner { inside: inside(clip.get(i as usize)?), uv: *self.uvs.get(i as usize)? });
        for range in &landing.painted {
            let run = (range.start / 3) as usize..(range.end / 3) as usize;
            for t in self.triangles.get(run).unwrap_or(&[]) {
                let [Some(a), Some(b), Some(c)] = t.map(corner) else { continue };
                let edges = || a.inside.iter().zip(&b.inside).zip(&c.inside);
                if edges().any(|((a, b), c)| *a < 0.0 && *b < 0.0 && *c < 0.0) {
                    continue;
                }
                let whole = edges().all(|((a, b), c)| *a >= 0.0 && *b >= 0.0 && *c >= 0.0);
                let cut = if whole { vec![a, b, c] } else { cut_to(vec![a, b, c]) };
                let reached = cut.iter().fold(IRect::EMPTY, |all, k| {
                    let [u, v] = k.uv;
                    all.union(pixels_round(u * side, (1.0 - v) * side))
                });
                if !reached.is_empty() {
                    let grown = |v: i32, by: i32| v.saturating_add(by);
                    let area = IRect::new(
                        grown(reached.x0, -DILATE),
                        grown(reached.y0, -DILATE),
                        grown(reached.x1, DILATE),
                        grown(reached.y1, DILATE),
                    );
                    self.mark_squares(&mut squares, area);
                }
            }
        }
        squares
    }

    /// Carries `picture` (premultiplied), placed on a `width` × `height` screen by `to_picture`
    /// (its pixels from the window's: x then y, a·x + b·y + c), onto part `part` as
    /// [`MeshView::project_stroke`] carries a stroke. Returns the texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    pub fn project_picture(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        picture: &wgpu::TextureView,
        to_picture: [[f32; 3]; 2],
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> IRect {
        let bounds = IRect::from_size(width, height);
        self.carry_whole(gpu, encoder, part, picture, bounds, (width, height), target, Carried::Picture(to_picture))
    }

    /// Carries `coverage` (a byte a pixel of a `width` × `height` screen, rows top to bottom) onto
    /// part `part` as [`MeshView::project_stroke`] carries a stroke, surfaces turned away taking as
    /// much as any: a byte for each texel of its texture, its size square. Waits for the GPU.
    pub fn project_coverage(
        &mut self,
        gpu: &Gpu,
        part: usize,
        coverage: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, GpuError> {
        let (width, height) = (width.max(1), height.max(1));
        let side = self.texture_size;
        let make = |label, format, usage, w, h| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let source = make("screen coverage", wgpu::TextureFormat::R8Unorm, usage, width, height);
        gpu.write_texture(
            source.as_image_copy(),
            coverage,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let target = make("projected coverage", COVERAGE, usage, side, side);
        let (source_view, target_view) =
            (source.create_view(&Default::default()), target.create_view(&Default::default()));
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("project coverage") });
        self.project_into(
            gpu,
            &mut encoder,
            part,
            &source_view,
            (width, height),
            &target_view,
            Carried::Coverage,
            None,
        );
        gpu.queue.submit([encoder.finish()]);
        let rgba = read_texture(gpu, &target, side, side)?;
        Ok(rgba.as_chunks::<4>().0.iter().map(|px| px[0]).collect())
    }

    /// Carries `stroke` onto part `part` into `target`: a stroke's texture, or for
    /// [`Carried::Coverage`] a texture of the [`COVERAGE`] format. All of it, or as `only` says.
    /// Whether it could.
    #[allow(clippy::too_many_arguments)]
    fn project_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        (width, height): (u32, u32),
        target: &wgpu::TextureView,
        carried: Carried<'_>,
        only: Option<Only<'_>>,
    ) -> bool {
        let coverage = matches!(carried, Carried::Coverage);
        let (width, height) = (width.max(1), height.max(1));
        if self.parts.get(part).is_none() {
            return false;
        }
        let view_proj = self.orbit.view_proj(width as f32 / height as f32);
        // what's shown of each part, worked out before the projector is borrowed
        let shown: Vec<std::ops::Range<u32>> = (0..self.parts.len()).flat_map(|i| self.shown_ranges(i)).collect();
        let painted = self.painted_ranges(part);
        let drawn = only.map(|only| self.drawn_parts(only.parts, &painted));
        self.count_drawn(drawn.as_deref());
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        let stale = projector.screen.as_ref().is_none_or(|(t, _, _)| t.width() != width || t.height() != height);
        if stale {
            let make = |label, format, usage| {
                gpu.texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let distance = make(
                "screen distance",
                projector.distance_format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let depth = make("screen depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let distance_view = distance.create_view(&wgpu::TextureViewDescriptor::default());
            let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
            projector.screen = Some((distance, distance_view, depth_view));
            projector.seen = None;
        }
        // (the distances as they were, where nothing has moved: a stroke going on)
        let seen = Some((view_proj, shown));
        let measured = only.is_some() && projector.seen == seen;
        projector.seen = seen;
        if self.prepare_part(gpu, encoder, part).is_none() {
            return false;
        }
        let Some(projector) = self.projector.as_ref() else { return false };
        let (Some((_, distance_view, depth_view)), Some((_, scratch)), Some(Some((_, islands)))) =
            (&projector.screen, &projector.scratch, projector.islands.get(part))
        else {
            return false;
        };
        gpu.queue.write_buffer(
            &projector.uniform,
            0,
            bytemuck::bytes_of(&ProjectUniform {
                view_proj,
                screen: [
                    width as f32,
                    height as f32,
                    if self.paint_through { 1.0 } else { 0.0 },
                    match carried {
                        Carried::Coverage => 1.0,
                        Carried::Laid(_) => 2.0,
                        _ => 0.0,
                    },
                ],
                eye: {
                    let e = self.orbit.eye();
                    [e[0], e[1], e[2], 1.0]
                },
                picture: match carried {
                    Carried::Picture([x, y]) => [[x[0], x[1], x[2], 0.0], [y[0], y[1], y[2], 0.0]],
                    _ => [[0.0; 4]; 2],
                },
            }),
        );
        // the nearest surface's distance for each screen pixel: the whole model's
        if !measured {
            let bind = projector.bind(gpu, stroke, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("screen distance"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: distance_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if projector.distance_format == DISTANCE {
                            wgpu::Color { r: f64::from(FAR), g: 0.0, b: 0.0, a: 1.0 }
                        } else {
                            // the float's bytes, as the shader keeps them
                            let [r, g, b, a] = FAR.to_bits().to_le_bytes().map(|v| f64::from(v) / 255.0);
                            wgpu::Color { r, g, b, a }
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&projector.distance_pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in projector.seen.iter().flat_map(|(_, shown)| shown) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        // the part in its texture's space, taking the stroke where it is the nearest surface
        if drawn.as_ref().is_none_or(|parts| !parts.is_empty()) {
            let was = if let Carried::Laid(was) = carried { Some(was) } else { None };
            let bind = projector.bind_within(gpu, stroke, Some(distance_view), was);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("project stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: load_for(drawn.is_none()), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let carry = match carried {
                Carried::Picture(_) => &projector.picture_pipeline,
                Carried::Laid(_) => &projector.laid_pipeline,
                _ => &projector.project_pipeline,
            };
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            projector.draw_in_parts(&mut pass, carry, &painted, drawn.as_deref(), self.texture_size);
        }
        // grown past the islands' edges into the target, inside what may be reached
        {
            let within = if coverage { None } else { self.within.as_ref() };
            let bind = projector.bind_within(gpu, scratch, Some(islands), within);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dilate stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_for(only.is_none_or(|only| only.afresh)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if coverage { &projector.coverage_pipeline } else { &projector.dilate_pipeline });
            pass.set_bind_group(0, &bind, &[]);
            match &drawn {
                Some(parts) => draw_within(&mut pass, parts),
                None => pass.draw(0..3, 0..1),
            }
        }
        true
    }

    /// `parts` of a texture to draw a part's triangles (its runs of indices `painted`) into, each
    /// once for each of `parts`: or the rectangle about them, once, where that is too many.
    fn drawn_parts(&self, parts: &[IRect], painted: &[std::ops::Range<u32>]) -> Vec<IRect> {
        let triangles: usize = painted.iter().map(|r| r.len() / 3).sum();
        if parts.len() > 1 && triangles.saturating_mul(parts.len()) > CARRY_TRIANGLES {
            return vec![parts.iter().fold(IRect::EMPTY, |all, part| all.union(*part))];
        }
        parts.to_vec()
    }

    /// Carries the coverage of a stroke projected onto part `part` (`coverage`: as
    /// [`MeshView::project_stroke`] left it in the colour's target) into `target` (the same
    /// part's roughness or metalness stroke, the texture's size square, the stroke format) as
    /// `look` says: grey, the amount through its source where the stroke covers. `slot` (0 or 1)
    /// keeps the roughness's look apart from the metalness's when both are drawn in one
    /// submission. Does nothing before the part has taken a stroke.
    pub fn project_material(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
    ) {
        self.material_into(gpu, encoder, part, slot, coverage, look, target, None);
    }

    /// [`MeshView::project_material`] within `parts` of the texture alone (none meeting another),
    /// the rest of `target` cleared (`afresh`) or left as it is.
    #[allow(clippy::too_many_arguments)]
    pub fn carry_material(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
        parts: &[IRect],
        afresh: bool,
    ) {
        let only = (!self.carries_whole).then_some(Only { parts, afresh });
        self.material_into(gpu, encoder, part, slot, coverage, look, target, only);
    }

    #[allow(clippy::too_many_arguments)]
    fn material_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
        only: Option<Only<'_>>,
    ) {
        let shown = self.shown_ranges(part);
        let drawn = only.map(|only| self.drawn_parts(only.parts, &shown));
        self.count_drawn(drawn.as_deref());
        let space = self.grain_space(look.follows_camera);
        let Some(projector) = self.projector.as_ref() else { return };
        let (Some((_, scratch)), Some(Some((_, islands))), Some(uniform)) =
            (&projector.scratch, projector.islands.get(part), projector.material_uniforms.get(slot))
        else {
            return;
        };
        let has_source = if look.source.is_some() { 1.0 } else { 0.0 };
        let tile = (look.tile * TILE_UNITS_PER_PIXEL).max(1e-4);
        gpu.queue.write_buffer(
            uniform,
            0,
            bytemuck::bytes_of(&MaterialUniform { space, look: [look.amount.clamp(0.0, 1.0), tile, has_source, 0.0] }),
        );
        let look_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material look"),
            layout: &projector.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(look.source.unwrap_or(&projector.white)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&projector.source_sampler),
                },
            ],
        });
        // the part in its texture's space, each texel the amount where the colour has coverage
        {
            let bind = projector.bind(gpu, coverage, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("material stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: load_for(drawn.is_none()), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &look_bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            let carry = &projector.material_pipeline;
            projector.draw_in_parts(&mut pass, carry, &shown, drawn.as_deref(), self.texture_size);
        }
        // grown past the islands' edges into the target, as the colour was
        let bind = projector.bind(gpu, scratch, Some(islands));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dilate material"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: load_for(only.is_none_or(|only| only.afresh)),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&projector.dilate_pipeline);
        pass.set_bind_group(0, &bind, &[]);
        match &drawn {
            Some(parts) => draw_within(&mut pass, parts),
            None => pass.draw(0..3, 0..1),
        }
    }

    /// Whether strokes carried onto the model find the nearest surface in floats (else in a
    /// float's bytes, 8 bits a channel: see [`distance_format`]); none before the first is
    /// carried. For tests.
    #[doc(hidden)]
    pub fn finds_distances_in_floats(&self) -> Option<bool> {
        self.projector.as_ref().map(|p| p.distance_format == DISTANCE)
    }

    /// Where `stroke` (a stroke as carried into a part's texture: the texture's size) holds
    /// anything within `reach`: rectangles of whole tiles (a 32nd of the side, 8 texels at least),
    /// each tile reached in one of them; none reached, none. Waits for the GPU to tell; none if it
    /// can't.
    pub fn footprint(&mut self, gpu: &Gpu, stroke: &wgpu::TextureView, reach: IRect) -> Option<Vec<IRect>> {
        let side = self.texture_size;
        let reach = reach.intersect(IRect::from_size(side, side));
        if reach.is_empty() {
            return Some(Vec::new());
        }
        let tile = (side / FOOTPRINT_TILES).max(8).next_multiple_of(8);
        let across = side.div_ceil(tile);
        // from a multiple of 8 each way, so each group of the shader's lies within one tile
        let (ox, oy) = ((reach.x0.max(0) as u32) & !7, (reach.y0.max(0) as u32) & !7);
        let (w, h) = ((reach.x1.max(0) as u32).saturating_sub(ox), (reach.y1.max(0) as u32).saturating_sub(oy));
        let region = [ox, oy, w, h, tile, across, 0, 0];
        if !gpu.computes() {
            let f = self.footprint_marks.get_or_insert_with(|| FootprintMarks::new(gpu));
            let words = f.marked(gpu, stroke, &region, across)?;
            return Some(tile_rects(&words, across, tile, side));
        }
        let f = self.footprint.get_or_insert_with(|| Footprint::new(gpu));
        gpu.queue.write_buffer(&f.uniform, 0, bytemuck::cast_slice(&region));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke footprint"),
            layout: &f.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: f.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
                wgpu::BindGroupEntry { binding: 2, resource: f.marks.as_entire_binding() },
            ],
        });
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stroke footprint") });
        encoder.clear_buffer(&f.marks, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("stroke footprint"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&f.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&f.marks, 0, &f.read, 0, FOOTPRINT_BYTES);
        gpu.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        f.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        gpu.wait().ok()?;
        rx.recv().ok()?.ok()?;
        let words: Vec<u32> = {
            let mapped = f.read.slice(..).get_mapped_range().ok()?;
            mapped.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
        };
        f.read.unmap();
        Some(tile_rects(&words, across, tile, side))
    }

    /// Grain space from the model's (columns): framing units about the model's middle, or (when
    /// the grain follows the camera) about the camera, turned with it.
    fn grain_space(&self, follows_camera: bool) -> [[f32; 4]; 4] {
        let s = 1.0 / self.unit.max(1e-6);
        let scale = [[s, 0.0, 0.0, 0.0], [0.0, s, 0.0, 0.0], [0.0, 0.0, s, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let [mx, my, mz] = self.middle;
        let from = if follows_camera {
            look_at(self.orbit.eye(), self.orbit.target, self.orbit.up())
        } else {
            [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-mx, -my, -mz, 1.0]]
        };
        mul(scale, from)
    }

    /// Reads `look` along part `part`'s three axes into its texture's space: each texel the grain
    /// where its surface is, grown past the islands as strokes are. Returns the picture as an
    /// array of one (as a canvas reads grains; see [`crate::Canvas::set_stroke_grain`]); kept
    /// until the next call.
    pub fn project_grain(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        look: &GrainLook<'_>,
    ) -> Option<wgpu::TextureView> {
        let shown = self.shown_ranges(part);
        let space = self.grain_space(look.follows_camera);
        self.prepare_part(gpu, encoder, part)?;
        let side = self.texture_size;
        let projector = self.projector.as_mut()?;
        if projector.grain.is_none() {
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("stroke grain"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: gpu.array_layers_least() },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GRAIN,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            // drawn and read in its first layer
            let whole = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                array_layer_count: Some(1),
                ..Default::default()
            });
            let array = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                array_layer_count: Some(1),
                ..Default::default()
            });
            projector.grain = Some((whole, array));
        }
        let projector = self.projector.as_ref()?;
        let (Some((_, scratch)), Some(Some((_, islands))), Some((grain, array))) =
            (&projector.scratch, projector.islands.get(part), &projector.grain)
        else {
            return None;
        };
        let tile = (look.tile * TILE_UNITS_PER_PIXEL).max(1e-4);
        gpu.queue.write_buffer(
            &projector.grain_uniform,
            0,
            bytemuck::bytes_of(&MaterialUniform { space, look: [1.0, tile, 1.0, 0.0] }),
        );
        let look_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke grain"),
            layout: &projector.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: projector.grain_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(look.source) },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&projector.source_sampler),
                },
            ],
        });
        // the part in its texture's space, each texel its surface's grain
        {
            let bind = projector.bind(gpu, islands, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stroke grain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&projector.grain_pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &look_bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in shown {
                pass.draw_indexed(range, 0, 0..1);
            }
        }
        // grown past the islands' edges, as strokes are
        let bind = projector.bind(gpu, scratch, Some(islands));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dilate grain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: grain,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&projector.grain_dilate_pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        Some(array.clone())
    }

    /// Makes what carrying strokes onto part `part` takes and doesn't change: the projector, the
    /// texture-sized scratch and the part's islands (drawn the first time).
    fn prepare_part(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, part: usize) -> Option<()> {
        let (first, count) = self.parts.get(part).map(|p| (p.first, p.count))?;
        let side = self.texture_size;
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        let make_square = |label, format| {
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        };
        if projector.scratch.is_none() {
            projector.scratch = Some(make_square("projected stroke", projector.stroke_format));
        }
        if projector.islands.len() < self.parts.len() {
            projector.islands.resize_with(self.parts.len(), || None);
        }
        // the part's islands, drawn the first time it is painted
        if projector.islands.get(part).is_some_and(Option::is_none) {
            let (texture, view) = make_square("islands", ISLANDS);
            {
                let (_, scratch) = projector.scratch.as_ref()?;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("islands"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&projector.islands_pipeline);
                pass.set_bind_group(0, &projector.bind(gpu, scratch, None), &[]);
                pass.set_vertex_buffer(0, self.vertices.slice(..));
                pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(first..first + count, 0, 0..1);
            }
            if let Some(slot) = projector.islands.get_mut(part) {
                *slot = Some((texture, view));
            }
        }
        Some(())
    }

    /// The texels of part `part` whose triangles land on the screen inside `bounds`.
    fn reach(&self, part: usize, view_proj: [[f32; 4]; 4], bounds: IRect, width: u32, height: u32) -> IRect {
        let Some(p) = self.parts.get(part) else { return IRect::EMPTY };
        let side = self.texture_size as f32;
        let tris = self.triangles.get(p.first as usize / 3..(p.first + p.count) as usize / 3).unwrap_or(&[]);
        let mut out = IRect::EMPTY;
        for t in tris {
            let mut screen = IRect::EMPTY;
            let mut behind = false;
            for &i in t {
                let Some(q) = self.positions.get(i as usize) else { continue };
                let c = transform(view_proj, *q);
                if c[3] <= 1e-6 {
                    behind = true;
                    continue;
                }
                let (x, y) = ((c[0] / c[3] * 0.5 + 0.5) * width as f32, (0.5 - c[1] / c[3] * 0.5) * height as f32);
                screen = screen.union(pixels_round(x, y));
            }
            // a triangle reaching behind the camera may land anywhere: counted in
            if !behind && screen.intersect(bounds).is_empty() {
                continue;
            }
            for &i in t {
                if let Some(&[u, v]) = self.uvs.get(i as usize) {
                    out = out.union(pixels_round(u * side, (1.0 - v) * side));
                }
            }
        }
        out.intersect(IRect::from_size(self.texture_size, self.texture_size))
    }
}

/// The marks' bytes: a bit for each of the most tiles there can be.
const FOOTPRINT_BYTES: u64 = (FOOTPRINT_TILES * FOOTPRINT_TILES / 8) as u64;

/// What finds a stroke's footprint: its pipeline and layout, where it is told the region, the
/// tiles' marks (a bit each) and where they are read back.
struct Footprint {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    marks: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Footprint {
    fn new(gpu: &Gpu) -> Footprint {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke footprint"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stroke footprint"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/footprint.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stroke footprint"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("stroke footprint"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        let uniform = buffer("stroke footprint", 32, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let marks = buffer(
            "stroke footprint marks",
            FOOTPRINT_BYTES,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        );
        let read = buffer(
            "stroke footprint read",
            FOOTPRINT_BYTES,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        Footprint { pipeline, layout, uniform, marks, read }
    }
}

/// What finds a stroke's footprint on a GPU without compute passes: a fragment a tile drawing it
/// marked or not (see `footprint_frag.wgsl`), and where the marks are read back.
struct FootprintMarks {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    marks: wgpu::Texture,
    read: wgpu::Buffer,
}

/// A row of the marks read back takes this many bytes (a copy's rows are 256-byte aligned).
const MARKS_ROW: u32 = 256;

impl FootprintMarks {
    fn new(gpu: &Gpu) -> FootprintMarks {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke footprint marks"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stroke footprint marks"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/footprint_frag.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stroke footprint marks"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stroke footprint marks"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_marks"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke footprint marks"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let marks = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("stroke footprint marks"),
            size: wgpu::Extent3d { width: FOOTPRINT_TILES, height: FOOTPRINT_TILES, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke footprint marks read"),
            size: u64::from(MARKS_ROW * FOOTPRINT_TILES),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        FootprintMarks { pipeline, layout, uniform, marks, read }
    }

    /// The tiles of `stroke` that hold anything within `region` (as the shader takes it), `across`
    /// to a row, as the compute pass marks them (a bit each); none if the GPU can't tell.
    fn marked(&self, gpu: &Gpu, stroke: &wgpu::TextureView, region: &[u32; 8], across: u32) -> Option<Vec<u32>> {
        let across = across.min(FOOTPRINT_TILES);
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(region));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke footprint marks"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
            ],
        });
        let view = self.marks.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stroke footprint") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stroke footprint marks"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_scissor_rect(0, 0, across.max(1), across.max(1));
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.copy_texture_to_buffer(
            &mut encoder,
            self.marks.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(MARKS_ROW),
                    rows_per_image: Some(FOOTPRINT_TILES),
                },
            },
            wgpu::Extent3d { width: FOOTPRINT_TILES, height: FOOTPRINT_TILES, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        gpu.wait().ok()?;
        rx.recv().ok()?.ok()?;
        let mut words = vec![0u32; (FOOTPRINT_TILES * FOOTPRINT_TILES).div_ceil(32) as usize];
        {
            let mapped = self.read.slice(..).get_mapped_range().ok()?;
            for y in 0..across {
                for x in 0..across {
                    let marked = mapped.get((y * MARKS_ROW + x) as usize).is_some_and(|&b| b > 127);
                    let t = y * across + x;
                    if let (true, Some(w)) = (marked, words.get_mut((t / 32) as usize)) {
                        *w |= 1 << (t % 32);
                    }
                }
            }
        }
        self.read.unmap();
        Some(words)
    }
}

/// The tiles marked in `words` (a bit each, row by row, `across` to a row; each `tile` texels
/// square) as rectangles of texels within a `side` square: each row's runs of marked tiles, a run
/// joined to the one above when they span the same tiles.
fn tile_rects(words: &[u32], across: u32, tile: u32, side: u32) -> Vec<IRect> {
    let marked = |x: u32, y: u32| {
        let t = y * across + x;
        words.get((t / 32) as usize).is_some_and(|w| w & (1 << (t % 32)) != 0)
    };
    let px = |t: u32| (t * tile).min(side) as i32;
    let mut out: Vec<IRect> = Vec::new();
    // the rectangles still growing down, by the run of tiles they span
    let mut open: Vec<(u32, u32, usize)> = Vec::new();
    for y in 0..across {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < across {
            if marked(x, y) {
                let start = x;
                while x < across && marked(x, y) {
                    x += 1;
                }
                runs.push((start, x));
            } else {
                x += 1;
            }
        }
        let mut still = Vec::new();
        for (a, b) in runs {
            match open.iter().find(|(oa, ob, _)| (*oa, *ob) == (a, b)) {
                Some(&(_, _, i)) => {
                    if let Some(r) = out.get_mut(i) {
                        r.y1 = px(y + 1);
                    }
                    still.push((a, b, i));
                }
                None => {
                    out.push(IRect::new(px(a), px(y), px(b), px(y + 1)));
                    still.push((a, b, out.len() - 1));
                }
            }
        }
        open = still;
    }
    out.retain(|r| !r.is_empty());
    out
}

/// What makes an albedo's smaller levels: a copy into the first, then each level the average of
/// the four texels under each of its own.
struct Mipper {
    copy: wgpu::RenderPipeline,
    halve: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Mipper {
    fn new(gpu: &Gpu) -> Mipper {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("albedo levels"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("albedo levels"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mips.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("albedo levels"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |fs| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("albedo levels"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Mipper { copy: pipeline("fs_copy"), halve: pipeline("fs_halve"), layout }
    }

    fn bind(&self, gpu: &Gpu, source: &wgpu::TextureView) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("albedo level"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) }],
        })
    }
}

/// The view's bindings: its uniform, and the lighting's radiance cube and table.
fn view_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    lighting: &Lighting,
    cube_sampler: &wgpu::Sampler,
    table_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh view"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lighting.cube_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(cube_sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&lighting.table_view) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(table_sampler) },
        ],
    })
}

/// Keeps the most of what is there and what is drawn, in each channel.
const MAX: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

impl Projector {
    fn new(gpu: &Gpu) -> Projector {
        let device = &gpu.device;
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("project"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
            ],
        });
        let everywhere = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("reach everywhere"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &[255],
        );
        let everywhere = everywhere.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("project"),
            size: std::mem::size_of::<ProjectUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("project"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/project.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("project"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // floats where the GPU draws into them, else 8 bits a channel (see STROKE and DISTANCE)
        let stroke_format = if gpu.draws_half_floats() { STROKE } else { wgpu::TextureFormat::Rgba8Unorm };
        let distance_format = distance_format(gpu);
        let bytes = if distance_format == DISTANCE { 0.0 } else { 1.0 };
        let halved = if stroke_format == STROKE { 0.0 } else { 1.0 };
        let distances = [("DISTANCE_BYTES", bytes)];
        let laid = [("DISTANCE_BYTES", bytes), ("LAID_HALVED", halved)];
        let pipeline = |label, vs, fs, format, depth: bool, blend: Option<wgpu::BlendState>| {
            // (those that read or draw the distances told how they are kept, and the laid how they lay)
            let constants: &[(&str, f64)] = match fs {
                "fs_project_laid" => &laid,
                "fs_distance" | "fs_project" | "fs_project_picture" => &distances,
                _ => &[],
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<VertexGpu>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions { constants, ..Default::default() },
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // drawn over the whole texture, with no model
        let dilate_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dilate stroke"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dilate"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // nothing, over what was there
        let clear_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clear stroke"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_seen_hiding"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // the dilation into bytes, to be read back
        let coverage_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dilate coverage"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dilate"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COVERAGE,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // a roughness or metalness from the colour's coverage: the look in a group of its own
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material look"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let material_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("material"),
            bind_group_layouts: &[Some(&layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let material_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("material stroke"),
            layout: Some(&material_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_material"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_material"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: Some(MAX),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let material_uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("material look"),
                size: std::mem::size_of::<MaterialUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let source_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("material source"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = grey_view(gpu, 1, &[255]);
        // a stroke's grain: read as the materials' sources are, then grown into its own format
        let grain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stroke grain"),
            layout: Some(&material_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_material"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_grain"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let grain_dilate_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dilate grain"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dilate"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: GRAIN,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Projector {
            stroke_format,
            distance_format,
            distance_pipeline: pipeline("screen distance", "vs_distance", "fs_distance", distance_format, true, None),
            project_pipeline: pipeline("project stroke", "vs_project", "fs_project", stroke_format, false, Some(MAX)),
            picture_pipeline: pipeline(
                "project picture",
                "vs_project",
                "fs_project_picture",
                stroke_format,
                false,
                Some(MAX),
            ),
            laid_pipeline: pipeline("project laid", "vs_project", "fs_project_laid", stroke_format, false, Some(MAX)),
            seen_pipeline: pipeline("seen layer", "vs_seen", "fs_seen", SEEN, true, None),
            seen_hiding_pipeline: pipeline("seen hiding", "vs_seen", "fs_seen_hiding", SEEN, true, None),
            islands_pipeline: pipeline("islands", "vs_islands", "fs_islands", ISLANDS, false, None),
            dilate_pipeline,
            coverage_pipeline,
            everywhere,
            layout,
            uniform,
            material_pipeline,
            material_layout,
            material_uniforms: [material_uniform(), material_uniform()],
            source_sampler,
            white,
            grain_pipeline,
            grain_dilate_pipeline,
            grain_uniform: material_uniform(),
            grain: None,
            screen: None,
            seen: None,
            clear_pipeline,
            scratch: None,
            islands: Vec::new(),
        }
    }

    /// Draws the runs of indices `runs` with `carry` in the scratch (`side` square), its groups and
    /// buffers set: all of it, cleared as the pass began, or for `parts` of it to be grown past the
    /// islands, them and as far round them as they are grown from, cleared first.
    fn draw_in_parts(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        carry: &wgpu::RenderPipeline,
        runs: &[std::ops::Range<u32>],
        parts: Option<&[IRect]>,
        side: u32,
    ) {
        let draw = |pass: &mut wgpu::RenderPass<'_>| {
            for run in runs {
                pass.draw_indexed(run.clone(), 0, 0..1);
            }
        };
        let Some(parts) = parts else {
            pass.set_pipeline(carry);
            return draw(pass);
        };
        let full = IRect::from_size(side, side);
        let round = |r: &IRect| IRect::new(r.x0 - DILATE, r.y0 - DILATE, r.x1 + DILATE, r.y1 + DILATE).intersect(full);
        let round: Vec<IRect> = parts.iter().map(round).collect();
        pass.set_pipeline(&self.clear_pipeline);
        draw_within(pass, &round);
        // (where two meet it is drawn twice, keeping the most of the same)
        pass.set_pipeline(carry);
        for part in round {
            scissor(pass, part);
            draw(pass);
        }
    }

    /// Its bindings: the uniform, the stroke and the screen's distances (the stroke standing in
    /// while the distances are being drawn).
    fn bind(&self, gpu: &Gpu, stroke: &wgpu::TextureView, distance: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        self.bind_within(gpu, stroke, distance, None)
    }

    /// The same, reaching only `within` (the selection) if given.
    fn bind_within(
        &self,
        gpu: &Gpu,
        stroke: &wgpu::TextureView,
        distance: Option<&wgpu::TextureView>,
        within: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("project"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(distance.unwrap_or(stroke)),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(within.unwrap_or(&self.everywhere)),
                },
            ],
        })
    }
}

/// How a pass begins with what it draws into: cleared, or as it is.
fn load_for(clear: bool) -> wgpu::LoadOp<wgpu::Color> {
    if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load }
}

/// The squares a texture `side` square is carried onto in: how many texels to a side of one, and
/// how many of them to the texture's.
fn carry_tiles(side: u32) -> (u32, u32) {
    let tile = (side / CARRY_TILES).max(8);
    (tile, side.div_ceil(tile))
}

/// A corner of a triangle seen on the screen, or of what is left of it: how far inside each of
/// five edges it is (below 0, outside), and where it lies in the texture. Both run evenly along
/// the triangle's sides.
#[derive(Clone, Copy)]
struct Corner {
    inside: [f32; 5],
    uv: [f32; 2],
}

/// What is left of the polygon `corners` inside all five edges.
fn cut_to(mut corners: Vec<Corner>) -> Vec<Corner> {
    for edge in 0..5 {
        let from = |k: &Corner| k.inside.get(edge).copied().unwrap_or(0.0);
        let mut left = Vec::with_capacity(corners.len() + 1);
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            let (da, db) = (from(a), from(b));
            if da >= 0.0 {
                left.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                let between = |a: f32, b: f32| a + (b - a) * t;
                let mut met = *a;
                met.inside.iter_mut().zip(&b.inside).for_each(|(a, b)| *a = between(*a, *b));
                met.uv.iter_mut().zip(&b.uv).for_each(|(a, b)| *a = between(*a, *b));
                left.push(met);
            }
        }
        corners = left;
    }
    corners
}

/// The pixels round a point, one to spare each way (a point past the integers' reach, as texture
/// coordinates far out of the texture put one, kept at its edge).
fn pixels_round(x: f32, y: f32) -> IRect {
    let (low, high) = (|v: f32| (v.floor() as i32).saturating_sub(1), |v: f32| (v.ceil() as i32).saturating_add(1));
    IRect::new(low(x), low(y), high(x), high(y))
}

/// `m` (columns) applied to point `p`: clip coordinates.
fn transform(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for (col, w) in m.iter().zip([p[0], p[1], p[2], 1.0]) {
        for (o, v) in out.iter_mut().zip(col) {
            *o += v * w;
        }
    }
    out
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

/// A view matrix (columns), right-handed: the camera at `eye` looking at `target`.
fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = normalize(sub(target, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

/// The unturned rotation.
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A turn of `angle` radians about unit `axis`, as a quaternion (i, j, k, real).
fn axis_angle(axis: [f32; 3], angle: f32) -> [f32; 4] {
    let (s, c) = (angle / 2.0).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// The turn `a` followed by the turn `b` taken in `a`'s own frame (the product a b).
fn quaternion_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn normalized_quaternion(q: [f32; 4]) -> [f32; 4] {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n > 1e-12 && n.is_finite() { q.map(|v| v / n) } else { UNTURNED }
}

/// `v` turned by unit quaternion `q`.
fn rotate_by(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let w = q[3];
    let t = cross(u, v).map(|c| 2.0 * c);
    let ut = cross(u, t);
    [v[0] + w * t[0] + ut[0], v[1] + w * t[1] + ut[1], v[2] + w * t[2] + ut[2]]
}

/// A perspective projection (columns) to wgpu's clip space (depth 0 to 1).
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y / 2.0).tan();
    let r = far / (near - far);
    [[f / aspect, 0.0, 0.0, 0.0], [0.0, f, 0.0, 0.0], [0.0, 0.0, r, -1.0], [0.0, 0.0, r * near, 0.0]]
}

/// The product a × b of column-major matrices (b applied first).
fn mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // each column of the product: a's columns weighted by b's column
    b.map(|col| {
        let mut out = [0.0f32; 4];
        for (ak, bk) in a.iter().zip(col) {
            for (o, v) in out.iter_mut().zip(ak) {
                *o += v * bk;
            }
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_past_the_integers_reach_rounds_to_their_edge() {
        let at = |r: IRect| (r.x0, r.y0, r.x1, r.y1);
        assert_eq!(at(pixels_round(2.5, 3.0)), (1, 2, 4, 4));
        // texture coordinates of ±1e30 (a model's file may hold them), and none at all
        assert_eq!(at(pixels_round(1e30, -1e30)), (i32::MAX - 1, i32::MIN, i32::MAX, i32::MIN + 1));
        assert_eq!(at(pixels_round(f32::NAN, f32::INFINITY)), (-1, i32::MAX - 1, 1, i32::MAX));
    }

    #[test]
    fn marked_tiles_become_rectangles_joined_down_their_runs() {
        // tiles of 8 on a 20 texel side: three across, the last cut short
        let mark = |tiles: &[(u32, u32)]| {
            let mut words = vec![0u32; 1];
            for (x, y) in tiles {
                let t = y * 3 + x;
                words[(t / 32) as usize] |= 1 << (t % 32);
            }
            words
        };
        assert!(tile_rects(&mark(&[]), 3, 8, 20).is_empty());
        // an L: two rows of the same run joined, then a longer run on its own
        let rects = tile_rects(&mark(&[(0, 0), (1, 0), (0, 1), (1, 1), (0, 2), (1, 2), (2, 2)]), 3, 8, 20);
        assert_eq!(rects, [IRect::new(0, 0, 16, 16), IRect::new(0, 16, 20, 20)]);
        // two runs side by side in a row
        let rects = tile_rects(&mark(&[(0, 1), (2, 1)]), 3, 8, 20);
        assert_eq!(rects, [IRect::new(0, 8, 8, 16), IRect::new(16, 8, 20, 16)]);
    }

    #[test]
    fn a_trackball_turns_the_camera_freely() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        let at = |rotation| Orbit { target: [0.0; 3], rotation, distance: 2.0, fov: 0.9 };
        // the angles' rotation puts the eye where yaw and pitch did
        let (yaw, pitch) = (0.6f32, 0.4f32);
        let want = [2.0 * pitch.cos() * yaw.sin(), 2.0 * pitch.sin(), 2.0 * pitch.cos() * yaw.cos()];
        assert!(close(at(Orbit::rotation_of(yaw, pitch)).eye(), want));
        // dragging right takes the camera left (the model follows the finger); down, up
        let mut o = at(UNTURNED);
        o.turn(10.0, 0.0, 0.3);
        assert!(o.eye()[0] < -0.5 && close(o.up(), [0.0, 1.0, 0.0]));
        let mut o = at(UNTURNED);
        o.turn(0.0, 10.0, 0.3);
        assert!(o.eye()[1] > 0.5);
        // over the top and down the far side: no stop at the pole
        let mut o = at(UNTURNED);
        for _ in 0..10 {
            o.turn(0.0, 10.0, 0.3);
        }
        assert!(o.eye()[2] < -1.9 && o.up()[1] < -0.9, "{:?} {:?}", o.eye(), o.up());
        // nothing for no drag
        let mut o = at(UNTURNED);
        o.turn(0.0, 0.0, 1.0);
        assert_eq!(o.rotation, UNTURNED);
    }

    /// A pixel takes four samples where the GPU draws and averages that many in the target's format
    /// and keeps a depth for each; one where any of it is missing, and on a weak GPU that would
    /// write them all out.
    #[test]
    fn a_gpu_without_the_samples_draws_one_a_pixel() {
        use wgpu::TextureFormatFeatureFlags as Flags;
        let (four, averaged) = (Flags::MULTISAMPLE_X4, Flags::MULTISAMPLE_RESOLVE);
        assert_eq!(samples_of(four | averaged, four, false, false), 4);
        assert_eq!(samples_of(four, four, false, false), 1);
        assert_eq!(samples_of(averaged, four, false, false), 1);
        assert_eq!(samples_of(four | averaged, averaged, false, false), 1);
        assert_eq!(samples_of(Flags::empty(), Flags::empty(), false, true), 1);
        assert_eq!(samples_of(four | averaged, four, true, false), 1);
        assert_eq!(samples_of(four | averaged, four, true, true), 4);
    }

    /// A triangle cut to the inside of its edges keeps only what lies inside, where it lies in the
    /// texture going with it.
    #[test]
    fn a_triangle_is_cut_to_what_lies_inside() {
        // x from 0 to 4, inside where x is 1 to 2
        let at = |x: f32, y: f32| Corner { inside: [x - 1.0, 2.0 - x, 1.0, 1.0, 1.0], uv: [x / 4.0, y] };
        let left = cut_to(vec![at(0.0, 0.0), at(4.0, 0.0), at(0.0, 1.0)]);
        let us: Vec<f32> = left.iter().map(|k| k.uv[0]).collect();
        assert!(left.len() == 4 && us.iter().all(|u| (0.2499..0.5001).contains(u)), "{us:?}");
        assert!(us.iter().any(|u| *u < 0.2501) && us.iter().any(|u| *u > 0.4999), "{us:?}");
        assert!(cut_to(vec![at(3.0, 0.0), at(4.0, 0.0), at(3.0, 1.0)]).is_empty());
    }

    #[test]
    fn runs_are_left_out_of_a_run() {
        let ends = |r: Vec<std::ops::Range<u32>>| r.into_iter().map(|r| (r.start, r.end)).collect::<Vec<_>>();
        let (whole, apart) = (0..10, 20..30);
        assert_eq!(ends(without(0..10, &[])), [(0, 10)]);
        assert_eq!(ends(without(0..10, std::slice::from_ref(&whole))), []);
        assert_eq!(ends(without(0..10, &[6..8, 2..4])), [(0, 2), (4, 6), (8, 10)]);
        assert_eq!(ends(without(0..10, std::slice::from_ref(&apart))), [(0, 10)]);
    }

    #[test]
    fn a_line_of_sight_lands_where_a_point_projects() {
        let orbit = Orbit {
            target: [0.5, -0.25, 1.0],
            rotation: Orbit::rotation_of(0.7, 0.3),
            distance: 6.0,
            fov: FIELD_OF_VIEW,
        };
        for (w, h) in [(1200u32, 800u32), (800, 1200)] {
            let m = orbit.view_proj(w as f32 / h as f32);
            let point = [1.0, 0.5, 0.25];
            let c = transform(m, point);
            let (x, y) = ((c[0] / c[3] * 0.5 + 0.5) * w as f32, (0.5 - c[1] / c[3] * 0.5) * h as f32);
            let (eye, along) = orbit.sight(x, y, w, h);
            let to = normalize(sub(point, eye));
            assert!(dot(to, along) > 0.99999, "{to:?} {along:?}");
        }
    }

    #[test]
    fn the_target_projects_to_the_middle() {
        let orbit = Orbit { target: [1.0, 2.0, 3.0], rotation: Orbit::rotation_of(0.7, 0.3), distance: 5.0, fov: 0.8 };
        let m = orbit.view_proj(1.5);
        let t = orbit.target;
        let clip: Vec<f32> = (0..4).map(|r| m[0][r] * t[0] + m[1][r] * t[1] + m[2][r] * t[2] + m[3][r]).collect();
        let (x, y, z, w) = (clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3], clip[3]);
        assert!(x.abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
        assert!(w > 0.0 && (0.0..1.0).contains(&z), "{z} {w}");
    }
}
