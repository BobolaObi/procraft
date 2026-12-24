//! The render thread's loop, apart from the window it draws into: it sleeps until a frame is asked
//! for (or one is due), draws it, and presents it. Nothing changing on screen, it draws nothing and
//! doesn't wake; the app away, it draws nothing at all; a window that gives no image is asked again
//! less and less often, never in a tight loop.
// (the desktop draws from its own loop: only the tablet apps' render thread and the tests use it)
#![cfg_attr(not(any(target_os = "android", target_os = "ios", test)), allow(dead_code))]

use std::time::{Duration, Instant};

use procraft_engine::profile::Profile;
use procraft_gpu::{Gpu, wgpu};

use crate::Shared;
use crate::activity::Counts;
use crate::pacing::{Pacer, Plan, Timeline};

/// What the render loop draws into: the window's surface, or a test's stand-in for one.
pub(crate) trait Screen {
    /// An image of the window, drawn into and then presented.
    type Image;

    /// Configures for `size` pixels (asking for wide colour if `wide`): the format drawn in and the
    /// colours the screen shows, or none if it can't be (yet).
    fn configure(&mut self, gpu: &Gpu, size: (u32, u32), wide: bool) -> Option<(wgpu::TextureFormat, Profile)>;

    /// The next image to draw into (waiting for one, if the window has none free).
    fn acquire(&mut self) -> Acquired<Self::Image>;

    /// Where `image` is drawn.
    fn view(&self, image: &Self::Image) -> wgpu::TextureView;

    /// Shows `image`.
    fn present(&mut self, image: Self::Image);

    /// The screen's refreshes as last told, where the system tells them (see [`crate::pacing`]), fresh
    /// or not; `drawing`: frames are being drawn, so they are to be kept told.
    fn refreshes(&mut self, _drawing: bool) -> Option<Timeline> {
        None
    }

    /// Whether the GPU has finished the work sent so far (looked at, not waited for).
    fn gpu_idle(&mut self) -> bool {
        true
    }

    /// Whether the GPU is still at the work sent up to the last frame shown (looked at, never
    /// waited on): the next frame waits for it, the canvas let go meanwhile (see [`COALESCE_MOST`]).
    fn behind(&mut self) -> bool {
        false
    }

    /// What the frame about to be shown gave the GPU to do (see [`Load`]): told before it is
    /// presented, for [`Screen::behind`] (see [`InFlight`]).
    fn laid(&mut self, _load: Load) {}

    /// Whether a frame timed to a latch that then waited for its image (see [`IMAGE_WAIT_MISSES`])
    /// missed that latch: where the window has just the images frames timed so need (the iPad's
    /// three), each one free again by the time the next is begun unless one before wasn't taken
    /// when planned.
    fn image_waits_miss(&self) -> bool {
        false
    }

    /// How long after a latch of the compositor's (see [`Timeline`]) the refresh that shows what it
    /// took comes, where the system tells it: for when a frame shows on the screen (see
    /// [`on_screen`]).
    fn shows_after(&mut self) -> Option<Duration> {
        None
    }
}

/// When a frame handed over at `handed` shows on the screen, as far as the refreshes tell it (an
/// estimate: see `stroke_lag.rs`): at the refresh `shows_after` the compositor's first latch at
/// `handed` or after it (or the one it was planned to be taken at, `taken`, if later: its GPU's
/// part not done by the one before), on the `timeline` told. None where either isn't told.
pub(crate) fn on_screen(
    timeline: Option<Timeline>,
    taken: Option<Instant>,
    handed: Instant,
    shows_after: Option<Duration>,
) -> Option<crate::stroke_lag::OnScreen> {
    let (timeline, after) = (timeline?, shows_after?);
    let latch = timeline.latch_from(handed).max(taken.unwrap_or(handed));
    Some(crate::stroke_lag::OnScreen { at: latch.checked_add(after)?, told: false })
}

/// The most work of strokes' stamps a frame lays (see [`procraft_gpu::Canvas::last_render`]) and
/// counts as light (see [`InFlight`]): a quarter of a mega of work, as many pixels of a pen's dots
/// (a 12 px pen's frame lays some 20k), less than any stamp of paint laid in place (each 256k
/// besides its pixels: wet paint, smudges and blends are never light).
pub(crate) const LIGHT_WORK: u64 = 256 << 10;

/// Whether a frame that laid `note` (none: it showed no canvas) laid light work: little of
/// strokes' stamps (see [`LIGHT_WORK`]), none left for the frames after.
pub(crate) fn light(note: Option<procraft_gpu::RenderNote>) -> bool {
    note.is_none_or(|n| !n.left && n.in_place.saturating_add(n.dry) <= LIGHT_WORK)
}

/// What a frame gave the GPU to do, for whether the next is drawn while it is still at it (see
/// [`InFlight`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Load {
    /// Any more than below.
    #[default]
    Heavy,
    /// Light work of strokes (see [`light`]).
    Light,
    /// Nothing but the canvas shown again as it was, its view moved (a pinch, a fit): no stroke's
    /// work, nothing composited.
    View,
}

impl Load {
    /// Of a frame that laid `note` (none: it showed no canvas); `composited`: it made the picture
    /// again anywhere, or showed something else than the flat canvas.
    pub(crate) fn of(note: Option<procraft_gpu::RenderNote>, composited: bool) -> Load {
        match note {
            Some(n) if !composited && !n.left && n.in_place == 0 && n.dry == 0 => Load::View,
            n if light(n) => Load::Light,
            _ => Load::Heavy,
        }
    }
}

/// What a window's frames keep of the work they sent the GPU, so that a frame waits for the GPU
/// with the canvas let go (see [`Screen::behind`]): the work sent up to the last frame shown and up
/// to the one before, what the last frame gave the GPU to do (see [`Load`]), and whether a frame
/// may be drawn while the GPU is still at one of light work (`overlap`).
///
/// Each frame waiting for the GPU to get through the one before kept a slow GPU's backlog to one
/// frame (it had held the canvas seconds), but a frame then cost the GPU's while and the
/// processor's one after the other: on a Galaxy Tab S9 FE's OpenGL ES a 12 px pen's frames came 32
/// ms apart, each holding the canvas 14 ms (#592). Where `overlap`, a frame is drawn while the GPU
/// is still at the last one where that one laid light work, never more than two frames' work
/// ahead; after a frame of heavy work (a big or wet brush's), the next waits for it as ever, so a
/// heavy brush's frames still wait one at a time (a frame drawn behind one made the canvas's own
/// waits for the GPU, and a call sending work held while the driver's queue was full, hold the
/// canvas: a Watercolor stroke 400 px wide on a modelled Adreno 619 held it 172 ms, against 48).
/// Light or not is the frame's own count of the work it laid, not the GPU's timing. On OpenGL ES and
/// on weak GPUs (see [`overlaps`]).
///
/// After a frame that only showed the canvas through a moved view ([`Load::View`]), the next is
/// drawn while the GPU is still at it on every GPU: a pinch's frames on a strong tablet (3200 by 2136
/// at 144 a second, a frame each 6.9 ms) came as far apart as the processor's while and the GPU's
/// together, and missed refreshes that either alone would have made.
pub(crate) struct InFlight<S> {
    last: Option<S>,
    before: Option<S>,
    overlap: bool,
    /// What the last frame shown gave the GPU to do, and the frame being shown.
    load: Load,
    laid: Load,
}

/// Whether a window's frames go on while the GPU is still at one of light work (see [`InFlight`]): on
/// OpenGL ES (`gl`), and on a `weak` GPU whatever draws on it. A phone's Mali-G71 takes most of a
/// refresh over each frame on Vulkan too, and its slow processor the rest: one after the other
/// since frames came to wait for the GPU on every backend (#595), where they overlapped before.
// (only the tablets' window asks: see `render.rs`)
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub(crate) const fn overlaps(gl: bool, weak: bool) -> bool {
    gl || weak
}

impl<S> InFlight<S> {
    pub(crate) const fn new(overlap: bool) -> Self {
        InFlight { last: None, before: None, overlap, load: Load::Heavy, laid: Load::Heavy }
    }

    /// What the frame about to be shown gave the GPU to do.
    pub(crate) fn laid(&mut self, load: Load) {
        self.laid = load;
    }

    /// A frame was shown, `sent` the work sent up to it (all before it too).
    pub(crate) fn shown(&mut self, sent: S) {
        self.before = self.last.take();
        self.last = Some(sent);
        self.load = std::mem::take(&mut self.laid);
    }

    /// Nothing more to wait for (the device lost).
    // (only the tablets' window loses its device: see `render.rs`)
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub(crate) fn forget(&mut self) {
        (self.last, self.before) = (None, None);
    }

    /// Whether the next frame waits for the GPU (`finished`: whether the GPU is through the work
    /// sent up to a frame, looked at, never waited on).
    pub(crate) fn behind(&mut self, mut finished: impl FnMut(&S) -> bool) -> bool {
        if let Some(before) = &self.before {
            if !finished(before) {
                return true;
            }
            self.before = None;
        }
        let Some(last) = &self.last else { return false };
        if finished(last) {
            self.last = None;
            return false;
        }
        match self.load {
            Load::View => false,
            Load::Light => !self.overlap,
            Load::Heavy => true,
        }
    }
}

/// The longest a frame waits for the GPU to get through the frame before it (and all sent with it):
/// while it waits, the canvas is free (touches, the interface, a save go on), and whatever comes is
/// taken by the frame once the GPU is done, one frame however much came. Drawn at once instead, on
/// a GPU seconds behind, each frame's work queued behind the last, and the canvas was held while a
/// frame's own work waited its turn (2 to 5 s on a tablet's Mali on OpenGL ES). Past this the frame
/// is drawn all the same (a GPU that never finishes is lost, and said so elsewhere).
const COALESCE_MOST: Duration = Duration::from_secs(3);

/// How often a frame waiting for the GPU looks at it again (a frame asked for wakes it sooner).
const BEHIND_LOOK_EVERY: Duration = Duration::from_millis(1);

/// How often the loop, resting while a stroke is open, looks for its pen input waiting for the
/// frames (see `Shared::pen_waits_for_frames`), should an event's wake have come just as it looked.
const PEN_LOOK_EVERY: Duration = Duration::from_millis(4);

/// Frames resting this long (none wanted) are timed to the refreshes again after missing too many
/// latches (see [`Pacer::strained`]).
const REST: Duration = Duration::from_millis(300);

/// A frame timed to its latch that waited this long for the window's image was held up (see
/// [`Screen::image_waits_miss`]): no image was free, the screen not yet done with one.
const IMAGE_WAIT_MISSES: Duration = Duration::from_millis(3);

/// How often the GPU is looked at while a frame handed over may still be being drawn (see
/// [`Pacer::drawn`]).
const GPU_LOOK_EVERY: Duration = Duration::from_micros(500);

/// Looks at the GPU at `now` for the last frame handed over, if its end isn't known yet: drawn, or
/// not by its latch, or not by `next_begins` (the next frame's beginning, which doesn't wait for
/// it). When to look again, if it is still unknown.
fn look_at_gpu<S: Screen>(
    screen: &mut S,
    pacer: &mut Pacer,
    now: Instant,
    next_begins: Option<Instant>,
) -> Option<Instant> {
    let until = pacer.drawn_unknown_until()?;
    if screen.gpu_idle() {
        pacer.drawn(now);
        return None;
    }
    let until = next_begins.map_or(until, |n| n.min(until));
    if now >= until {
        pacer.not_drawn_by(now);
        return None;
    }
    Some((now + GPU_LOOK_EVERY).min(until))
}

/// What asking the window for an image gave.
pub(crate) enum Acquired<T> {
    Ready(T),
    /// One that shows, though the surface would do better configured again.
    Suboptimal(T),
    /// None: the surface must be configured again first.
    Outdated,
    /// None for now (a timeout, the window out of sight).
    Unavailable,
}

/// How long the loop waits before asking again after `failures` asks in a row gave nothing: a few
/// milliseconds at first, doubling to a quarter of a second, so a window that gives no image for
/// a while (or a surface that can't be configured) is asked four times a second, not 250.
pub(crate) fn retry_wait(failures: u32) -> Duration {
    (RETRY_FIRST * 2u32.saturating_pow(failures.min(8))).min(RETRY_MOST)
}

const RETRY_FIRST: Duration = Duration::from_millis(4);
const RETRY_MOST: Duration = Duration::from_millis(250);

/// A frame that holds the canvas longer than this is logged: touches wait on it.
const SLOW_FRAME: Duration = Duration::from_millis(200);

/// How often an image kept while frames are held looks whether they still are (their end wakes
/// it sooner).
const HOLD_LOOK_EVERY: Duration = Duration::from_millis(50);

/// Why the render loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// The session said stop (the window is going).
    Stopped,
    /// The GPU device was lost while the canvas showed: nothing it holds draws again, so the
    /// render thread makes a new one (see `render.rs`).
    Lost,
    /// The canvas's display was found to draw nothing on its Vulkan device (see
    /// [`procraft_gpu::Canvas::check_display`]): the render thread shows it on OpenGL ES instead,
    /// as where Vulkan couldn't make the canvas (see `device::lost::canvas_failed`).
    Unshown,
}

/// What the run is told where the canvas's display drew nothing (see [`Ended::Unshown`]).
pub(crate) const UNSHOWN: &str = "the canvas's display drew nothing on this GPU";

/// Whether the frame loop ends for the canvas in `st` drawing nothing on its device (see
/// [`Ended::Unshown`]): its display's check found it so, and the run can still go to OpenGL ES
/// (see `device::lost::canvas_retried`; on OpenGL ES there is nowhere else to go, and the check's
/// line in the log is all that comes of it).
fn unshown(st: &crate::State) -> bool {
    let (Some(canvas), Some(gpu)) = (st.canvas.as_ref(), st.gpu.as_ref()) else { return false };
    canvas.display_blank() && crate::device::canvas_retried(gpu, &procraft_gpu::GpuError::Failed(UNSHOWN.to_owned()))
}

/// Draws frames into `screen` as they are asked for until the session says stop, or its device is
/// lost while the canvas shows; `presented` is called after each frame is shown.
pub(crate) fn draw_loop<S: Screen>(shared: &Shared, screen: &mut S, mut presented: impl FnMut()) -> Ended {
    // the format and colours the surface was last configured for, and whether it asked for wide
    // colour
    let mut configured: Option<(wgpu::TextureFormat, Profile)> = None;
    let mut wide = false;
    let mut last_present: Option<Instant> = None;
    // when the last frame was begun
    let mut last_frame: Option<Instant> = None;
    let started = Instant::now();
    // asks in a row that gave no image (or no configured surface)
    let mut failures = 0u32;
    // the size the surface was configured again at for an image that said it would do better: a
    // window whose images keep saying so (one turned from its natural way on some systems) isn't
    // configured again every frame
    let mut suboptimal_at: Option<(u32, u32)> = None;
    // frames timed to the screen's refreshes where they are told
    let mut pacer = Pacer::default();
    // since when the frame to draw has waited for the GPU to get through the one before
    let mut coalescing: Option<Instant> = None;
    loop {
        // whether this frame waited for the GPU to get through the one before
        let waited_for_gpu: bool;
        // the frame planned to the refreshes, if they are told
        let mut planned: Option<(Timeline, Plan)> = None;
        let (size, reconfigure, wants_wide) = {
            let mut st = shared.lock();
            loop {
                // nothing is drawn while the app is away, and a device lost draws nothing again:
                // shown, it is handed back to be made anew; away, there is only the app's return or
                // the window's stop to wait for
                // (pen input waiting for the canvas asks for one, as do frosted panels told while
                // it was held; none while frames are held, the canvas being redrawn a stroke at a
                // time: its end asks for one)
                let wanted = |st: &crate::State| {
                    !st.holding_frames && (st.needs_frame || shared.input_waiting() || shared.glass_waiting())
                };
                let lost = |st: &crate::State| st.gpu.as_ref().is_some_and(Gpu::is_lost);
                while !st.stop && (st.hidden || !wanted(&st) || lost(&st)) {
                    if !st.hidden && lost(&st) {
                        return Ended::Lost;
                    }
                    // the GPU's end of the last frame looked for first, a little while at most
                    if let Some(again) = look_at_gpu(screen, &mut pacer, Instant::now(), None) {
                        _ = shared.wake.wait_until(&mut st, again);
                        continue;
                    }
                    // a frame due later (the selection's bands drifting) comes then, unless asked
                    // sooner; and the history being packed off the GPU by a thread of its own is
                    // looked at now and then, each lot taken in without a frame (away too: it gives
                    // the GPU's memory back)
                    let due = st.frame_due.filter(|_| !st.hidden && !lost(&st));
                    let pack = st.pack_look.filter(|_| !lost(&st));
                    match due.into_iter().chain(pack).min() {
                        Some(at) => {
                            if shared.wake.wait_until(&mut st, at).timed_out() {
                                let now = Instant::now();
                                if pack.is_some_and(|p| p <= now) {
                                    st.look_at_packing();
                                }
                                if due.is_some_and(|d| d <= now) {
                                    st.frame_due = None;
                                    st.needs_frame = true;
                                }
                            }
                        }
                        // (an open stroke's input waiting for the frames is looked for now and then
                        // too: an event's wake, told without the canvas, can come just as this
                        // looks)
                        None if shared.pen_waits_for_frames() => _ = shared.wake.wait_for(&mut st, PEN_LOOK_EVERY),
                        None => shared.wake.wait(&mut st),
                    }
                    Counts::add(&shared.counts.wakeups);
                }
                // where the screen's refreshes are told, one frame for each time the compositor
                // takes one, begun just in time for it (see `pacing`): drawn sooner, frames queued
                // for it and showed refreshes late. The last frame's GPU work is looked at first:
                // drawn in a refresh, the next is planned once it is known whether it was in time
                // (planned once: woken a little after it was to begin, the frame goes, rather than be
                // planned again for the latch after)
                let now = Instant::now();
                if last_frame.is_some_and(|at| now.saturating_duration_since(at) >= REST) {
                    pacer.rested();
                }
                // (frames missing too many latches go untimed, queued for the compositor)
                let told = screen.refreshes(true).filter(|t| t.fresh(now) && !pacer.strained());
                let mut look = look_at_gpu(screen, &mut pacer, now, planned.map(|(_, p)| p.begin));
                if planned.is_none() && (look.is_none() || told.is_some_and(|t| !pacer.fits(&t))) {
                    planned = told.map(|t| (t, pacer.plan(&t, now)));
                    look = look_at_gpu(screen, &mut pacer, now, planned.map(|(_, p)| p.begin));
                }
                // else no sooner after the last than the screen shows a new one: a frame drawn
                // sooner would never be seen (while input comes faster than the screen refreshes),
                // and on a slow GPU it would hold up the one that is. What comes meanwhile goes in
                // it. (Work done a part a render, remaking the caches, goes on as fast as it can
                // then; timed to the refreshes, a part each. Not the history's packing, which its
                // own thread does: frames drawn back to back while it worked showed nothing new.)
                let working = st.canvas.as_deref().is_some_and(procraft_gpu::Canvas::wants_frame);
                let spacing = st.frame_spacing.filter(|_| !working);
                let next = match planned {
                    Some((_, plan)) => Some(plan.begin),
                    // waiting to know whether the last frame was drawn in time
                    None if look.is_some() && told.is_some() => look,
                    // (told before but not lately, the frame after one drawn untimed waits a little
                    // for them to be told again; not while they go untimed for missing latches)
                    None => screen
                        .refreshes(true)
                        .filter(|_| !pacer.strained())
                        .and_then(|_| pacer.awaiting(now))
                        .or_else(|| last_frame.zip(spacing).map(|(at, spacing)| at + spacing)),
                };
                // (looked at again meanwhile)
                let next = match (next, look) {
                    (Some(next), Some(look)) => Some(next.min(look)),
                    (next, _) => next,
                };
                match next {
                    Some(at) if !st.stop && Instant::now() < at => _ = shared.wake.wait_until(&mut st, at),
                    // the GPU still at the frame before: this one waits, the canvas let go, and
                    // takes all that came meanwhile (see `COALESCE_MOST`)
                    _ if !st.stop
                        && screen.behind()
                        && coalescing.get_or_insert_with(Instant::now).elapsed() < COALESCE_MOST =>
                    {
                        _ = shared.wake.wait_for(&mut st, BEHIND_LOOK_EVERY);
                    }
                    _ => {
                        let waited = coalescing.take().is_some();
                        if waited {
                            Counts::add(&shared.counts.coalesced);
                        }
                        waited_for_gpu = waited;
                        break;
                    }
                }
            }
            last_frame = Some(Instant::now());
            shared.took_back();
            if st.stop {
                return Ended::Stopped;
            }
            (st.window_size, std::mem::replace(&mut st.reconfigure, false), st.wide_colour())
        };
        // configured again too when the canvas comes to want wide colour or stops (its profile
        // changed, or the app's setting)
        if reconfigure || configured.is_none() || wants_wide != wide {
            let st = shared.lock();
            let Some(gpu) = st.gpu.as_ref() else { return Ended::Stopped };
            configured = screen.configure(gpu, size, wants_wide);
            wide = wants_wide;
        }
        let Some((format, profile)) = configured else {
            retry(shared, &mut failures);
            continue;
        };
        // wait for the next image before looking at the input, so the frame shows the latest
        // (the wait timed: no frame's own time counts it, and a window short of images gives one
        // only as the screen lets go of another, see `frame::frame_latency`)
        let asked = Instant::now();
        let image = match screen.acquire() {
            Acquired::Ready(image) => image,
            Acquired::Suboptimal(image) => {
                if suboptimal_at != Some(size) {
                    suboptimal_at = Some(size);
                    shared.lock().reconfigure = true;
                }
                image
            }
            Acquired::Outdated => {
                shared.lock().reconfigure = true;
                retry(shared, &mut failures);
                continue;
            }
            Acquired::Unavailable => {
                retry(shared, &mut failures);
                continue;
            }
        };
        failures = 0;
        let image_waited = asked.elapsed();
        // (a frame timed to its latch that then waited for an image didn't make it: see
        // `Pacer::held_up`)
        if planned.is_some() && image_waited >= IMAGE_WAIT_MISSES && screen.image_waits_miss() {
            pacer.held_up();
        }
        let view = screen.view(&image);
        // when the input the frame being drawn shows came (see `log_notes::ink_taken`)
        let inked;
        // how long the frame waited for the GPU, for the stroke's lag (see `stroke_lag.rs`)
        let gpu_waited;
        // whether the canvas was found to draw nothing here (see `unshown`)
        let left;
        // what the frame gave the GPU to do (see `Load`)
        let load;
        // how long the frame held the canvas
        let took;
        // the GPU it was sent to
        let sent_to;
        shared.others_first();
        {
            let mut guard = shared.lock();
            // frames held since the image was asked for (the brush studio's pad being drawn again
            // as its brush changes): the image is kept until they are let go, then drawn and shown,
            // so the canvas never shows half redrawn. (It went unshown: a Vulkan swapchain never
            // gets such an image back, wgpu's discard doing nothing, and a pad out of images showed
            // nothing more, its strokes nor its clearing, until it was opened again: #404.)
            if guard.holding_frames {
                guard.frame_held = true;
                while guard.holding_frames && !guard.stop {
                    // (looked at again now and then, should its end come unannounced)
                    _ = shared.wake.wait_for(&mut guard, HOLD_LOOK_EVERY);
                }
                if guard.stop {
                    return Ended::Stopped;
                }
                // drawn when the hold ends, not to the plan made before it
                planned = None;
            }
            let st = &mut *guard;
            let held = Instant::now();
            // the window changed size while the image was awaited (the device turned): the view is
            // already for the new size, so this image is let go and the surface configured again
            // (which alone gives a Vulkan swapchain the image back)
            if st.window_size != size {
                st.reconfigure = true;
                continue;
            }
            // the pen input that came while the canvas was held goes in this frame, as do the
            // frosted panels told meanwhile, and the memory asked to be let go
            if shared.trim_wanted.swap(false, std::sync::atomic::Ordering::AcqRel) {
                st.trim_memory_now();
            }
            #[cfg(test)]
            let (input_began, work_before) = (Instant::now(), procraft_gpu::work_here());
            shared.take_queued_input(st);
            #[cfg(test)]
            let input_took = input_began.elapsed();
            shared.take_glass(st);
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.frame_waited_for_gpu(waited_for_gpu);
            }
            // the input this frame shows, timed to its being shown (see `log_notes::Pace`)
            inked = crate::log_notes::ink_taken();
            {
                let mut lag = shared.stroke_lag.lock();
                lag.image_waited(image_waited);
                lag.gathered(Instant::now());
            }
            let waited = procraft_gpu::gpu_waited_here();
            #[cfg(test)]
            let draw_began = Instant::now();
            // (what it sends waits for none of the GPU's work before it, the touches waiting on the
            // canvas: that is waited for below, once it is let go)
            let waits_for_none = procraft_gpu::waits_for_none();
            sent_to = st.gpu.clone();
            let composites = st.canvas.as_deref().map(procraft_gpu::Canvas::composites);
            st.draw_frame(&view, format, size, profile, started);
            drop(waits_for_none);
            #[cfg(test)]
            if let ms @ 1.. = shared.frames_hold_ms.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(ms));
                st.needs_frame = true;
            }
            left = unshown(st);
            // (a layer laid whole again is something to save, though nothing else changed)
            if std::mem::take(&mut st.laid_beside.to_save) {
                shared.nudge.nudge();
            }
            // (what it laid beside the canvas, on another, is never light)
            load = if std::mem::take(&mut st.laid_beside.sent) {
                Load::Heavy
            } else {
                let canvas = st.canvas.as_deref();
                let flat = !st.scene_shown() && st.sphere.is_none();
                let again = !flat || canvas.map(procraft_gpu::Canvas::composites) != composites;
                Load::of(canvas.map(procraft_gpu::Canvas::last_render), again)
            };
            #[cfg(test)]
            let draw_took = draw_began.elapsed();
            #[cfg(test)]
            holds::shown(st.stroke.is_some().then_some(st.drawn_at));
            let waited = procraft_gpu::gpu_waited_here().saturating_sub(waited);
            gpu_waited = waited;
            shared.stroke_lag.lock().drawn(st.canvas.as_deref());
            shared.lands_on.note(st);
            shared.frame_notes.note(st);
            let now = Instant::now();
            if let Some(prev) = last_present {
                st.frame_interval_ms = now.duration_since(prev).as_secs_f32() * 1000.0;
            }
            last_present = Some(now);
            // everything else waits on the lock meanwhile
            took = held.elapsed();
            #[cfg(test)]
            if let Some(frames) = st.laid_beside.frames.as_mut() {
                frames.push((procraft_gpu::work_here().since(work_before), took));
            }
            #[cfg(test)]
            holds::note(
                took,
                waited,
                (input_took, draw_took),
                st.canvas.as_deref().map(procraft_gpu::Canvas::last_render),
            );
            // a second display showing the canvas draws it again now
            shared.wake.notify_all();
            // whoever waited on the lock meanwhile (a touch) has it next, before this thread's
            // next frame
            parking_lot::MutexGuard::unlock_fair(guard);
        }
        let drawn = Instant::now();
        screen.laid(load);
        screen.present(image);
        crate::log_notes::frame_shown(inked);
        // (and when it shows on the screen, as the refreshes tell it: see `stroke_lag.rs`)
        let handed = Instant::now();
        let shows_after = screen.shows_after();
        let told = planned.map(|(t, _)| t).or_else(|| screen.refreshes(false).filter(|t| t.fresh(handed)));
        let shows = on_screen(told, planned.map(|(_, p)| p.taken), handed, shows_after);
        let ended = {
            let mut lag = shared.stroke_lag.lock();
            // (where its time went: a driver behind keeps the call handing it over)
            lag.frame_took(took, Some(handed.saturating_duration_since(drawn)));
            lag.shown(handed, gpu_waited, shows)
        };
        if !ended.is_empty() {
            shared.tell_strokes(ended, &mut shared.lock());
        }
        // timed from when it was to begin (a wait for the canvas or a late wake counts in it); its
        // GPU work, which the compositor waits for before it takes the frame, is looked at while
        // the next frame is waited for
        match planned {
            Some((timeline, plan)) => pacer.handed_over(&timeline, plan, plan.begin, Instant::now()),
            None => pacer.sent_untimed(Instant::now()),
        }
        Counts::add(&shared.counts.frames);
        // (a GPU far behind what frames send it is let catch up here, nothing held)
        if let Some(gpu) = sent_to {
            gpu.queue.within_most();
        }
        // what the frame laid (a stroke committed) may be new to save
        shared.nudge.nudge();
        presented();
        // what the system is asked and the log told of the frame, the canvas let go and the frame
        // shown (the system may take its time over either: see `FrameNotes::look`): the app's
        // memory looked at where that is due, then a slow frame's line (said with what the frame
        // drew with), and the run's worst moments, if it is one (see `worst.rs`)
        shared.frame_notes.look();
        if took > SLOW_FRAME {
            let note = shared.frame_notes.said(Instant::now());
            log::warn!("{}{note}", slow_frame_line(took, gpu_waited));
            // with the touches' last presses and lifts (see `touch_ring.rs`)
            crate::touch_ring::write("with a slow frame");
        }
        // (and those a stroke that lagged asked for, the canvas let go)
        crate::touch_ring::write_wanted();
        crate::worst::offer(took, "a canvas frame", || {
            format!("; {}{}", slow_frame_line(took, gpu_waited), shared.frame_notes.about())
        });
        // what a heavy shape's drag will be shown by, made ahead with the canvas let go, before the
        // finger that drew it sets off (see `quickshape/provisional.rs`)
        shared.ready_aside();
        if left {
            return Ended::Unshown;
        }
    }
}

/// The start of a slow frame's line in the log: how long it held the canvas, `took`, and how much
/// of that went on waiting for the GPU to get through work sent before (`waited`, where any did: a
/// GPU fallen behind, rather than work the frame itself recorded).
pub(crate) fn slow_frame_line(took: Duration, waited: Duration) -> String {
    let waited = waited.min(took).as_millis();
    if waited > 0 {
        format!("a frame held the canvas {} ms ({waited} ms of it waiting for the GPU)", took.as_millis())
    } else {
        format!("a frame held the canvas {} ms", took.as_millis())
    }
}

/// Waits before the next ask after one that gave nothing (see [`retry_wait`]); a frame asked for
/// or the loop's stop ends the wait sooner.
fn retry(shared: &Shared, failures: &mut u32) {
    Counts::add(&shared.counts.retries);
    let wait = retry_wait(*failures);
    *failures = failures.saturating_add(1);
    if *failures == RETRIES_LOGGED {
        log::warn!(
            "the window has given no image {RETRIES_LOGGED} times in a row: asking every {} ms",
            RETRY_MOST.as_millis()
        );
    }
    let mut st = shared.lock();
    if !st.stop {
        let _ = shared.wake.wait_for(&mut st, wait);
    }
}

/// Asks in a row that gave nothing after which the log says so (once each run of them).
const RETRIES_LOGGED: u32 = 50;

/// The frames' holds of the canvas, for the tests: the longest, how much of it went on waiting for
/// the GPU, and all of them together.
#[cfg(test)]
pub(crate) mod holds {
    use std::sync::Mutex;
    use std::time::Duration;

    /// The longest hold, its wait for the GPU, all the holds together, how many, and the strokes'
    /// work their renders laid (see `procraft_gpu::RenderNote`).
    pub(crate) type Holds = (Duration, Duration, Duration, u64, (u64, u64));

    static HOLDS: Mutex<Holds> = Mutex::new((Duration::ZERO, Duration::ZERO, Duration::ZERO, 0, (0, 0)));

    /// What the longest hold spent its while on and laid (see [`note`]).
    static LONGEST: Mutex<String> = Mutex::new(String::new());

    /// A frame's hold: how long it `took`, of which it `waited` for the GPU, and (`parts`) took the
    /// input that came and drew; what its render laid.
    pub(crate) fn note(
        took: Duration,
        waited: Duration,
        parts: (Duration, Duration),
        laid: Option<procraft_gpu::RenderNote>,
    ) {
        let mut h = HOLDS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if took > h.0 {
            (h.0, h.1) = (took, waited);
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            let laid = laid.as_ref().map_or_else(String::new, |n| format!("; {n}"));
            *LONGEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                format!("{:.0} ms taking the input, {:.0} ms drawing{laid}", ms(parts.0), ms(parts.1));
        }
        h.2 += took;
        h.3 += 1;
        let (in_place, dry) = laid.map_or((0, 0), |n| (n.in_place, n.dry));
        h.4 = (h.4.0.saturating_add(in_place), h.4.1.saturating_add(dry));
    }

    /// When each frame drawn with a stroke open was drawn, and the time of the newest sample of the
    /// stroke it drew (see [`take_shown`]).
    static SHOWN: Mutex<Vec<(std::time::Instant, f64)>> = Mutex::new(Vec::new());

    /// A frame was drawn now, with the open stroke's newest sample at `newest` (its time, ms), if a
    /// stroke is open.
    pub(crate) fn shown(newest: Option<f64>) {
        if let Some(newest) = newest {
            SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((std::time::Instant::now(), newest));
        }
    }

    /// The frames drawn with a stroke open since last asked (see [`shown`]).
    pub(crate) fn take_shown() -> Vec<(std::time::Instant, f64)> {
        std::mem::take(&mut *SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// What the frames held and laid since last asked (see [`Holds`]), and what the longest spent
    /// its hold on.
    pub(crate) fn take() -> (Holds, String) {
        let longest = std::mem::take(&mut *LONGEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        (std::mem::take(&mut *HOLDS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)), longest)
    }
}

#[cfg(test)]
mod tests {
    use super::{Load, slow_frame_line};
    use std::time::Duration;

    /// Frames as the GPU gets through them, frame k `cpu` ms of the processor's and `gpu(k)` ms of
    /// the GPU's (begun once it is shown and the GPU is through the one before), light where its
    /// GPU's while is 20 ms or less (as its work counts it: see `light`), for `frames` frames,
    /// waiting as [`super::InFlight`] says (`overlap` or not), looked at each millisecond: the
    /// frames' spacing at last (ms); the most frames' work the GPU had ahead of it at once; and the
    /// most a frame drawn while the GPU was still at a heavy frame had of it ahead (0: none was).
    fn frames_in_flight(cpu: u64, gpu: impl Fn(usize) -> u64, overlap: bool, frames: usize) -> (u64, usize, u64) {
        let load = |k| if gpu(k) <= 20 { Load::Light } else { Load::Heavy };
        frames_of(cpu, &gpu, load, overlap, frames)
    }

    /// [`frames_in_flight`], each frame giving the GPU what `load` says.
    fn frames_of(
        cpu: u64,
        gpu: impl Fn(usize) -> u64,
        load: impl Fn(usize) -> Load,
        overlap: bool,
        frames: usize,
    ) -> (u64, usize, u64) {
        let mut in_flight = super::InFlight::new(overlap);
        // when each frame's GPU work is done, ms (by its index), and whether it was heavy
        let mut done: Vec<(u64, bool)> = Vec::new();
        let (mut now, mut shown_at) = (0u64, Vec::new());
        let (mut ahead, mut behind_heavy) = (0usize, 0u64);
        for k in 0..frames {
            while in_flight.behind(|&i: &usize| done[i].0 <= now) {
                now += 1;
            }
            // drawn while the GPU is still at a heavy frame: by how much
            for &(end, heavy) in &done {
                if heavy && end > now {
                    behind_heavy = behind_heavy.max(end - now);
                }
            }
            now += cpu;
            let begins = done.last().map_or(0, |d| d.0).max(now);
            done.push((begins + gpu(k), gpu(k) > 20));
            ahead = ahead.max(done.iter().filter(|d| d.0 > now).count());
            in_flight.laid(load(k));
            in_flight.shown(k);
            shown_at.push(now);
        }
        let n = shown_at.len();
        ((shown_at[n - 1] - shown_at[n / 2]) / (n - 1 - n / 2) as u64, ahead, behind_heavy)
    }

    /// Frames overlap on OpenGL ES (#592) and on weak GPUs on any backend (#595).
    #[test]
    fn opengl_and_weak_gpus_overlap_light_frames() {
        assert!(super::overlaps(true, false) && super::overlaps(false, true) && super::overlaps(true, true));
        assert!(!super::overlaps(false, false), "a fast GPU on Vulkan waits for each frame");
    }

    /// Frames of light work (6 ms of the processor's, 10 of the GPU's) come as often as the busier
    /// of the two allows where the GPU keeps up: 10 ms apart, not 16 one after the other (a
    /// tablet's OpenGL ES, #592), and never more than two frames ahead. Frames of heavy work (200
    /// ms of the GPU's) wait one at a time, as without overlap: never two frames ahead (a call
    /// sending a frame's work held while the GPU was a heavy frame behind would hold the canvas).
    /// Light and heavy frames mixed, none is drawn while the GPU is still at a heavy one.
    #[test]
    fn light_frames_overlap_the_gpu_and_heavy_ones_wait_one_at_a_time() {
        let (one_at_a_time, ahead_one, _) = frames_in_flight(6, |_| 10, false, 60);
        let (overlapped, ahead_two, _) = frames_in_flight(6, |_| 10, true, 60);
        println!("light frames: {one_at_a_time} ms apart one at a time, {overlapped} ms overlapped");
        assert!(one_at_a_time >= 16, "{one_at_a_time}");
        assert!(overlapped <= 11, "{overlapped} ms apart overlapped, against {one_at_a_time}");
        assert!(ahead_one <= 1 && ahead_two <= 2, "{ahead_one} {ahead_two}");
        let (heavy, ahead_heavy, _) = frames_in_flight(6, |_| 200, true, 20);
        let (heavy_alone, _, _) = frames_in_flight(6, |_| 200, false, 20);
        println!("heavy frames: {heavy} ms apart overlapped, {heavy_alone} one at a time, {ahead_heavy} ahead at most");
        assert_eq!(ahead_heavy, 1, "a heavy frame drawn while the GPU was at another");
        assert!(heavy >= heavy_alone, "{heavy} {heavy_alone}");
        // every third frame heavy (60 ms of the GPU's)
        let (mixed, ahead_mixed, behind_heavy) = frames_in_flight(6, |k| if k % 3 == 2 { 60 } else { 10 }, true, 60);
        let (mixed_alone, _, _) = frames_in_flight(6, |k| if k % 3 == 2 { 60 } else { 10 }, false, 60);
        println!(
            "light and heavy frames: {mixed} ms apart overlapped, {mixed_alone} one at a time; {ahead_mixed} ahead at \
             most, a frame drawn {behind_heavy} ms before the GPU was through a heavy one"
        );
        assert_eq!(behind_heavy, 0, "a frame drawn while the GPU was at a heavy one");
        assert!(ahead_mixed <= 2 && mixed <= mixed_alone, "{ahead_mixed} {mixed} {mixed_alone}");
    }

    /// A pinch's frames (3 ms of the processor's, 6 of the GPU's) come as often as the busier of the
    /// two allows on a strong Vulkan GPU too, where a stroke's light frames wait one at a time: 6 ms
    /// apart, in time for each refresh at 144 Hz, not 9 (every other missed); never more than two
    /// frames ahead, and none drawn while the GPU is at a heavy one.
    #[test]
    fn a_pinch_s_frames_overlap_the_gpu_on_every_gpu() {
        let (strokes, ..) = frames_of(3, |_| 6, |_| Load::Light, false, 60);
        let (pinch, ahead, _) = frames_of(3, |_| 6, |_| Load::View, false, 60);
        println!("a stroke's light frames {strokes} ms apart, a pinch's {pinch}, {ahead} ahead at most");
        assert!(strokes >= 9 && pinch <= 6 && ahead <= 2, "{strokes} {pinch} {ahead}");
        // a layer laid whole again now and then on the way
        let heavy = |k: usize| k % 7 == 6;
        let gpu = |k| if heavy(k) { 60 } else { 6 };
        let load = |k| if heavy(k) { Load::Heavy } else { Load::View };
        let (_, ahead, behind_heavy) = frames_of(3, gpu, load, false, 60);
        assert!(ahead <= 2 && behind_heavy == 0, "{ahead} ahead, {behind_heavy} ms of a heavy one");
    }

    /// A frame that laid no stroke's work, left none and composited nothing showed the view alone.
    #[test]
    fn a_frame_shows_the_view_alone_where_nothing_was_laid_or_composited() {
        let note = |in_place: u64, dry: u64, left: bool| {
            Some(procraft_gpu::RenderNote { in_place, dry, left, ..Default::default() })
        };
        assert_eq!(Load::of(note(0, 0, false), false), Load::View);
        assert_eq!(Load::of(note(0, 0, false), true), Load::Light, "composited");
        assert_eq!(Load::of(note(0, 300, false), false), Load::Light);
        assert_eq!(Load::of(note(0, 0, true), false), Load::Heavy, "work left");
        assert_eq!(Load::of(note(0, super::LIGHT_WORK + 1, false), true), Load::Heavy);
        assert_eq!(Load::of(None, false), Load::Light, "no canvas shown");
    }

    /// A frame is light where it laid a quarter of a mega of strokes' work or less and left none:
    /// a 12 px pen's dots are, any stamp of paint laid in place (its own 256k besides its pixels)
    /// isn't, nor a frame leaving work for the next; one that showed no canvas laid nothing.
    #[test]
    fn a_frame_is_light_by_the_work_it_laid() {
        let note = |in_place: u64, dry: u64, left: bool| {
            Some(procraft_gpu::RenderNote { in_place, dry, left, ..Default::default() })
        };
        assert!(super::light(None));
        assert!(super::light(note(0, 0, false)));
        // a 12 px pen's frame: some 15 dots of 17 by 17 pixels and a stamp's own 1024 each
        assert!(super::light(note(0, 15 * (17 * 17 + 1024), false)));
        assert!(super::light(note(0, super::LIGHT_WORK, false)));
        assert!(!super::light(note(0, super::LIGHT_WORK + 1, false)));
        // one stamp of wet paint 20 px across
        assert!(!super::light(note(28 * 28 * 16 + (256 << 10), 0, false)));
        assert!(!super::light(note(0, 1000, true)));
    }

    /// A slow frame's line says how much of its hold went on waiting for the GPU (a tablet's GPU
    /// fallen seconds behind held frames 2 to 5 s while their own work was small), and nothing of
    /// it where it waited for none.
    #[test]
    fn a_slow_frame_says_how_long_it_waited_for_the_gpu() {
        let ms = Duration::from_millis;
        assert_eq!(
            slow_frame_line(ms(5240), ms(4980)),
            "a frame held the canvas 5240 ms (4980 ms of it waiting for the GPU)"
        );
        assert_eq!(slow_frame_line(ms(249), Duration::ZERO), "a frame held the canvas 249 ms");
        assert_eq!(slow_frame_line(ms(249), Duration::from_micros(300)), "a frame held the canvas 249 ms");
        // (never more than the hold)
        assert_eq!(
            slow_frame_line(ms(300), ms(900)),
            "a frame held the canvas 300 ms (300 ms of it waiting for the GPU)"
        );
    }

    /// A frame shows on the screen at the refresh after the compositor's first latch at or after
    /// its handing over (or the latch it was planned to be taken at, if later: its GPU's part not
    /// done by the one before), as estimated; not known without the refreshes told, or without how
    /// long after a latch its refresh comes.
    #[test]
    fn a_frame_shows_on_the_screen_a_refresh_after_its_latch() {
        use super::on_screen;
        use std::time::Instant;
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let timeline = crate::pacing::Timeline { latch: t0 + ms(5), period: ms(10), told: t0 };
        let tl = Some(timeline);
        let after = Some(ms(12));
        let shows = |taken: Option<Instant>, handed: u64| on_screen(tl, taken, t0 + ms(handed), after).map(|o| o.at);
        // handed over at 7 ms: the latch at 15, shown at 27
        assert_eq!(shows(None, 7), Some(t0 + ms(27)));
        // exactly at a latch: that one
        assert_eq!(shows(None, 15), Some(t0 + ms(27)));
        // planned for the latch at 25 (its GPU's part late for 15's): shown at 37
        assert_eq!(shows(Some(t0 + ms(25)), 7), Some(t0 + ms(37)));
        // handed over after the latch it was planned for (5): the next one's
        assert_eq!(shows(Some(t0 + ms(5)), 7), Some(t0 + ms(27)));
        assert!(on_screen(tl, None, t0, after).is_some_and(|o| !o.told), "estimated");
        assert_eq!(on_screen(None, None, t0, after), None);
        assert_eq!(on_screen(tl, None, t0, None), None);
    }

    /// Each wait on the GPU counts for the thread that waits: two looks around a frame tell how
    /// long it waited.
    #[test]
    fn a_wait_on_the_gpu_counts_for_the_thread_that_waits() {
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return };
        let before = procraft_gpu::gpu_waited_here();
        let other = std::thread::spawn(procraft_gpu::gpu_waited_here).join().expect("a thread");
        let _ = gpu.wait();
        let after = procraft_gpu::gpu_waited_here();
        assert!(after >= before, "{after:?} {before:?}");
        assert_eq!(other, Duration::ZERO, "another thread's count is its own");
    }
}
