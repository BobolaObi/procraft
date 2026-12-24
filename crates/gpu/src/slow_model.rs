//! A model of a slow GPU, for tests and benches on a fast one: each render's work is given the time
//! a slow GPU takes over it (a while for the render itself, and its strokes' stamps at that GPU's
//! rates), one after another as they are sent, and the device is taken to be at that work until its
//! time is up: work looked at isn't done before then ([`crate::Gpu::finished`], [`crate::Gpu::idle`]),
//! and a wait on it ([`crate::poll`]) lasts until then, for the submission waited for (or all that
//! was sent). What the GPU really draws is drawn as ever, at its own speed. Optionally a submission
//! blocks while the work sent before it reaches more than so far ahead, as an OpenGL ES driver's
//! queue fills.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How slow the modelled GPU is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlowModel {
    /// Paint laid in place, work a millisecond (as the canvas counts work).
    pub in_place_rate: f64,
    /// Stamps laid in a stroke's textures (and the rest), work a millisecond.
    pub dry_rate: f64,
    /// A render that shows the canvas (compositing, the screen), ms, beside its stamps.
    pub render_ms: f64,
    /// The pixels a millisecond the passes of a dual brush's parts laid by their rule go through,
    /// each pixel of the part a pass is given read, written out and copied into the stroke,
    /// whatever its stamps (see the canvas's `rule_passed`); infinite: they cost nothing beside
    /// their stamps' work.
    pub pass_rate: f64,
    /// A submission blocks while what was sent before it would keep the GPU busy for more than
    /// this (ms), as an OpenGL ES driver's queue fills (its own work doesn't hold it); none: it
    /// never blocks.
    pub queue_ms: Option<f64>,
}

/// The submissions whose ends are kept, at most (older ones are long done).
const KEPT: usize = 4096;

/// A device's model: how slow, the time its work not yet sent comes to, until when it is busy, and
/// when each submission sent lately is done (by wgpu's number for it).
struct Modelled {
    model: SlowModel,
    /// Each piece of a render sent on its own is given its own time (see [`model_slow_by_piece`]),
    /// and the work the render's pieces so far were given theirs for.
    by_piece: bool,
    pieces: (u64, u64),
    pending_ms: f64,
    busy_until: Instant,
    /// The furthest behind it was as work was sent, ms (see [`take_most_behind`]).
    most_behind: f64,
    ends: VecDeque<(u64, Instant)>,
    /// The whiles renders that show the canvas take beside their stamps, one after another and
    /// round again, in place of the model's one (see [`model_own_whiles`]); and the next's place.
    own: Vec<f64>,
    own_next: usize,
}

/// The devices modelled, and whether any is (looked at first, so the rest cost nothing).
static MODELLED: Mutex<Vec<(wgpu::Device, Arc<Mutex<Modelled>>)>> = Mutex::new(Vec::new());
static ANY: AtomicBool = AtomicBool::new(false);

fn of(device: &wgpu::Device) -> Option<Arc<Mutex<Modelled>>> {
    if !ANY.load(Ordering::Relaxed) {
        return None;
    }
    let all = MODELLED.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|(d, _)| d == device).map(|(_, m)| Arc::clone(m))
}

fn lock(m: &Mutex<Modelled>) -> std::sync::MutexGuard<'_, Modelled> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// wgpu's number for a submission, as its debug form says it (it has no other).
fn number(index: &wgpu::SubmissionIndex) -> Option<u64> {
    let said = format!("{index:?}");
    said.rsplit(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty())?.parse().ok()
}

/// Models `device` as a GPU as slow as `model` says from now on (none: as it is).
pub fn model_slow(device: &wgpu::Device, model: Option<SlowModel>) {
    set(device, model, false);
}

/// [`model_slow`], each piece a render sends on its own (see the canvas's `send_piece`) given its
/// own work's time as it is sent, as a GPU takes it, rather than the whole render's with its last:
/// a render of many pieces then waits for its own earlier ones where the app's queue makes it (see
/// `sent::MOST_IN_FLIGHT`), as on a device.
pub fn model_slow_by_piece(device: &wgpu::Device, model: SlowModel) {
    set(device, Some(model), true);
}

fn set(device: &wgpu::Device, model: Option<SlowModel>, by_piece: bool) {
    let mut all = MODELLED.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|(d, _)| d != device);
    if let Some(model) = model {
        let (pending_ms, busy_until, ends) = (0.0, Instant::now(), VecDeque::new());
        let m = Modelled {
            model,
            by_piece,
            pieces: (0, 0),
            pending_ms,
            busy_until,
            most_behind: 0.0,
            ends,
            own: Vec::new(),
            own_next: 0,
        };
        all.push((device.clone(), Arc::new(Mutex::new(m))));
    }
    ANY.store(!all.is_empty(), Ordering::Relaxed);
}

/// A render about to be sent laid `in_place` and `dry` work of strokes' stamps, its rule's passes
/// going through `passed` pixels (`shown`: it showed the canvas): its time, given to the next
/// submission.
pub(crate) fn laid(device: &wgpu::Device, (in_place, dry, passed): (u64, u64, u64), shown: bool) {
    let Some(m) = of(device) else { return };
    let mut m = lock(&m);
    let fixed = if !shown {
        0.0
    } else if m.own.is_empty() {
        m.model.render_ms
    } else {
        m.own_next = (m.own_next + 1) % m.own.len();
        m.own.get(m.own_next).copied().unwrap_or(m.model.render_ms)
    };
    let (pieces_in_place, pieces_dry) = std::mem::take(&mut m.pieces);
    let (in_place, dry) = (in_place.saturating_sub(pieces_in_place), dry.saturating_sub(pieces_dry));
    let ms = fixed
        + in_place as f64 / m.model.in_place_rate.max(1e-9)
        + dry as f64 / m.model.dry_rate.max(1e-9)
        + passed as f64 / m.model.pass_rate.max(1e-9);
    m.pending_ms += ms.max(0.0);
}

/// How many pixels a millisecond a modelled GPU goes through (see [`model_pixels`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRates {
    /// Of the composite made again, all its layers.
    pub composited: f64,
    /// Of a fill's region, copied into its stroke's texture.
    pub uploaded: f64,
    /// Of the composite's smaller copies, each the average of those under it.
    pub copied: f64,
}

/// The rates given (see [`model_pixels`]).
static PIXELS: Mutex<Vec<(wgpu::Device, PixelRates)>> = Mutex::new(Vec::new());

/// Models `device`, slow already (see [`model_slow`]), as going through pixels as fast as `rates`
/// say too (none: they cost nothing beside a render's while).
pub fn model_pixels(device: &wgpu::Device, rates: Option<PixelRates>) {
    let mut all = PIXELS.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|(d, _)| d != device);
    all.extend(rates.map(|r| (device.clone(), r)));
}

/// A render about to be sent went from `before` to `after` pixels composited, uploaded and copied:
/// their time, given to the next submission.
pub(crate) fn went_over(device: &wgpu::Device, before: [u64; 3], after: [u64; 3]) {
    let Some(m) = of(device) else { return };
    let rates =
        PIXELS.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(d, _)| d == device).map(|(_, r)| *r);
    let Some(rates) = rates else { return };
    let each = before.iter().zip(after).zip([rates.composited, rates.uploaded, rates.copied]);
    let ms: f64 = each.map(|((was, now), rate)| now.saturating_sub(*was) as f64 / rate.max(1e-9)).sum();
    lock(&m).pending_ms += ms.max(0.0);
}

/// A piece of a render about to be sent on its own laid `in_place` and `dry` work: its time, given to
/// the next submission, where the device is modelled so (see [`model_slow_by_piece`]).
pub(crate) fn piece(device: &wgpu::Device, (in_place, dry): (u64, u64)) {
    let Some(m) = of(device) else { return };
    let mut m = lock(&m);
    if m.by_piece {
        let ms = in_place as f64 / m.model.in_place_rate.max(1e-9) + dry as f64 / m.model.dry_rate.max(1e-9);
        m.pending_ms += ms.max(0.0);
        m.pieces = (m.pieces.0.saturating_add(in_place), m.pieces.1.saturating_add(dry));
    }
}

/// Work was just sent (as `index`): the device is at it once what was sent before is done; and (an
/// OpenGL ES driver's queue full) the sender waits while it would be more than so far behind.
pub(crate) fn submitted(device: &wgpu::Device, index: &wgpu::SubmissionIndex) {
    let Some(m) = of(device) else { return };
    let block = {
        let mut m = lock(&m);
        let now = Instant::now();
        let ms = std::mem::take(&mut m.pending_ms);
        // (held while the work sent before this is more than so far ahead: its own isn't begun)
        let before = m.busy_until;
        m.busy_until = m.busy_until.max(now) + Duration::from_secs_f64(ms / 1000.0);
        m.most_behind = m.most_behind.max(m.busy_until.saturating_duration_since(now).as_secs_f64() * 1000.0);
        crate::work_here::count(|w| w.gpu_ms += ms);
        if let Some(n) = number(index) {
            let end = m.busy_until;
            m.ends.push_back((n, end));
            if m.ends.len() > KEPT {
                m.ends.pop_front();
            }
        }
        m.model.queue_ms.and_then(|q| before.checked_sub(Duration::from_secs_f64(q.max(0.0) / 1000.0)))
    };
    if let Some(until) = block {
        sleep_until(until);
    }
}

/// The modelled device's renders that show the canvas take `whiles` (ms) beside their stamps, one
/// after another and round again, in place of its model's one while (none: that one again): a
/// tablet's frames of one brush took 100 to 340 ms whatever they laid. Set after the model.
pub fn model_own_whiles(device: &wgpu::Device, whiles: &[f64]) {
    if let Some(m) = of(device) {
        let mut m = lock(&m);
        (m.own, m.own_next) = (whiles.to_vec(), 0);
    }
}

/// The next submission to the modelled `device` takes it `ms` more: other work it is given, for tests.
pub fn model_work(device: &wgpu::Device, ms: f64) {
    if let Some(m) = of(device) {
        lock(&m).pending_ms += ms.max(0.0);
    }
}

/// The furthest behind the modelled device was as work was sent to it, ms, since last asked: how long
/// a frame sent right after would have waited for it. By the work sent and what of it was waited
/// for: a computer busy with other things only lets the GPU catch up meanwhile.
pub fn take_most_behind(device: &wgpu::Device) -> f64 {
    of(device).map_or(0.0, |m| std::mem::take(&mut lock(&m).most_behind))
}

/// When the device is done with all that has been sent to it, if it is modelled.
pub(crate) fn due(device: &wgpu::Device) -> Option<Instant> {
    of(device).map(|m| lock(&m).busy_until)
}

/// Whether the modelled device is still at work sent so far.
pub(crate) fn busy(device: &wgpu::Device) -> bool {
    due(device).is_some_and(|at| at > Instant::now())
}

/// A wait on the device (`how`) lasts until the submission it waits for is done, or (none named)
/// all sent so far.
#[track_caller]
pub(crate) fn wait(device: &wgpu::Device, how: &wgpu::PollType) {
    let Some(m) = of(device) else { return };
    let from = std::panic::Location::caller();
    let until = {
        let m = lock(&m);
        let end = match how {
            wgpu::PollType::Wait { submission_index: Some(index), .. } => match number(index) {
                Some(n) => m.ends.iter().find(|(k, _)| *k == n).map(|(_, end)| *end),
                None => Some(m.busy_until),
            },
            _ => Some(m.busy_until),
        };
        // (no longer than the wait may last)
        match how {
            wgpu::PollType::Wait { timeout: Some(most), .. } => end.map(|at| at.min(Instant::now() + *most)),
            _ => end,
        }
    };
    if let Some(at) = until {
        let left = at.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            crate::work_here::count(|w| {
                w.waits = w.waits.wrapping_add(1);
                w.waited_at = Some(from);
                w.waited_ms += left.as_secs_f64() * 1000.0;
            });
        }
        sleep_until(at);
    }
}

fn sleep_until(at: Instant) {
    let now = Instant::now();
    if at > now {
        std::thread::sleep(at - now);
    }
}
