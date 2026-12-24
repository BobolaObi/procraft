//! The lag table: every brush of the library (and brushes of people's own, given a folder of their
//! files) at the sizes people draw with, painting, erasing and smudging, one natural pen stroke
//! each, so that which brushes fall behind the pen on which GPUs, and for what work, is found for
//! all of them at once rather than one shared log at a time.
//!
//! Two things are measured of each stroke:
//!
//! - **What it lays** (the count): the stroke drawn through the session a display frame at a
//!   time, on this machine's GPU as it is, each frame waited for, so the canvas lays all that comes
//!   as it comes. Counted: the work of the stamps the renders laid, as the canvas counts it (paint
//!   laid in place, the rest, the pixels its rule's passes went through), a frame at the most and in
//!   all; and beside it the stroke's own stamps laid once, whole, as its builder gives them (what
//!   could not be done with less), so what was laid again shows (ends shown ahead of the stroke
//!   every frame, ends laid again at the lift). Of those stamps: the pixels their quads cover, the
//!   share of that where a round tip of the brush's hardness has no paint (the corners), the share
//!   under paint already full, and the share off the canvas. The same stroke drawn at a quarter of
//!   the frames tells what is laid by the frame from what is laid by the stroke.
//! - **How far behind it comes** (the timing): the stroke drawn in its own time through the
//!   tablets' render loop, on a GPU modelled as slow as a device's (see the GPU crate's
//!   `slow_model`): each sample from its being handed over to the GPU done with the frame that laid
//!   its paint, and how long the stroke was still being laid after the pen lifted. For the strokes
//!   whose counted work is heavy for the device; the rest keep up.
//!
//! Rows go to `census.tsv` and `timed.tsv` as they are measured (in `LAG_TABLE_OUT`, else the
//! system's folder for temporary files), a summary to `summary.txt` and the test's output.
//!
//! Run alone: `cargo test -p procraft-core --lib the_lag_table -- --ignored --nocapture
//! --test-threads=1`. What it takes from the environment:
//! `LAG_TABLE_BRUSHES` (names, or parts of them, apart by commas: only those),
//! `LAG_TABLE_EVERY` (every nth brush), `LAG_TABLE_SIZES` (pixels across, apart by commas),
//! `LAG_TABLE_TOOLS` (`paint,erase,smudge`), `LAG_TABLE_CENSUS_S` and `LAG_TABLE_TIMED_S` (the most
//! seconds each part goes on beginning strokes), `LAG_TABLE_TIMED_PER_GPU` (strokes timed a device),
//! `LAG_TABLE_SWITCHED` (the heaviest strokes a device timed again with each cause taken away),
//! `LAG_TABLE_ONLY_SWITCH` (every stroke timed again with that one alone), `LAG_TABLE_KINDS` (the
//! kinds of strokes timed, as the summary names them, apart by commas),
//! `LAG_TABLE_DEVICES` (`name:stamp pixels a ms:a frame's own ms:refreshes a second:1 where frames
//! overlap:microseconds a dispatch of paint laid in place`, apart by `;`), `LAG_TABLE_CORPUS` (a folder of
//! brush files, read after the library's brushes) and `LAG_TABLE_CORPUS_WORST` (how many of them
//! are counted at every size).

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use procraft_engine::brush::{Brush, Taper};
use procraft_engine::geom::{Affine, IRect, Vec2};
use procraft_engine::profile::Profile;
use procraft_engine::stroke::Stamp;
use procraft_engine::view::View;
use procraft_gpu::{Gpu, PASSES, SlowModel, wgpu};

use crate::frame_loop::{Acquired, InFlight, Screen};
use crate::{CanvasSession, PenSample, PointerKind, ToolKind};

/// The canvas the strokes are drawn on (the size most canvases in people's logs are) and the
/// window it shows in, a tablet's held upright.
const CANVAS: (u32, u32) = (2048, 2048);
const WINDOW: (u32, u32) = (1440, 2304);
/// The pen's samples a second, and how long a stroke lasts (three strokes in four of people's are
/// shorter, one in ten longer).
const PEN_HZ: f64 = 240.0;
const STROKE_S: f64 = 0.8;
/// The sizes the brushes are set to, canvas pixels across, held to what each brush goes to: the
/// middle of people's strokes (three in five are under 16 px), their usual bigger one, and the
/// sizes one in ten, one in fifty and one in a hundred of their strokes are drawn at or past.
const SIZES: [f32; 5] = [8.0, 40.0, 120.0, 300.0, 600.0];
/// The longest a timed stroke is waited for after its lift, the device modelled; and the short
/// stroke before it (one not laid by then is as good as never: its stroke isn't drawn).
const LAID_MOST: Duration = Duration::from_secs(6);
const WARM_MOST: Duration = Duration::from_secs(3);

/// A device's GPU as the timing models it: how many pixels of stamps' quads it shades a
/// millisecond (the rest of a stroke's work by that: see [`Device::costs`]), a frame's own while
/// beside its stamps (compositing, the screen), the screen's refreshes a second, whether its
/// frames go on while the GPU is still at one of light work (OpenGL ES and weak GPUs: see
/// `frame_loop::overlaps`), and what each dispatch of paint laid in place costs it besides its
/// pixels (microseconds).
#[derive(Clone, Debug)]
struct Device {
    name: String,
    px_rate: f64,
    render_ms: f64,
    hz: f32,
    overlap: bool,
    dispatch_us: f64,
}

/// What a pixel of each kind of a stroke's work costs beside a pixel of a stamp's quad, as this
/// machine's GPU times them over the library's brushes (its passes' own times against the count):
/// a pixel of the square a stamp of paint laid in place is worked out over (or a smudge's); a pixel
/// the rule's passes go through, whatever its stamps; and each stamp listed over such a pixel. A
/// smudge's dispatches cost a twentieth of those of paint laid in place.
const IN_PLACE_PX: f64 = 1.5;
const PASSED_PX: f64 = 2.3;
const LISTED_PX: f64 = 1.0;
const SMUDGE_DISPATCH: f64 = 0.05;

impl Device {
    /// The devices timed unless others are given, a decade of GPUs by the pixels of stamps they
    /// shade a millisecond. Slow, 75k: an Adreno 610 or a Mali-G52 MC2 (people's logs: big plain
    /// brushes' frames 61 to 76 ms apart at under 100k, their small pens' 24 to 36 ms apart). Fast,
    /// 750k: an Xclipse 540 as a reporter's log had it (see `slow_gpu_hold_tests::xclipse_540`,
    /// whose stamps' work is twice their quads' pixels). Mid, 250k: between them, a Mali-G68. An
    /// Adreno 710 is one of the three: by the benchmarks it is near the fast one, by its own log's
    /// chalk brush (see `slow_gpu_hold_tests::adreno_710`) the slow one.
    fn usual() -> Vec<Device> {
        let device = |name: &str, px_rate: f64, render_ms: f64, hz: f32, overlap: bool, dispatch_us: f64| Device {
            name: name.to_owned(),
            px_rate,
            render_ms,
            hz,
            overlap,
            dispatch_us,
        };
        vec![
            device("slow", 75_000.0, 22.0, 60.0, true, 150.0),
            device("mid", 250_000.0, 10.0, 60.0, false, 100.0),
            device("fast", 750_000.0, 8.0, 90.0, false, 80.0),
        ]
    }

    /// The devices `LAG_TABLE_DEVICES` gives, else the usual ones.
    fn all() -> Vec<Device> {
        let Some(given) = env_s("LAG_TABLE_DEVICES") else { return Device::usual() };
        let devices: Vec<Device> = given
            .split(';')
            .filter_map(|d| {
                let v: Vec<&str> = d.split(':').collect();
                let n = |i: usize| v.get(i).and_then(|x| x.trim().parse::<f64>().ok());
                Some(Device {
                    name: v.first()?.trim().to_owned(),
                    px_rate: n(1)?,
                    render_ms: n(2)?,
                    hz: n(3)? as f32,
                    overlap: n(4)? > 0.5,
                    dispatch_us: n(5)?,
                })
            })
            .collect();
        if devices.is_empty() { Device::usual() } else { devices }
    }

    /// The GPU's time at what a stroke was counted to lay (not its frames' own), ms: at its paint
    /// laid in place (the pixels of its stamps' squares, by what its work comes to beside each
    /// stamp's own, and its dispatches; a smudge's by the pixels it was worked out over), at its
    /// stamps drawn (their quads' pixels), and at its rule's passes (the pixels they went through
    /// and the stamps listed over them).
    fn costs(&self, c: &Counted) -> [f64; 3] {
        let px = self.px_rate.max(1e-9);
        let dry = c.work[1] as f64 / (px * c.k());
        let rule = (c.rest.listed as f64 * LISTED_PX + c.work[2] as f64 * PASSED_PX) / px;
        let dispatches = c.rest.dispatches as f64 * self.dispatch_us / 1e3;
        let in_place = if c.work[0] == 0 {
            0.0
        } else if c.smudge {
            c.rest.smudged as f64 * IN_PLACE_PX / px + dispatches * SMUDGE_DISPATCH
        } else {
            let laid = if c.net[0] > 0 { c.work[0] as f64 * c.stamps[0] as f64 / c.net[0] as f64 } else { 0.0 };
            let squares = ((c.work[0] as f64 - laid * f64::from(256u32 << 10)) / 16.0).max(0.0);
            squares * IN_PLACE_PX / px + dispatches
        };
        [in_place, dry, rule]
    }

    /// The model of it for a stroke counted as `c`: the canvas's work of each kind at the rate that
    /// gives the stroke's counted work its time (see [`Device::costs`]), with `switch` taking a kind
    /// of its work away (see [`SWITCHES`]).
    fn model(&self, c: &Counted, switch: &str) -> SlowModel {
        let [in_place, mut dry, rule] = self.costs(c);
        if switch == "outlined" {
            dry *= c.outlined;
        }
        let rate = |work: u64, ms: f64, free: bool| {
            if free || work == 0 || ms <= 0.0 { f64::INFINITY } else { work as f64 / ms }
        };
        SlowModel {
            in_place_rate: rate(c.work[0], in_place, switch == "in_place_free"),
            dry_rate: rate(c.work[1], dry, switch == "stamps_free"),
            render_ms: if switch == "no_render" { 0.0 } else { self.render_ms },
            pass_rate: rate(c.work[2], rule, switch == "passes_free"),
            queue_ms: None,
        }
    }
}

/// What a timed stroke is drawn again without, to tell what its lag is made of: the brush's own
/// smoothing and tapers (what makes the end it shows ahead of what is laid for good), that end
/// laid thinner while the GPU is behind (whole each frame instead, as it was: see the canvas's
/// `tip_pace.rs`), a frame's own while, and each kind of the GPU's work at the stroke; and its
/// stamps drawn as octagons about their paint rather than as quads (see [`outline_share`]).
const SWITCHES: [&str; 7] =
    ["no_tip", "tips_whole", "no_render", "stamps_free", "passes_free", "in_place_free", "outlined"];

fn env_s(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn env_f(name: &str, default: f64) -> f64 {
    env_s(name).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// A field of a row: no tabs or line ends in it.
fn field(text: &str) -> String {
    text.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect()
}

/// The median, 95th percentile and most of `v` (zeros for none).
fn spread(v: &[f64]) -> [f64; 3] {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(0.0);
    [at(0.5), at(0.95), v.last().copied().unwrap_or(0.0)]
}

/// The log's lines about strokes, kept as they are told (the GPU's time a pass, which the app tells
/// only there).
static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Heard;

impl log::Log for Heard {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target() == "strokes"
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            HEARD.lock().unwrap_or_else(PoisonError::into_inner).push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

static LOGGER: Heard = Heard;

/// The lines heard since last asked.
fn heard() -> Vec<String> {
    std::mem::take(&mut *HEARD.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Where sample `k` of a stroke of `n` is on the canvas (pixels) and how hard the pen presses: a
/// line across most of the canvas with a bend in it, set off slowly, fastest midway (half again its
/// mean pace) and slowing to its end, pressed lightly at both ends as a hand does.
fn pen_on_canvas(k: usize, n: usize) -> ((f32, f32), f32) {
    let u = (k as f64 / n.max(1) as f64).clamp(0.0, 1.0);
    let e = u * u * (3.0 - 2.0 * u);
    let (w, h) = (f64::from(CANVAS.0), f64::from(CANVAS.1));
    let x = w * (0.14 + 0.72 * e);
    let y = h * (0.32 + 0.30 * e + 0.06 * (e * std::f64::consts::TAU * 1.25).sin());
    let ends = (u / 0.15).min((1.0 - u) / 0.15).clamp(0.0, 1.0);
    let pressure = (0.15 + 0.6 * ends + 0.05 * (u * 23.0).sin()).clamp(0.05, 1.0);
    ((x as f32, y as f32), pressure as f32)
}

/// Sample `k` of a stroke of `n` as the window gets it, the stroke's first timed `t0` (ms).
fn pen_sample(to_screen: Affine, k: usize, n: usize, t0: f64) -> PenSample {
    let ((x, y), pressure) = pen_on_canvas(k, n);
    let p = to_screen.apply(Vec2::new(x, y));
    PenSample {
        x: p.x,
        y: p.y,
        pressure,
        tilt: 0.0,
        orientation: 0.0,
        time_ms: t0 + k as f64 * 1000.0 / PEN_HZ,
        roll: 0.0,
    }
}

/// The time the next stroke's first sample is given (each stroke's a while after the last's).
fn next_t0() -> f64 {
    static STROKES: AtomicU64 = AtomicU64::new(0);
    100_000.0 + STROKES.fetch_add(1, Ordering::Relaxed) as f64 * 30_000.0
}

/// A session on `gpu` with the table's canvas in the table's window, its layer filled (so wet
/// paint and smudges have paint to move).
fn open(gpu: &Gpu) -> Arc<CanvasSession> {
    let s = CanvasSession::new(CANVAS.0, CANVAS.1);
    {
        let mut st = s.shared.lock();
        st.window_size = WINDOW;
        st.view = Some(View::fit(CANVAS, WINDOW));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.set_color(0.62, 0.66, 0.74);
    if let Some(layer) = s.layers().iter().find(|l| l.current).map(|l| l.id) {
        let _ = s.fill_layer(layer);
    }
    s.set_color(0.85, 0.2, 0.12);
    s
}

/// A window's texture for the session's frames.
fn window_texture(gpu: &Gpu) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: WINDOW.0, height: WINDOW.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// A stroke to measure: where its brush is in the library, what the set and the brush are called,
/// the tool, and the size asked for (canvas pixels across).
#[derive(Clone, Debug)]
struct Cell {
    at: (u32, u32),
    set: String,
    brush: String,
    stock: bool,
    tool: ToolKind,
    size: f32,
}

impl Cell {
    fn key(&self) -> (String, String, &'static str, u32) {
        (self.set.clone(), self.brush.clone(), tool_name(self.tool), self.size.round() as u32)
    }
}

fn tool_name(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Paint => "paint",
        ToolKind::Erase => "erase",
        ToolKind::Smudge => "smudge",
    }
}

/// The library's brushes in sets `from` on (`upto`: before that set), each with where it is.
fn library(s: &CanvasSession, from: usize, upto: usize) -> Vec<((u32, u32), String, String)> {
    let st = s.shared.lock();
    let mut all = Vec::new();
    for (i, set) in st.library.iter().enumerate().take(upto).skip(from) {
        for (j, brush) in set.brushes.iter().enumerate() {
            all.push(((i as u32, j as u32), set.name.clone(), brush.name.clone()));
        }
    }
    all
}

/// Makes `cell`'s brush its tool's, at its size as near as the brush goes: the brush, and how far
/// across it is then.
fn choose(s: &CanvasSession, cell: &Cell) -> Option<(Brush, f32)> {
    s.set_tool(cell.tool);
    if !s.select_brush(cell.at.0, cell.at.1) {
        return None;
    }
    let brush = s.shared.lock().brush(cell.tool).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if brush.diameter(mid) < cell.size { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    let _ = crate::big_pictures::wait_for_big_pictures(Duration::from_secs(20));
    s.shared.lock().load_brush_pictures();
    let _ = crate::big_pictures::wait_for_big_pictures(Duration::from_secs(20));
    let across = brush.diameter(hi);
    Some((brush, across))
}

/// What the canvas has counted so far (see [`counted`]).
#[derive(Clone, Copy, Debug, Default)]
struct Snap {
    in_place: u64,
    dry: u64,
    passed: u64,
    copied: u64,
    listed: u64,
    composited: u64,
    composites: u64,
    pieces: u64,
    dispatches: u64,
    wet: u64,
    smudged: u64,
}

fn snap(s: &CanvasSession) -> Snap {
    let st = s.shared.lock();
    let Some(c) = st.canvas.as_deref() else { return Snap::default() };
    let ((in_place, dry), (passed, copied)) = (c.work_laid(), c.rule_passed());
    Snap {
        in_place,
        dry,
        passed,
        copied,
        listed: c.rule_listed(),
        composited: c.composited_pixels(),
        composites: c.composites(),
        pieces: c.pieces_sent(),
        dispatches: c.compute_dispatches(),
        wet: c.wet_pixels(),
        smudged: c.smudged_pixels(),
    }
}

/// Whether the session still has a stroke open, a frame wanted or work its frames lay.
fn laying(s: &CanvasSession) -> bool {
    let st = s.shared.lock();
    st.stroke.is_some()
        || st.needs_frame
        || st.canvas.as_deref().is_some_and(|c| c.lays_over_frames() || c.catching_up() || c.relaying() || c.busy())
}

/// The stroke just ended as its stamps are laid once, whole (its own, and a dual brush's second's):
/// its builder as it began given all its input, as the app lays a stroke again. None of a smudge's.
fn laid_once(s: &CanvasSession) -> (Vec<Stamp>, Vec<Stamp>) {
    let st = s.shared.lock();
    let Some(last) = st.last_stroke.as_deref() else { return (Vec::new(), Vec::new()) };
    let whole = |fresh: &procraft_engine::stroke::StrokeBuilder| {
        let mut builder = fresh.clone();
        let _ = builder.add(&last.samples);
        builder.finish()
    };
    let own = last.fresh.as_ref().map(whole).unwrap_or_default();
    let second = last.second.as_ref().map(|second| whole(&second.fresh)).unwrap_or_default();
    (own, second)
}

/// A stamp's work as the canvas counts it (see the canvas's `stamp_work`): the pixels of the square
/// it can reach on the canvas, more for one painted in place.
fn canvas_work(s: &Stamp, in_place: bool) -> u64 {
    let reach = s.bounds().intersect(IRect::from_size(CANVAS.0, CANVAS.1));
    let pixels = u64::from(reach.width()) * u64::from(reach.height());
    if in_place { pixels * 16 + (256 << 10) } else { pixels + (1 << 10) }
}

/// The pixels of a stamp's quad as the stamp pass draws it (its sides and a pixel to spare each
/// way; a `round` tip's as far as its picture's square reaches, a quarter past its disc each way:
/// see `round_apron` in blend.wgsl): all of it, and as much as lies on the canvas (by the share of
/// its reach there).
fn quad_px(s: &Stamp, round: bool) -> (f64, f64) {
    let r = f64::from(s.radius.max(0.25));
    let apron = |half: f64| {
        if round { (half * (1.0 / 0.797 - 1.0) + std::f64::consts::FRAC_1_SQRT_2).max(1.0) } else { 1.0 }
    };
    let side = |half: f64| 2.0 * (half + apron(half));
    let all = side(r) * side((r * f64::from(s.roundness.max(0.0))).max(1e-3));
    let reach = s.bounds();
    let whole = f64::from(reach.width()) * f64::from(reach.height());
    let on = reach.intersect(IRect::from_size(CANVAS.0, CANVAS.1));
    let share = if whole > 0.0 { f64::from(on.width()) * f64::from(on.height()) / whole } else { 0.0 };
    (all, all * share)
}

/// Of a stamp's quad (see [`quad_px`]), the share an octagon about all its paint would draw: about
/// a round tip's disc and the three pixels at most its edge is softened over, or about a shape's
/// ink, `ink` of its square (see [`ink_shares`]), and as much for the levels it is read from.
fn outline_share(s: &Stamp, ink: Option<f64>) -> f64 {
    let r = f64::from(s.radius.max(0.25));
    let squash = f64::from(s.roundness.max(0.0)).max(1e-3);
    // (an octagon about a circle: 8 tan 22.5 degrees of its radius squared)
    let octagon = 8.0 * (std::f64::consts::SQRT_2 - 1.0);
    let (px, round) = match ink {
        None => (octagon * (r + 3.0) * (r * squash + 3.0), true),
        Some(ink) => (ink * octagon / std::f64::consts::PI * 4.0 * (r + 3.0) * (r * squash + 3.0), false),
    };
    (px / quad_px(s, round).0.max(1e-9)).min(1.0)
}

/// What a stroke's stamps cover, canvas pixels: all the pixels their quads go over, those of them
/// where a round tip of the brush's hardness has no paint (the quad's corners), those under paint
/// already full as the stamp comes (it changes nothing there), and the pixels the stroke paints at
/// all. Worked out on a grid a twelfth of the brush across at the finest, each stamp a disc of its
/// own area built up "over": a brush's shape and grain, which let less paint through, are not
/// read, so of a brush with either the pixels under full paint are the most there can be.
#[derive(Clone, Copy, Debug, Default)]
struct Cover {
    visits: f64,
    clear: f64,
    full: f64,
    painted: f64,
}

fn cover(stamps: &[Stamp], hardness: f32, across: f32) -> Cover {
    if stamps.is_empty() {
        return Cover::default();
    }
    let g = (across / 12.0).max(1.0);
    let (w, h) = ((CANVAS.0 as f32 / g).ceil() as usize + 1, (CANVAS.1 as f32 / g).ceil() as usize + 1);
    let mut built = vec![0.0f32; w * h];
    let (mut visits, mut clear, mut full) = (0u64, 0u64, 0u64);
    let hard = hardness.clamp(0.0, 0.999);
    for s in stamps {
        let r = (s.radius * s.roundness.clamp(0.05, 1.0).sqrt()).max(0.25) / g;
        let quad = r + 1.0 / g;
        let (cx, cy) = (s.center.x / g, s.center.y / g);
        if !cx.is_finite() || !cy.is_finite() || !quad.is_finite() {
            continue;
        }
        if cx + quad < 0.0 || cy + quad < 0.0 || cx - quad > w as f32 || cy - quad > h as f32 {
            continue;
        }
        let (x0, x1) = ((cx - quad).floor().max(0.0) as usize, ((cx + quad).ceil().max(0.0) as usize).min(w - 1));
        let (y0, y1) = ((cy - quad).floor().max(0.0) as usize, ((cy + quad).ceil().max(0.0) as usize).min(h - 1));
        let alpha = s.alpha.clamp(0.0, 1.0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                // (only what the quad itself goes over, not all of the grid's squares it touches)
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if dx.abs() > quad || dy.abs() > quad {
                    continue;
                }
                visits += 1;
                let d = dx.hypot(dy) / r.max(1e-3);
                let paint = if d >= 1.0 {
                    0.0
                } else if d <= hard {
                    1.0
                } else {
                    (1.0 - d) / (1.0 - hard)
                };
                if paint <= 0.0 {
                    clear += 1;
                    continue;
                }
                let at = &mut built[y * w + x];
                if *at >= 0.98 {
                    full += 1;
                }
                *at += (1.0 - *at) * alpha * paint;
            }
        }
    }
    let painted = built.iter().filter(|a| **a > 0.004).count();
    let px = f64::from(g) * f64::from(g);
    Cover { visits: visits as f64 * px, clear: clear as f64 * px, full: full as f64 * px, painted: painted as f64 * px }
}

/// What a stroke was counted to lay (see the module's notes): the brush as it was drawn (how far
/// across, and what of its settings makes its work), the frames drawn until the pen lifted and
/// after, the work the renders laid (in all, a frame at the most, and after the lift), the
/// submissions, and the stroke's own stamps laid once with what they cover.
#[derive(Clone, Debug, Default)]
struct Counted {
    across: f32,
    pace: u32,
    smudge: bool,
    notes: Vec<(&'static str, String)>,
    frames: u32,
    frames_after: u32,
    /// Paint laid in place, the rest, and the pixels through the rule: in all, the most a frame,
    /// and after the lift.
    work: [u64; 3],
    most: [u64; 3],
    after: [u64; 3],
    sent: u64,
    rest: Snap,
    /// The stroke's own stamps and its second's; their work laid once, in place and not; the pixels
    /// of the quads of those not laid in place, on the canvas, and of all quads wherever.
    stamps: [usize; 2],
    net: [u64; 2],
    net_quads: f64,
    quads_all: f64,
    quads_on: f64,
    cover: Cover,
    cpu_ms: f64,
    wall_ms: f64,
    line: String,
    passes: String,
    late: [f64; PASSES],
    /// Of the pixels of its quads, the share octagons about the stamps' paint would draw (1 where
    /// the stamp pass doesn't draw them): see [`outline_share`].
    outlined: f64,
}

impl Counted {
    /// How many times their quads' pixels the canvas counts the work of the stamps not laid in
    /// place as (2 for a round stamp, more for a thin one): what a device's stamp pixels a
    /// millisecond are multiplied by for the canvas's work (see [`Device::model`]).
    fn k(&self) -> f64 {
        if self.net_quads >= 1.0 && self.net[1] > 0 {
            (self.net[1] as f64 / self.net_quads).clamp(1.0, 64.0)
        } else {
            2.0
        }
    }

    /// The GPU's time at the stroke's own work on `device`, ms a second of the stroke, drawn at
    /// the count's pace.
    fn load(&self, device: &Device) -> f64 {
        device.costs(self).iter().sum::<f64>() / STROKE_S
    }

    /// The share of the work laid that the stroke's stamps laid once don't account for.
    fn again(&self) -> f64 {
        let laid = (self.work[0] + self.work[1]) as f64;
        let once = (self.net[0] + self.net[1]) as f64;
        if laid > 0.0 && once > 0.0 { (1.0 - once / laid).max(0.0) } else { 0.0 }
    }
}

/// Of a brush's shape's square, the share its ink's box about the middle takes, and the share that
/// box takes within the circle about the middle its ink keeps to: what a stamp's quad needn't be
/// worked out past, were either known to the stamp pass (as the round tip's reach is: see
/// `stamp_clear` in stamp.wgsl). Of the picture at its first size, a texel with any ink counting
/// whole. None for the round tip, or a brush file's own image.
fn ink_shares(brush: &Brush) -> Option<(f32, f32)> {
    let pixels: Vec<u8> = match (&brush.shape.source, brush.shape.image) {
        _ if brush.shape_file_now().is_some() => return None,
        (Some(source), _) => source.pixels.to_vec(),
        (None, Some(image)) => procraft_engine::textures::shape_image(image)?.pixels,
        _ => return None,
    };
    let side = pixels.len().isqrt();
    if side == 0 || side * side != pixels.len() {
        return None;
    }
    let mid = side as f32 / 2.0;
    let (mut far_x, mut far_y, mut far) = (0.0f32, 0.0f32, 0.0f32);
    for (i, _) in pixels.iter().enumerate().filter(|(_, v)| **v > 0) {
        // (the texel's far corner from the middle)
        let x = ((i % side) as f32 + 0.5 - mid).abs() + 0.5;
        let y = ((i / side) as f32 + 0.5 - mid).abs() + 0.5;
        (far_x, far_y, far) = (far_x.max(x), far_y.max(y), far.max(x.hypot(y)));
    }
    let (across, down, round) = ((far_x / mid).min(1.0), (far_y / mid).min(1.0), far / mid);
    // (the box within the circle, counted over a grid)
    let n = 256;
    let mut inside = 0u32;
    for j in 0..n {
        for i in 0..n {
            let x = ((i as f32 + 0.5) / n as f32 * 2.0 - 1.0).abs();
            let y = ((j as f32 + 0.5) / n as f32 * 2.0 - 1.0).abs();
            inside += u32::from(x <= across && y <= down && x.hypot(y) <= round);
        }
    }
    Some((across * down, inside as f32 / (n * n) as f32))
}

/// What of `brush` makes its work, for a row: named values.
fn brush_notes(brush: &Brush, tool: ToolKind) -> Vec<(&'static str, String)> {
    let flag = |on: bool| (if on { "1" } else { "0" }).to_owned();
    let shaped = brush.shape.image.is_some() || brush.shape.source.is_some();
    let grained = brush.grain.image.is_some() || brush.grain.source.is_some();
    let (ink_box, ink_round) = ink_shares(brush).unwrap_or((1.0, 1.0));
    let in_place = match tool {
        ToolKind::Paint => brush.mixes_wet() || brush.laid_in_place(),
        ToolKind::Erase => false,
        ToolKind::Smudge => true,
    };
    vec![
        ("dual", flag(brush.secondary.is_some())),
        ("wet", flag(brush.mixes_wet())),
        ("paints_in_place", flag(in_place)),
        ("laid", crate::log_notes::laid_way(brush).to_owned()),
        ("rendering", format!("{:?}", brush.rendering)),
        ("spacing", format!("{:.4}", brush.spacing)),
        ("streamline", format!("{:.2}", brush.streamline)),
        ("stabilisation", format!("{:.2}", brush.setting("stabilization"))),
        ("filtering", format!("{:.2}", brush.setting("motion_filtering"))),
        ("taper_start", format!("{:.2}", brush.pen_taper.start)),
        ("taper_end", format!("{:.2}", brush.pen_taper.end)),
        ("count", brush.shape.count.to_string()),
        ("hardness", format!("{:.2}", brush.hardness)),
        ("flow", format!("{:.2}", brush.flow)),
        ("shaped", flag(shaped)),
        ("grained", flag(grained)),
        ("least", format!("{:.1}", brush.min_size)),
        ("most", format!("{:.1}", brush.biggest())),
        ("ink_box", format!("{ink_box:.3}")),
        ("ink_round", format!("{ink_round:.3}")),
    ]
}

/// The session the strokes are counted on: its frames drawn one at a time by the test, each waited
/// for.
struct Easel {
    s: Arc<CanvasSession>,
    gpu: Gpu,
    view: wgpu::TextureView,
    to_screen: Affine,
}

impl Easel {
    fn new(gpu: Gpu) -> Easel {
        let s = open(&gpu);
        let view = window_texture(&gpu).create_view(&wgpu::TextureViewDescriptor::default());
        let to_screen = s.shared.lock().view.unwrap().to_screen();
        let easel = Easel { s, gpu, view, to_screen };
        easel.settle();
        easel
    }

    /// Draws a frame and waits for the GPU to be done with it: how long the draw took, ms.
    fn frame(&self) -> f64 {
        let began = Instant::now();
        let _ = self.s.draw(&self.view, wgpu::TextureFormat::Rgba8Unorm, WINDOW, Profile::Srgb, began);
        let ms = began.elapsed().as_secs_f64() * 1e3;
        let until = Instant::now() + Duration::from_secs(20);
        while !self.gpu.idle() && Instant::now() < until {
            std::thread::yield_now();
        }
        ms
    }

    /// Frames until nothing is left to lay.
    fn settle(&self) {
        for _ in 0..3000 {
            self.frame();
            if !laying(&self.s) {
                break;
            }
        }
    }

    /// Draws `cell`'s stroke a frame for each `a_frame` of the pen's samples, and counts what it
    /// lays; then takes it back. None for a brush that can't be chosen or is drawn by a plugin.
    fn count(&self, cell: &Cell, a_frame: usize) -> Option<Counted> {
        let began = Instant::now();
        let (brush, across) = choose(&self.s, cell)?;
        if brush.engine.is_some() {
            return None;
        }
        self.settle();
        // (what the last stroke left of the GPU's times and the log's lines isn't this one's)
        let _ = self.s.shared.lock().canvas.as_mut().and_then(|c| c.take_pass_times());
        let _ = heard();
        let _ = crate::stroke_lag::TOLD.with(|told| told.borrow_mut().take());
        let n = (STROKE_S * PEN_HZ) as usize;
        let t0 = next_t0();
        let before = snap(&self.s);
        let mut counted =
            Counted { across, pace: (PEN_HZ / a_frame.max(1) as f64).round() as u32, ..Counted::default() };
        counted.notes = brush_notes(&brush, cell.tool);
        counted.smudge = cell.tool == ToolKind::Smudge;
        let mut last = before;
        let mut frame = |counted: &mut Counted| {
            counted.cpu_ms += self.frame();
            let now = snap(&self.s);
            let laid = [now.in_place - last.in_place, now.dry - last.dry, now.passed - last.passed];
            for (most, laid) in counted.most.iter_mut().zip(laid) {
                *most = (*most).max(laid);
            }
            counted.sent += self.s.shared.lock().canvas.as_deref().map_or(0, |c| c.last_render().sent);
            last = now;
        };
        drop(self.s.touch_down(1, PointerKind::Stylus, vec![pen_sample(self.to_screen, 0, n, t0)]));
        let mut k = 1;
        while k < n {
            let to = (k + a_frame.max(1)).min(n);
            let batch: Vec<PenSample> = (k..to).map(|i| pen_sample(self.to_screen, i, n, t0)).collect();
            drop(self.s.touch_move(1, batch));
            if self.s.kept_input_due().is_some() {
                drop(self.s.touch_tick(t0 + (to - 1) as f64 * 1000.0 / PEN_HZ + 1.0));
            }
            frame(&mut counted);
            counted.frames += 1;
            k = to;
        }
        let lifted = snap(&self.s);
        drop(self.s.touch_up(1, vec![pen_sample(self.to_screen, n, n, t0)]));
        for i in 0..2000 {
            if self.s.kept_input_due().is_none() {
                break;
            }
            drop(self.s.touch_tick(t0 + n as f64 * 1000.0 / PEN_HZ + 4.0 * f64::from(i + 1)));
        }
        for _ in 0..3000 {
            frame(&mut counted);
            counted.frames_after += 1;
            if !laying(&self.s) {
                break;
            }
        }
        counted.line = crate::stroke_lag::TOLD.with(|told| told.borrow_mut().take()).unwrap_or_default();
        // (the GPU's times of its last frames come back a frame or two later)
        self.frame();
        self.frame();
        if let Some(late) = self.s.shared.lock().canvas.as_mut().and_then(|c| c.take_pass_times()) {
            counted.late = late.ms;
        }
        counted.passes = heard().into_iter().find(|l| l.starts_with("that stroke's work")).unwrap_or_default();
        let after = snap(&self.s);
        counted.work = [after.in_place - before.in_place, after.dry - before.dry, after.passed - before.passed];
        counted.after = [after.in_place - lifted.in_place, after.dry - lifted.dry, after.passed - lifted.passed];
        counted.rest = Snap {
            in_place: 0,
            dry: 0,
            passed: 0,
            copied: after.copied - before.copied,
            listed: after.listed - before.listed,
            composited: after.composited - before.composited,
            composites: after.composites - before.composites,
            pieces: after.pieces - before.pieces,
            dispatches: after.dispatches - before.dispatches,
            wet: after.wet - before.wet,
            smudged: after.smudged - before.smudged,
        };
        // the stroke's own stamps laid once
        let (own, second) = laid_once(&self.s);
        let in_place = cell.tool == ToolKind::Paint && (brush.mixes_wet() || brush.laid_in_place());
        counted.stamps = [own.len(), second.len()];
        // (a round tip read texel by texel keeps a pixel's rim: its quad is a shape's)
        let round = note(&counted, "shaped") == "0" && brush.setting("shape_filtering") >= 0.5;
        let ink = (note(&counted, "shaped") == "1").then(|| note(&counted, "ink_round").parse().unwrap_or(1.0));
        let mut outlined = 0.0;
        for s in &own {
            let (all, on) = quad_px(s, round);
            counted.quads_all += all;
            counted.quads_on += on;
            outlined += on * outline_share(s, ink);
            if in_place {
                counted.net[0] += canvas_work(s, true);
            } else {
                counted.net[1] += canvas_work(s, false);
                counted.net_quads += on;
            }
        }
        for s in &second {
            let (all, on) = quad_px(s, false);
            counted.quads_all += all;
            counted.quads_on += on;
            counted.net[1] += canvas_work(s, false);
            counted.net_quads += on;
        }
        // (only the stamp pass draws quads: not paint laid in place or by its rule; a dual brush's
        // second has a shape of its own, not read here)
        let drawn = !in_place && counted.work[2] == 0 && second.is_empty() && cell.tool != ToolKind::Smudge;
        counted.outlined = if drawn && counted.quads_on > 0.0 { outlined / counted.quads_on } else { 1.0 };
        if a_frame <= 4 {
            counted.cover = cover(&own, brush.hardness, across);
        }
        // taken back, the layer as it was for the next
        let _ = self.s.undo();
        self.settle();
        counted.wall_ms = began.elapsed().as_secs_f64() * 1e3;
        Some(counted)
    }
}

/// The strokes counted, by what they are (see [`Cell::key`]).
type Counts = HashMap<(String, String, &'static str, u32), (Cell, Counted)>;

/// How far across `cell`'s brush is at the size asked for, as near as it goes.
fn across_of(s: &CanvasSession, cell: &Cell) -> Option<f32> {
    let st = s.shared.lock();
    let brush = st.library.get(cell.at.0 as usize)?.brushes.get(cell.at.1 as usize)?;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if brush.diameter(mid) < cell.size { lo = mid } else { hi = mid }
    }
    Some(brush.diameter(hi))
}

/// The heading of the count's rows, and a row.
fn census_heading(notes: &[(&'static str, String)]) -> String {
    let mut h: Vec<String> =
        ["stock", "set", "brush", "tool", "size", "across", "pace"].iter().map(|s| (*s).to_owned()).collect();
    h.extend(notes.iter().map(|(name, _)| (*name).to_owned()));
    for name in [
        "frames",
        "frames_after",
        "in_place",
        "dry",
        "passed",
        "in_place_most",
        "dry_most",
        "passed_most",
        "in_place_after",
        "dry_after",
        "passed_after",
        "sent",
        "copied",
        "listed",
        "composited",
        "composites",
        "pieces",
        "dispatches",
        "wet_px",
        "smudged_px",
        "stamps",
        "second_stamps",
        "net_in_place",
        "net_dry",
        "net_quads",
        "quads_all",
        "quads_on",
        "cover_visits",
        "cover_clear",
        "cover_full",
        "cover_painted",
        "k",
        "again",
        "cpu_ms",
        "wall_ms",
        "late_ms",
        "line",
        "passes",
    ] {
        h.push(name.to_owned());
    }
    h.join("\t")
}

fn census_row(cell: &Cell, c: &Counted) -> String {
    let mut r: Vec<String> = vec![
        u8::from(cell.stock).to_string(),
        field(&cell.set),
        field(&cell.brush),
        tool_name(cell.tool).to_owned(),
        format!("{:.0}", cell.size),
        format!("{:.1}", c.across),
        c.pace.to_string(),
    ];
    r.extend(c.notes.iter().map(|(_, value)| field(value)));
    r.extend([c.frames.to_string(), c.frames_after.to_string()]);
    r.extend(c.work.iter().chain(&c.most).chain(&c.after).map(u64::to_string));
    r.extend(
        [
            c.sent,
            c.rest.copied,
            c.rest.listed,
            c.rest.composited,
            c.rest.composites,
            c.rest.pieces,
            c.rest.dispatches,
            c.rest.wet,
            c.rest.smudged,
            c.stamps[0] as u64,
            c.stamps[1] as u64,
            c.net[0],
            c.net[1],
        ]
        .iter()
        .map(u64::to_string),
    );
    r.extend(
        [c.net_quads, c.quads_all, c.quads_on, c.cover.visits, c.cover.clear, c.cover.full, c.cover.painted]
            .iter()
            .map(|v| format!("{v:.0}")),
    );
    r.extend([
        format!("{:.3}", c.k()),
        format!("{:.4}", c.again()),
        format!("{:.1}", c.cpu_ms),
        format!("{:.0}", c.wall_ms),
    ]);
    r.push(c.late.iter().map(|ms| format!("{ms:.3}")).collect::<Vec<_>>().join(","));
    r.push(field(&c.line));
    r.push(field(&c.passes));
    r.join("\t")
}

/// A file of rows in the table's folder, begun anew.
struct Rows {
    file: std::fs::File,
    headed: bool,
}

impl Rows {
    fn new(folder: &std::path::Path, name: &str) -> Rows {
        let file = std::fs::File::create(folder.join(name)).expect("the table's file");
        Rows { file, headed: false }
    }

    fn head(&mut self, heading: &str) {
        if !self.headed {
            self.headed = true;
            self.add(heading);
        }
    }

    fn add(&mut self, row: &str) {
        let _ = writeln!(self.file, "{row}");
        let _ = self.file.flush();
    }
}

/// A frame the timed window showed: when (ms from the bench's beginning) it was shown and the GPU
/// done with it, the submissions and the work of strokes' stamps it laid, the time of the newest
/// sample it took (as the pen's clock has it), each part's stamps given by then and of them laid,
/// and whether the stroke was all laid by it (ended, nothing left).
#[derive(Clone, Debug, Default)]
struct Framed {
    shown_ms: f64,
    done_ms: f64,
    sent: u64,
    work: u64,
    newest: f64,
    given: [usize; 2],
    laid: [usize; 2],
    settled: bool,
}

/// The window the render loop draws into for the timed strokes: an offscreen texture, its frames
/// waiting for the GPU to get through the one before as the tablets' do (two at a time after a frame
/// of light work where `overlap`), each frame shown noted (see [`Framed`]) and handed to a thread
/// that waits for the GPU to be done with it.
struct Window {
    texture: wgpu::Texture,
    gpu: Gpu,
    in_flight: InFlight<procraft_gpu::Sent>,
    shared: Arc<crate::Shared>,
    began: Instant,
    frames: std::sync::mpsc::Sender<(Framed, procraft_gpu::Sent)>,
}

impl Screen for Window {
    type Image = wgpu::Texture;

    fn configure(&mut self, _gpu: &Gpu, _size: (u32, u32), _wide: bool) -> Option<(wgpu::TextureFormat, Profile)> {
        Some((wgpu::TextureFormat::Rgba8Unorm, Profile::Srgb))
    }

    fn acquire(&mut self) -> Acquired<wgpu::Texture> {
        Acquired::Ready(self.texture.clone())
    }

    fn view(&self, image: &wgpu::Texture) -> wgpu::TextureView {
        image.create_view(&Default::default())
    }

    fn present(&mut self, _image: wgpu::Texture) {
        let mut framed = {
            let st = self.shared.lock();
            let c = st.canvas.as_deref();
            let part = |second: bool| c.map_or((0, 0), |c| c.part_stamps_queued(second));
            let ((q1, g1), (q2, g2)) = (part(false), part(true));
            let note = c.map(procraft_gpu::Canvas::last_render).unwrap_or_default();
            let left = c.is_some_and(|c| c.lays_over_frames() || c.catching_up() || c.relaying());
            Framed {
                sent: note.sent,
                work: note.in_place + note.dry,
                newest: st.drawn_at,
                given: [g1, g2],
                laid: [g1.saturating_sub(q1), g2.saturating_sub(q2)],
                settled: st.stroke.is_none() && !left,
                ..Framed::default()
            }
        };
        self.in_flight.shown(self.gpu.sent());
        framed.shown_ms = self.began.elapsed().as_secs_f64() * 1e3;
        let _ = self.frames.send((framed, self.gpu.sent()));
    }

    fn laid(&mut self, load: crate::frame_loop::Load) {
        self.in_flight.laid(load);
    }

    fn gpu_idle(&mut self) -> bool {
        self.gpu.idle()
    }

    fn behind(&mut self) -> bool {
        let gpu = &self.gpu;
        self.in_flight.behind(|s| gpu.finished(s))
    }
}

/// A session whose frames the tablets' render loop draws, on a GPU of its own to model as a
/// device's: for the timed strokes.
struct Bench {
    s: Arc<CanvasSession>,
    gpu: Gpu,
    to_screen: Affine,
    began: Instant,
    frames: Arc<Mutex<Vec<Framed>>>,
    lines: Arc<Mutex<Vec<String>>>,
    render: Option<std::thread::JoinHandle<()>>,
    ends: Option<std::thread::JoinHandle<()>>,
}

impl Bench {
    fn new(gpu: Gpu, device: &Device) -> Bench {
        let s = open(&gpu);
        s.shared.set_touch_mail_on(true);
        let began = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel::<(Framed, procraft_gpu::Sent)>();
        let frames = Arc::new(Mutex::new(Vec::new()));
        // the GPU's end of each frame shown, looked for in turn
        let ends = {
            let (gpu, frames) = (gpu.clone(), Arc::clone(&frames));
            std::thread::Builder::new()
                .name("ends".into())
                .spawn(move || {
                    for (mut f, sent) in rx {
                        while !gpu.finished(&sent) && !gpu.is_lost() {
                            std::thread::sleep(Duration::from_micros(250));
                        }
                        f.done_ms = began.elapsed().as_secs_f64() * 1e3;
                        frames.lock().unwrap_or_else(PoisonError::into_inner).push(f);
                    }
                })
                .unwrap()
        };
        let mut window = Window {
            texture: window_texture(&gpu),
            gpu: gpu.clone(),
            in_flight: InFlight::new(device.overlap),
            shared: Arc::clone(&s.shared),
            began,
            frames: tx,
        };
        {
            let mut st = s.shared.lock();
            st.reconfigure = true;
            st.needs_frame = true;
            st.frame_spacing = crate::frame::frame_spacing(device.hz);
        }
        let lines = Arc::new(Mutex::new(Vec::new()));
        let render = {
            let (shared, lines) = (Arc::clone(&s.shared), Arc::clone(&lines));
            std::thread::Builder::new()
                .name("render".into())
                .spawn(move || {
                    crate::frame_loop::draw_loop(&shared, &mut window, || {
                        // (a stroke's line is told on this thread, with the frame that ends laying it)
                        if let Some(line) = crate::stroke_lag::TOLD.with(|told| told.borrow_mut().take()) {
                            lines.lock().unwrap_or_else(PoisonError::into_inner).push(line);
                        }
                    });
                })
                .unwrap()
        };
        let to_screen = s.shared.lock().view.unwrap().to_screen();
        let bench = Bench { s, gpu, to_screen, began, frames, lines, render: Some(render), ends: Some(ends) };
        let _ = bench.wait_laid(Duration::from_secs(30));
        bench
    }

    fn now_ms(&self) -> f64 {
        self.began.elapsed().as_secs_f64() * 1e3
    }

    /// Waits until nothing is left to lay and the GPU is done, `most` at the most: whether it is.
    fn wait_laid(&self, most: Duration) -> bool {
        let until = Instant::now() + most;
        loop {
            if !laying(&self.s) && (self.gpu.is_lost() || self.gpu.idle()) {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The first `drawn` of a stroke of `n` samples, each handed over as it comes in the pen's own
    /// time, then the lift: when each came (ms from the bench's beginning), the lift's last.
    fn pen(&self, drawn: usize, n: usize, t0: f64) -> Vec<f64> {
        let mut arrived = Vec::with_capacity(drawn + 1);
        let pen = Instant::now();
        arrived.push(self.now_ms());
        drop(self.s.touch_down(1, PointerKind::Stylus, vec![pen_sample(self.to_screen, 0, n, t0)]));
        for k in 1..drawn {
            let due = pen + Duration::from_secs_f64(k as f64 / PEN_HZ);
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            arrived.push(self.now_ms());
            drop(self.s.touch_move(1, vec![pen_sample(self.to_screen, k, n, t0)]));
            if self.s.kept_input_due().is_some() {
                drop(self.s.touch_tick(t0 + k as f64 * 1000.0 / PEN_HZ + 1.0));
            }
        }
        arrived.push(self.now_ms());
        drop(self.s.touch_up(1, vec![pen_sample(self.to_screen, drawn, n, t0)]));
        for i in 0..2000 {
            if self.s.kept_input_due().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
            drop(self.s.touch_tick(t0 + drawn as f64 * 1000.0 / PEN_HZ + 4.0 * f64::from(i + 1)));
        }
        arrived
    }

    /// Whether strokes' own ends are laid thinner while the GPU is behind (see the canvas's
    /// `tip_pace.rs`), as they are unless a stroke is timed with them whole.
    fn own_tips_paced(&self, on: bool) {
        if let Some(canvas) = self.s.shared.lock().canvas.as_mut() {
            canvas.set_own_tips_paced(on);
        }
    }

    /// The GPU as it is again, what is left laid, the last stroke taken back.
    fn take_back(&self) {
        procraft_gpu::model_slow(&self.gpu.device, None);
        let _ = self.wait_laid(Duration::from_secs(60));
        let _ = self.s.undo();
        let _ = self.wait_laid(Duration::from_secs(30));
    }

    /// `cell`'s stroke in its own time on the GPU modelled as `model`, after a short one of the
    /// same brush (so the canvas has seen the GPU at its work, as it has in the midst of drawing):
    /// see [`Timed`]. None for a brush that can't be chosen.
    fn time(&self, cell: &Cell, model: SlowModel) -> Option<Timed> {
        let (brush, across) = choose(&self.s, cell)?;
        if brush.engine.is_some() {
            return None;
        }
        let _ = self.wait_laid(Duration::from_secs(30));
        let n = (STROKE_S * PEN_HZ) as usize;
        // the short stroke before it
        procraft_gpu::model_slow_by_piece(&self.gpu.device, model);
        let warm = self.pen(n * 3 / 10, n, next_t0());
        let warmed = self.wait_laid(WARM_MOST);
        let warm_ms = self.now_ms() - warm.last().copied().unwrap_or(0.0);
        self.take_back();
        if !warmed {
            let never = f64::INFINITY;
            return Some(Timed {
                across,
                warm_ms: never,
                pen_to_paint: [never; 3],
                painted: 0,
                unpainted: n,
                after_ms: never,
                all_laid: false,
                frames: 0,
                frames_after: 0,
                apart: [0.0; 3],
                gpu_most: 0.0,
                sent: [0.0; 3],
                work_most: 0,
                work: 0,
                line: String::new(),
            });
        }
        // the stroke
        self.frames.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).clear();
        procraft_gpu::model_slow_by_piece(&self.gpu.device, model);
        let t0 = next_t0();
        let arrived = self.pen(n, n, t0);
        let lift_ms = arrived.last().copied().unwrap_or(0.0);
        let all_laid = self.wait_laid(LAID_MOST);
        let after_ms = self.now_ms() - lift_ms;
        // (the frames' ends come from their own thread)
        std::thread::sleep(Duration::from_millis(5));
        let frames: Vec<Framed> = self.frames.lock().unwrap_or_else(PoisonError::into_inner).clone();
        self.take_back();
        let line = self.lines.lock().unwrap_or_else(PoisonError::into_inner).last().cloned().unwrap_or_default();
        // each sample: the first frame to take it, then the first from there to lay all the stamps
        // given by then (or the stroke all laid)
        let start_ms = arrived.first().copied().unwrap_or(0.0);
        let its: Vec<&Framed> = frames.iter().filter(|f| f.shown_ms >= start_ms).collect();
        let (mut pen_to_paint, mut unpainted) = (Vec::new(), 0usize);
        for (k, &came) in arrived.iter().enumerate().take(n) {
            let time = t0 + k as f64 * 1000.0 / PEN_HZ;
            let Some(f) = its.iter().position(|f| f.shown_ms >= came && (f.newest >= time - 1e-6 || f.settled)) else {
                unpainted += 1;
                continue;
            };
            let given = its[f].given;
            match its[f..].iter().find(|g| g.settled || (g.laid[0] >= given[0] && g.laid[1] >= given[1])) {
                Some(g) => pen_to_paint.push(g.done_ms - came),
                None => unpainted += 1,
            }
        }
        let drawing: Vec<&&Framed> = its.iter().filter(|f| f.shown_ms <= lift_ms).collect();
        let apart: Vec<f64> = drawing.windows(2).map(|w| w[1].shown_ms - w[0].shown_ms).collect();
        let gpu: Vec<f64> = its.windows(2).map(|w| w[1].done_ms - w[1].shown_ms.max(w[0].done_ms)).collect();
        let sent: Vec<f64> = its.iter().filter(|f| f.work > 0).map(|f| f.sent as f64).collect();
        Some(Timed {
            across,
            warm_ms,
            pen_to_paint: spread(&pen_to_paint),
            painted: pen_to_paint.len(),
            unpainted,
            after_ms,
            all_laid,
            frames: drawing.len(),
            frames_after: its.len() - drawing.len(),
            apart: spread(&apart),
            gpu_most: spread(&gpu)[2],
            sent: spread(&sent),
            work_most: its.iter().map(|f| f.work).max().unwrap_or(0),
            work: its.iter().map(|f| f.work).sum(),
            line,
        })
    }

    /// Ends its threads.
    fn close(mut self) -> u64 {
        procraft_gpu::model_slow(&self.gpu.device, None);
        {
            let mut st = self.s.shared.lock();
            st.stop = true;
            self.s.shared.wake.notify_all();
        }
        if let Some(render) = self.render.take() {
            let _ = render.join();
        }
        if let Some(ends) = self.ends.take() {
            let _ = ends.join();
        }
        self.gpu.errors()
    }
}

/// What a stroke came to in its own time on a modelled GPU: how far across; how long the short
/// stroke before it took to be all laid from its lift (ms); each sample's pen to paint (from its
/// being handed over to the GPU done with the frame that laid its stamps: the median, the 95th
/// percentile and the most, ms), the samples that counts and those never seen painted; how long
/// after the lift the stroke was all laid and the GPU done (ms), or that it wasn't within
/// [`LAID_MOST`] (never, where the short stroke before it wasn't within [`WARM_MOST`]); the frames shown until the lift and after, how far apart those until the lift came
/// and the GPU's longest while at one; the submissions a frame; the most work of stamps a frame laid,
/// and all its frames laid; and the app's own line of the stroke.
#[derive(Clone, Debug)]
struct Timed {
    across: f32,
    warm_ms: f64,
    pen_to_paint: [f64; 3],
    painted: usize,
    unpainted: usize,
    after_ms: f64,
    all_laid: bool,
    frames: usize,
    frames_after: usize,
    apart: [f64; 3],
    gpu_most: f64,
    sent: [f64; 3],
    work_most: u64,
    work: u64,
    line: String,
}

const TIMED_HEADING: &str = "device\tswitch\tstock\tset\tbrush\ttool\tsize\tacross\tk\tload\twarm_ms\tp2p_median\tp2p_p95\tp2p_most\t\
                             painted\tunpainted\tafter_ms\tall_laid\tframes\tframes_after\tapart_median\tapart_p95\tapart_most\t\
                             gpu_most\tsent_median\tsent_most\twork_most\twork\tline";

fn timed_row(device: &Device, switch: &str, cell: &Cell, k: f64, load: f64, t: &Timed) -> String {
    [
        device.name.clone(),
        switch.to_owned(),
        u8::from(cell.stock).to_string(),
        field(&cell.set),
        field(&cell.brush),
        tool_name(cell.tool).to_owned(),
        format!("{:.0}", cell.size),
        format!("{:.1}", t.across),
        format!("{k:.3}"),
        format!("{load:.0}"),
        format!("{:.0}", t.warm_ms),
        format!("{:.0}", t.pen_to_paint[0]),
        format!("{:.0}", t.pen_to_paint[1]),
        format!("{:.0}", t.pen_to_paint[2]),
        t.painted.to_string(),
        t.unpainted.to_string(),
        format!("{:.0}", t.after_ms),
        u8::from(t.all_laid).to_string(),
        t.frames.to_string(),
        t.frames_after.to_string(),
        format!("{:.0}", t.apart[0]),
        format!("{:.0}", t.apart[1]),
        format!("{:.0}", t.apart[2]),
        format!("{:.0}", t.gpu_most),
        format!("{:.0}", t.sent[0]),
        format!("{:.0}", t.sent[2]),
        t.work_most.to_string(),
        t.work.to_string(),
        field(&t.line),
    ]
    .join("\t")
}

/// `cell`'s brush in `s`'s library without what makes the end it shows ahead of what it lays for
/// good (its smoothing and its tapers, its second's too): the brush as it was, to put back.
fn without_tip(s: &CanvasSession, cell: &Cell) -> Option<Brush> {
    let mut st = s.shared.lock();
    let brush = st.library.get_mut(cell.at.0 as usize)?.brushes.get_mut(cell.at.1 as usize)?;
    let was = brush.clone();
    let plain = |b: &mut Brush| {
        let none = Taper { start: 0.0, end: 0.0, size: 0.0, opacity: 0.0 };
        (b.streamline, b.pressure_smoothing) = (0.0, 0.0);
        b.set_setting("stabilization", 0.0);
        b.set_setting("motion_filtering", 0.0);
        (b.pen_taper, b.touch_taper) = (none.clone(), none);
    };
    plain(brush);
    if let Some(second) = brush.secondary.as_deref_mut() {
        plain(second);
    }
    Some(was)
}

fn put_back(s: &CanvasSession, cell: &Cell, was: Brush) {
    let mut st = s.shared.lock();
    if let Some(brush) = st.library.get_mut(cell.at.0 as usize).and_then(|set| set.brushes.get_mut(cell.at.1 as usize))
    {
        *brush = was;
    }
}

/// The strokes to measure of the brushes `brushes`: each at each of `sizes` with each of `tools`.
fn cells(brushes: &[((u32, u32), String, String)], stock: bool, tools: &[ToolKind], sizes: &[f32]) -> Vec<Cell> {
    let mut all = Vec::new();
    for &tool in tools {
        for &size in sizes {
            for (at, set, brush) in brushes {
                all.push(Cell { at: *at, set: set.clone(), brush: brush.clone(), stock, tool, size });
            }
        }
    }
    all
}

/// The table (see the module's notes).
#[test]
#[ignore = "the lag table: minutes of strokes; run alone with --ignored --nocapture --test-threads=1"]
fn the_lag_table() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let folder = env_s("LAG_TABLE_OUT")
        .map_or_else(|| std::env::temp_dir().join("procraft-lag-table"), std::path::PathBuf::from);
    std::fs::create_dir_all(&folder).expect("the table's folder");
    let began = Instant::now();
    let mut summary = Rows::new(&folder, "summary.txt");
    let mut say = |line: String| {
        println!("{line}");
        summary.add(&line);
    };
    let devices = Device::all();
    say(format!(
        "the lag table, on {}; devices {devices:?}",
        if gpu.is_gl() { "OpenGL" } else { "this machine's GPU" }
    ));
    let tools: Vec<ToolKind> = env_s("LAG_TABLE_TOOLS")
        .unwrap_or_else(|| "paint,erase,smudge".to_owned())
        .split(',')
        .filter_map(|t| match t.trim() {
            "paint" => Some(ToolKind::Paint),
            "erase" => Some(ToolKind::Erase),
            "smudge" => Some(ToolKind::Smudge),
            _ => None,
        })
        .collect();
    let sizes: Vec<f32> = env_s("LAG_TABLE_SIZES")
        .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect())
        .unwrap_or_else(|| SIZES.to_vec());
    let only: Vec<String> = env_s("LAG_TABLE_BRUSHES")
        .map(|s| s.split(',').map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect())
        .unwrap_or_default();
    let every = env_f("LAG_TABLE_EVERY", 1.0).max(1.0) as usize;

    // ---- the count ----
    let easel = Easel::new(gpu.clone());
    let stock_sets = easel.s.shared.lock().library.len();
    let brushes: Vec<((u32, u32), String, String)> = library(&easel.s, 0, stock_sets)
        .into_iter()
        .filter(|(_, _, name)| only.is_empty() || only.iter().any(|o| name.to_lowercase().contains(o)))
        .step_by(every)
        .collect();
    say(format!("{} brushes of {} sets; sizes {sizes:?}; tools {:?}", brushes.len(), stock_sets, tools));
    let mut census = Rows::new(&folder, "census.tsv");
    let mut counts: Counts = HashMap::new();
    let census_until = began + Duration::from_secs_f64(env_f("LAG_TABLE_CENSUS_S", 1500.0));
    // painting first (a frame for each four samples, then one for each sixteen), then erasing so,
    // then smudging (which shows no end ahead of itself): what the time doesn't reach is left out,
    // and said
    let (mut left_out, mut panicked) = (0usize, 0usize);
    let mut seen: HashMap<(String, String, &'static str), Vec<f32>> = HashMap::new();
    let mut count = |cell: &Cell, a_frame: usize, keep: bool, counts: &mut Counts, census: &mut Rows| {
        // (a stroke that panics is left out and said; after three, so are the rest)
        if Instant::now() >= census_until || easel.gpu.is_lost() || panicked >= 3 {
            left_out += 1;
            return;
        }
        // (a size the brush doesn't go to is the one before it again)
        let Some(across) = across_of(&easel.s, cell) else { return };
        let drawn = seen.entry((cell.set.clone(), cell.brush.clone(), tool_name(cell.tool))).or_default();
        let again = drawn.iter().any(|d| (d - across).abs() <= 0.02 * across);
        if keep {
            if again {
                return;
            }
            drawn.push(across);
        } else if !counts.contains_key(&cell.key()) {
            return;
        }
        let counted = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| easel.count(cell, a_frame))) {
            Ok(Some(counted)) => counted,
            Ok(None) => return,
            Err(_) => {
                panicked += 1;
                return eprintln!(
                    "PANICKED: {} / {} ({}, {} px)",
                    cell.set,
                    cell.brush,
                    tool_name(cell.tool),
                    cell.size
                );
            }
        };
        census.head(&census_heading(&counted.notes));
        census.add(&census_row(cell, &counted));
        if keep {
            counts.insert(cell.key(), (cell.clone(), counted));
        }
    };
    for &tool in &tools {
        for cell in cells(&brushes, true, &[tool], &sizes) {
            count(&cell, 4, true, &mut counts, &mut census);
        }
        if tool != ToolKind::Smudge {
            for cell in cells(&brushes, true, &[tool], &sizes) {
                count(&cell, 16, false, &mut counts, &mut census);
            }
        }
    }
    say(format!(
        "counted {} strokes in {:.0} s ({left_out} left out for time, {panicked} panicked); GPU errors {}",
        counts.len(),
        began.elapsed().as_secs_f64(),
        easel.gpu.errors()
    ));
    summarise_counts(&counts, &devices, &mut say);

    // ---- the timing ----
    let timed_s = env_f("LAG_TABLE_TIMED_S", 1500.0);
    let per_gpu = env_f("LAG_TABLE_TIMED_PER_GPU", 70.0) as usize;
    let switched = env_f("LAG_TABLE_SWITCHED", 8.0) as usize;
    let only_switch = env_s("LAG_TABLE_ONLY_SWITCH");
    let kinds = env_s("LAG_TABLE_KINDS");
    let of_kind = |e: &(Cell, Counted)| {
        let is = |k: &str| k.split(',').any(|k| k.trim() == kind(&e.0, &e.1));
        kinds.as_deref().is_none_or(is)
    };
    let mut timed = Rows::new(&folder, "timed.tsv");
    timed.head(TIMED_HEADING);
    let timing_began = Instant::now();
    let mut results: Vec<(String, String, Cell, f64, Timed)> = Vec::new();
    'devices: for (d, device) in devices.iter().enumerate() {
        if timed_s <= 0.0 || per_gpu == 0 {
            break;
        }
        // each device its share of the time
        let until = timing_began + Duration::from_secs_f64(timed_s * (d + 1) as f64 / devices.len() as f64);
        // the strokes whose own work is a tenth of the GPU's time or more, as many as fit spread
        // evenly from the heaviest down, with ten of the lighter ones; and, to be timed again with
        // each cause taken away, some of those between a third of its time and six times it
        let mut all: Vec<&(Cell, Counted)> = counts.values().filter(|e| of_kind(e)).collect();
        all.sort_by(|a, b| b.1.load(device).total_cmp(&a.1.load(device)).then(a.0.key().cmp(&b.0.key())));
        let heavy = all.iter().take_while(|e| e.1.load(device) >= 100.0).count();
        let (heavier, lighter) = all.split_at(heavy);
        let step = heavy.div_ceil(per_gpu.saturating_sub(10).max(1)).max(1);
        let mut chosen: Vec<(&(Cell, Counted), bool)> = heavier.iter().step_by(step).map(|e| (*e, false)).collect();
        chosen.extend(lighter.iter().step_by((lighter.len() / 10).max(1)).take(10).map(|e| (*e, false)));
        let between: Vec<&(Cell, Counted)> =
            all.iter().copied().filter(|e| (300.0..6000.0).contains(&e.1.load(device))).collect();
        let step = between.len().div_ceil(switched.max(1)).max(1);
        for e in between.iter().step_by(step).take(switched) {
            match chosen.iter_mut().find(|c| c.0.0.key() == e.0.key()) {
                Some(c) => c.1 = true,
                None => chosen.push((*e, true)),
            }
        }
        // (in no order, the same each run: what the time doesn't reach is no kind of stroke's alone)
        let mut seed = 0x2545_f491u32;
        for i in (1..chosen.len()).rev() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            chosen.swap(i, (seed >> 8) as usize % (i + 1));
        }
        say(format!(
            "{}: {heavy} of {} strokes are a tenth of its GPU's time or more; timing {}",
            device.name,
            counts.len(),
            chosen.len()
        ));
        let Ok(gpu) = Gpu::headless() else { break };
        let bench = Bench::new(gpu, device);
        for (i, (entry, with_switches)) in chosen.iter().enumerate() {
            if Instant::now() >= until || bench.gpu.is_lost() {
                say(format!("{}: out of time after {i} strokes", device.name));
                break;
            }
            let (cell, counted) = (&entry.0, &entry.1);
            let (k, load) = (counted.k(), counted.load(device));
            // (a stroke shows an end of its own where it is neither a dual brush's nor laid in place)
            let own_tip = counted.work[0] == 0 && note(counted, "dual") == "0";
            let mut switches = vec![""];
            if *with_switches || only_switch.is_some() {
                switches.extend(SWITCHES.iter().filter(|s| match **s {
                    "tips_whole" => own_tip,
                    "stamps_free" => counted.work[1] > 0,
                    "passes_free" => counted.work[2] > 0,
                    "in_place_free" => counted.work[0] > 0,
                    "outlined" => counted.outlined < 0.97,
                    _ => true,
                }));
                switches.retain(|s| s.is_empty() || only_switch.as_deref().is_none_or(|only| only == *s));
            }
            for switch in switches {
                let was = if switch == "no_tip" { without_tip(&bench.s, cell) } else { None };
                bench.own_tips_paced(switch != "tips_whole");
                let t = bench.time(cell, device.model(counted, switch));
                bench.own_tips_paced(true);
                if let Some(was) = was {
                    put_back(&bench.s, cell, was);
                }
                let Some(t) = t else { continue };
                timed.add(&timed_row(device, switch, cell, k, load, &t));
                results.push((device.name.clone(), switch.to_owned(), cell.clone(), load, t));
            }
        }
        let errors = bench.close();
        if errors > 0 {
            say(format!("{}: {errors} GPU validation errors", device.name));
            break 'devices;
        }
    }
    summarise_timed(&results, &mut say);

    // ---- brushes of people's own ----
    if let Some(corpus) = env_s("LAG_TABLE_CORPUS") {
        let worst = env_f("LAG_TABLE_CORPUS_WORST", 30.0) as usize;
        let until = Instant::now() + Duration::from_secs_f64(env_f("LAG_TABLE_CORPUS_S", 600.0));
        let mut files = Vec::new();
        let mut folders = vec![std::path::PathBuf::from(&corpus)];
        while let Some(within) = folders.pop() {
            for entry in std::fs::read_dir(&within).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files.sort();
        let mut read = 0usize;
        for path in &files {
            let Ok(bytes) = std::fs::read(path) else { continue };
            let name = path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
            if easel.s.import_any_brushes(bytes, name, 0).is_some() {
                read += 1;
            }
        }
        let sets = easel.s.shared.lock().library.len();
        let theirs = library(&easel.s, 0, sets.saturating_sub(stock_sets));
        say(format!("{read} of {} files read: {} brushes of people's own", files.len(), theirs.len()));
        // each once, painting at the size one stroke in ten is drawn at or past; then the heaviest
        // (for the first device) at every size
        let mut census = Rows::new(&folder, "corpus.tsv");
        let mut first: Vec<(Cell, Counted)> = Vec::new();
        for cell in cells(&theirs, false, &[ToolKind::Paint], &[120.0]) {
            if Instant::now() >= until || easel.gpu.is_lost() {
                break;
            }
            let Some(counted) = easel.count(&cell, 4) else { continue };
            census.head(&census_heading(&counted.notes));
            census.add(&census_row(&cell, &counted));
            first.push((cell, counted));
        }
        if let Some(device) = devices.first() {
            first.sort_by(|a, b| b.1.load(device).total_cmp(&a.1.load(device)));
            say(format!("of {} counted at 120 px, the heaviest for {}:", first.len(), device.name));
            for (cell, c) in first.iter().take(worst) {
                say(format!(
                    "  {:>7.0} ms a second, {:>3.0}% laid again: {} / {} ({:.0} px)",
                    c.load(device),
                    c.again() * 100.0,
                    cell.set,
                    cell.brush,
                    c.across
                ));
            }
            let heaviest: Vec<((u32, u32), String, String)> =
                first.iter().take(worst).map(|(c, _)| (c.at, c.set.clone(), c.brush.clone())).collect();
            let others: Vec<f32> = sizes.iter().copied().filter(|s| (s - 120.0).abs() > 1.0).collect();
            for cell in cells(&heaviest, false, &tools, &others) {
                if Instant::now() >= until || easel.gpu.is_lost() {
                    break;
                }
                let Some(counted) = easel.count(&cell, 4) else { continue };
                census.add(&census_row(&cell, &counted));
            }
        }
    }
    say(format!(
        "done in {:.0} s; GPU errors {}; rows in {}",
        began.elapsed().as_secs_f64(),
        easel.gpu.errors(),
        folder.display()
    ));
}

/// What a counted stroke's brush was noted to have of `name` (see [`brush_notes`]).
fn note<'a>(c: &'a Counted, name: &str) -> &'a str {
    c.notes.iter().find(|(n, _)| *n == name).map_or("", |(_, v)| v.as_str())
}

/// What kind of stroke a counted one is, as people's logs name them.
fn kind(cell: &Cell, c: &Counted) -> String {
    let note = |name: &str| note(c, name);
    let mut kind = Vec::new();
    if cell.tool != ToolKind::Paint {
        kind.push(tool_name(cell.tool));
    }
    if note("dual") == "1" {
        kind.push("dual");
    }
    if cell.tool == ToolKind::Paint && note("wet") == "1" {
        kind.push("wet");
    }
    match note("laid") {
        "built up by its rule" if cell.tool != ToolKind::Smudge => kind.push("rule"),
        "laid in place" if cell.tool == ToolKind::Paint => kind.push("in place"),
        _ => {}
    }
    if kind.is_empty() { "plain".to_owned() } else { kind.join(" ") }
}

/// The count in short: by kind of stroke and size, how many strokes, how heavy their own work is
/// for each device (the GPU's ms a second of the stroke: the median and the most, and how many are
/// past half its time), and how much of the work laid the stroke's stamps laid once don't account
/// for; then the heaviest strokes for the first device.
fn summarise_counts(counts: &Counts, devices: &[Device], say: &mut impl FnMut(String)) {
    let mut by: std::collections::BTreeMap<(String, u32), Vec<&(Cell, Counted)>> = std::collections::BTreeMap::new();
    for entry in counts.values() {
        by.entry((kind(&entry.0, &entry.1), entry.0.size.round() as u32)).or_default().push(entry);
    }
    say("kind, size: strokes; laid again (median); for each device, its GPU's ms a second of the stroke at the \
         stroke's own work (median, most) and the strokes past half its time"
        .to_owned());
    for ((kind, size), entries) in &by {
        let again: Vec<f64> = entries.iter().map(|(_, c)| c.again()).collect();
        let mut line =
            format!("  {kind:<22} {size:>4} px: {:>3}; again {:>3.0}%", entries.len(), spread(&again)[0] * 100.0);
        for device in devices {
            let loads: Vec<f64> = entries.iter().map(|(_, c)| c.load(device)).collect();
            let [median, _, most] = spread(&loads);
            let past = loads.iter().filter(|l| **l >= 500.0).count();
            line.push_str(&format!("; {} {median:.0}, {most:.0}, {past} past", device.name));
        }
        say(line);
    }
    let Some(device) = devices.first() else { return };
    let mut all: Vec<&(Cell, Counted)> = counts.values().collect();
    all.sort_by(|a, b| b.1.load(device).total_cmp(&a.1.load(device)).then(a.0.key().cmp(&b.0.key())));
    say(format!("the heaviest for {}:", device.name));
    for (cell, c) in all.iter().take(40) {
        say(format!(
            "  {:>7.0} ms a second, {:>3.0}% laid again, {} stamps: {} / {} ({}, {:.0} px, {})",
            c.load(device),
            c.again() * 100.0,
            c.stamps[0] + c.stamps[1],
            cell.set,
            cell.brush,
            tool_name(cell.tool),
            c.across,
            kind(cell, c)
        ));
    }
}

/// The timing in short: for each device, how many of the strokes timed were all laid within 50,
/// 150, 500 ms of the lift, later, or not within the wait; the slowest; and what each switch made
/// of the strokes timed with it.
fn summarise_timed(results: &[(String, String, Cell, f64, Timed)], say: &mut impl FnMut(String)) {
    let mut devices: Vec<&String> = results.iter().map(|r| &r.0).collect();
    devices.dedup();
    for device in devices {
        let plain: Vec<&(String, String, Cell, f64, Timed)> =
            results.iter().filter(|r| &r.0 == device && r.1.is_empty()).collect();
        let within = |ms: f64| plain.iter().filter(|r| r.4.all_laid && r.4.after_ms <= ms).count();
        let never = plain.iter().filter(|r| !r.4.all_laid).count();
        say(format!(
            "{device}: of {} strokes timed, all laid within 50 ms of the lift {}, 150 ms {}, 500 ms {}; not within {} s {never}",
            plain.len(),
            within(50.0),
            within(150.0),
            within(500.0),
            LAID_MOST.as_secs()
        ));
        let mut slowest = plain.clone();
        slowest.sort_by(|a, b| b.4.after_ms.total_cmp(&a.4.after_ms));
        for r in slowest.iter().take(25) {
            say(format!(
                "  after the lift {:>5.0} ms{}, pen to paint {:>5.0} ms (median) {:>5.0} (95th), {:>3} frames {:>4.0} ms apart; \
                 counted {:>6.0} ms a second: {} / {} ({}, {:.0} px)",
                r.4.after_ms,
                if r.4.all_laid { "" } else { " and more" },
                r.4.pen_to_paint[0],
                r.4.pen_to_paint[1],
                r.4.frames,
                r.4.apart[0],
                r.3,
                r.2.set,
                r.2.brush,
                tool_name(r.2.tool),
                r.4.across
            ));
        }
        for r in results.iter().filter(|r| &r.0 == device && !r.1.is_empty()) {
            let Some(base) = plain.iter().find(|p| p.2.key() == r.2.key()) else { continue };
            say(format!(
                "  {:<14} after the lift {:>5.0} ms (as it is {:>5.0}), pen to paint {:>5.0} ms (as it is {:>5.0}): {} ({}, {:.0} px)",
                r.1,
                r.4.after_ms,
                base.4.after_ms,
                r.4.pen_to_paint[0],
                base.4.pen_to_paint[0],
                r.2.brush,
                tool_name(r.2.tool),
                r.4.across
            ));
        }
    }
}
