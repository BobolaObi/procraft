//! The device's queue as wgpu's, with what each thread sends on it counted: a submission, a write to
//! a buffer or a texture (each records the GPU's commands, barriers among them, on the thread that
//! makes it), a frame shown. The app's own thread is to send nothing: its touches hand their work to
//! the frames, which the render thread draws (see `touch/mail.rs` in the core). A driver crashed in
//! a barrier recorded as a touch's call laid a heavy stroke whole on that thread.
//!
//! It also keeps the GPU from falling far behind what is sent to it (see [`MOST_IN_FLIGHT`]).

use std::cell::Cell;
use std::collections::VecDeque;
use std::panic::Location;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

thread_local! {
    /// What this thread has sent to any GPU so far (see [`work_sent_here`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static SENT_HERE: Cell<u64> = const { Cell::new(0) };
}

thread_local! {
    /// Whether this thread is kept from waiting for the GPU (see [`waits_for_none`]), and since how
    /// many submissions of its own.
    #[allow(clippy::missing_const_for_thread_local)]
    static WAITS_FOR_NONE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// This thread kept from waiting for the GPU (see [`waits_for_none`]).
#[must_use]
pub struct WaitsForNone(Option<u64>);

/// Keeps this thread from waiting for the GPU to get through work sent before, until what is returned
/// goes: for work sent with the canvas held, the touches waiting behind it (a frame's, a save's share).
/// A share begun with the GPU far behind waited for that up to two seconds, a piece of it sending more
/// than the queue had room for. Whoever took it waits once the canvas is let go
/// ([`Queue::within_most`]).
///
/// What it adds to what is on its way to a GPU however far behind: the submissions of one hold, whose
/// strokes end at as many as [`MOST_IN_FLIGHT`] (see [`sent_its_most`]) or once its rule's lists come
/// to 32 MB, so these stay within the 64 MB they were waited for at; and upload buffers made rather
/// than waited for only within the 96 MB that are kept (past them it waits all the same).
pub fn waits_for_none() -> WaitsForNone {
    let was = WAITS_FOR_NONE.get();
    WAITS_FOR_NONE.set(was.or_else(|| Some(crate::work_here().submissions)));
    WaitsForNone(was)
}

/// Whether this thread is to wait for none of the GPU's work now.
pub(crate) fn waits_none() -> bool {
    WAITS_FOR_NONE.get().is_some()
}

/// Whether this thread, waiting for none, has sent as much as it may before it waits: no more is
/// begun then.
pub(crate) fn sent_its_most() -> bool {
    WAITS_FOR_NONE.get().is_some_and(|from| crate::work_here().submissions.wrapping_sub(from) >= MOST_IN_FLIGHT as u64)
}

impl Drop for WaitsForNone {
    fn drop(&mut self) {
        WAITS_FOR_NONE.set(self.0);
    }
}

fn sent_here() {
    SENT_HERE.with(|sent| sent.set(sent.get().wrapping_add(1)));
}

/// The steps [`Steps`] keeps, at most.
const STEPS_KEPT: usize = 32;

/// A step sent: when, what, and where in the code.
#[derive(Debug)]
struct Step {
    at: Instant,
    what: &'static str,
    from: &'static Location<'static>,
}

/// The last steps sent to a device's GPU (submissions, writes, frames shown) and the app's own marks
/// among them (a canvas made: see [`Queue::note_step`]), each with when and where in the code it was
/// sent, newest last, kept for the log of the device lost (see [`Steps::said`]): a Galaxy Tab S9
/// FE's and a Tab S10 Lite's Mali lost its Vulkan device 50 to 350 ms after a canvas was made, the
/// log saying nothing of what had been sent meanwhile (#592).
#[derive(Clone, Debug, Default)]
pub(crate) struct Steps(Arc<Mutex<VecDeque<Step>>>);

impl Steps {
    fn add(&self, what: &'static str, from: &'static Location<'static>) {
        let mut steps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if steps.len() >= STEPS_KEPT {
            steps.pop_front();
        }
        steps.push_back(Step { at: Instant::now(), what, from });
    }

    /// The steps kept, as the log says them, oldest first: each its time before `at` (a device
    /// lost), what it was and where in the code ("12 ms before: submit canvas.rs:5021"); steps after
    /// `at` are said after it.
    pub(crate) fn said(&self, at: Instant) -> String {
        let steps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let said: Vec<String> = steps
            .iter()
            .map(|s| {
                let file = s.from.file().rsplit(['/', '\\']).next().unwrap_or_default();
                let when = match at.checked_duration_since(s.at) {
                    Some(before) => format!("{:.0} ms before", before.as_secs_f64() * 1e3),
                    None => format!("{:.0} ms after", s.at.duration_since(at).as_secs_f64() * 1e3),
                };
                format!("{when}: {} {file}:{}", s.what, s.from.line())
            })
            .collect();
        if said.is_empty() { "none".to_owned() } else { said.join("; ") }
    }
}

/// How many times this thread has sent work to a GPU so far: submissions, writes to buffers and
/// textures, frames shown. Two looks around a call tell whether it sent any (for tests).
pub fn work_sent_here() -> u64 {
    SENT_HERE.with(Cell::get)
}

/// The most submissions the GPU is let fall behind by: one sent past them first waits for all but
/// the newest half of them. wgpu gives each submission a command pool (two with the queue's own
/// writes) and keeps every pool it ever needed at once, for the device's life, and a tablet's
/// Vulkan driver (Adreno 750) keeps in each what the most work recorded in it took (see the
/// canvas's `STROKES_AT_ONCE`). Unbounded, the pools grew with the pieces a burst sent ahead of the
/// GPU: a vector layer of 384 strokes laid again thirty times, four strokes a piece, left 58 pools
/// holding 10,400 of the driver's mappings; held to this, 46 and 8,400, however long the burst.
/// Frames and strokes send a few submissions at a time and never come near it.
const MOST_IN_FLIGHT: usize = 32;

/// The longest a submission waits for those before it (see [`MOST_IN_FLIGHT`]): past that the GPU
/// is let fall further behind (a long piece of work, or a hung driver) rather than hold the app.
const IN_FLIGHT_WAIT_MOST: Duration = Duration::from_secs(2);

/// How far the submissions reached into [`MOST_IN_FLIGHT`], and what they waited past it, since last
/// asked (see [`crate::Gpu::take_flight_notes`]).
#[derive(Debug, Default)]
struct FlightNotes {
    most: AtomicUsize,
    waits: AtomicU64,
    longest_us: AtomicU64,
    summed_us: AtomicU64,
}

impl FlightNotes {
    fn waited(&self, waited: Duration) {
        let us = u64::try_from(waited.as_micros()).unwrap_or(u64::MAX);
        self.waits.fetch_add(1, Ordering::Relaxed);
        self.longest_us.fetch_max(us, Ordering::Relaxed);
        self.summed_us.fetch_add(us, Ordering::Relaxed);
    }
}

/// A device's queue (see the module's notes): wgpu's, each submission and write counted, and the
/// GPU kept within [`MOST_IN_FLIGHT`] submissions of what is sent.
#[derive(Clone, Debug)]
pub struct Queue {
    queue: wgpu::Queue,
    device: wgpu::Device,
    /// The submissions sent and not yet known to be done, oldest first.
    in_flight: Arc<Mutex<VecDeque<wgpu::SubmissionIndex>>>,
    /// How many were, at most, and the submissions that waited for them, for measurements.
    notes: Arc<FlightNotes>,
    /// The last steps sent, for the log of the device lost.
    steps: Steps,
    /// Whether what is sent is left undone, as a test asks (see [`crate::Gpu::refuse_work`]).
    refuses: Arc<std::sync::atomic::AtomicBool>,
}

impl Queue {
    pub(crate) fn new(queue: wgpu::Queue, device: wgpu::Device, steps: Steps) -> Queue {
        Queue { queue, device, in_flight: Arc::default(), notes: Arc::default(), steps, refuses: Arc::default() }
    }

    /// Leaves what is sent from now on undone (`on`), see [`crate::Gpu::refuse_work`].
    pub(crate) fn refuse(&self, on: bool) {
        self.refuses.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Marks `what` (as "canvas made") among the steps sent (see [`Steps`]), with where in the code
    /// it was marked.
    #[track_caller]
    pub fn note_step(&self, what: &'static str) {
        self.steps.add(what, Location::caller());
    }

    /// The last steps sent and the marks among them, as the log of the device lost at `at` says them
    /// (see [`Steps::said`]).
    pub fn last_steps(&self, at: Instant) -> String {
        self.steps.said(at)
    }

    /// [`wgpu::Queue::submit`], counted; past [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// it waits for all but the newest half of them first (the GPU finishes them in order), so
    /// that a burst waits every so often rather than at each. Not on a thread that is to wait for
    /// none now (see [`waits_for_none`]).
    #[track_caller]
    pub fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(&self, command_buffers: I) -> wgpu::SubmissionIndex {
        sent_here();
        crate::work_here::count(|w| w.submissions = w.submissions.wrapping_add(1));
        self.steps.add("submit", Location::caller());
        let index = if self.refuses.load(std::sync::atomic::Ordering::Relaxed) {
            drop(command_buffers.into_iter().collect::<Vec<_>>());
            self.queue.submit([])
        } else {
            self.queue.submit(command_buffers)
        };
        crate::slow_model::submitted(&self.device, &index);
        let in_flight = {
            let mut in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            in_flight.push_back(index.clone());
            in_flight.len()
        };
        self.notes.most.fetch_max(in_flight, Ordering::Relaxed);
        if !waits_none()
            && let Some(waited) = self.wait_past(MOST_IN_FLIGHT)
        {
            self.notes.waited(waited);
        }
        index
    }

    /// See [`crate::Gpu::take_flight_notes`].
    pub(crate) fn take_flight_notes(&self) -> (usize, u64, f64, f64) {
        let ms = |us: &AtomicU64| us.swap(0, Ordering::Relaxed) as f64 / 1000.0;
        let notes = &self.notes;
        let (most, waits) = (notes.most.swap(0, Ordering::Relaxed), notes.waits.swap(0, Ordering::Relaxed));
        (most, waits, ms(&notes.longest_us), ms(&notes.summed_us))
    }

    /// Waits as a submission past [`MOST_IN_FLIGHT`] does, if there are more: for a thread that sent
    /// some while it was to wait for none (see [`waits_for_none`]), once it holds nothing.
    pub fn within_most(&self) {
        self.wait_past(MOST_IN_FLIGHT);
    }

    /// Waits for all but the newest half of [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// as a submission past them would: for a caller about to send some while holding what others
    /// wait on (a read, about to take the canvas), so that it waits here, holding nothing, and its
    /// own submissions then have room. A read waited in its hold of the canvas for the GPU's backlog
    /// (a weak GPU's frames), the touches and frames waiting behind it.
    pub fn catch_up(&self) {
        self.wait_past(MOST_IN_FLIGHT / 2);
    }

    /// Whether no more than a quarter of [`MOST_IN_FLIGHT`] submissions could be sent before one
    /// waits for those before it: a share of a canvas's work laid beside the frames ends there (see
    /// [`crate::Canvas::render_share`]), and none is begun before [`Queue::catch_up`].
    pub fn nearly_full(&self) -> bool {
        let in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).len();
        in_flight + MOST_IN_FLIGHT / 4 >= MOST_IN_FLIGHT
    }

    /// Whether a quarter of [`MOST_IN_FLIGHT`] submissions or more could still be at work: a frame
    /// laying shares beside begins no other then. One share more may take the queue up to
    /// [`Queue::nearly_full`], and the frame's own render comes after.
    pub fn filling(&self) -> bool {
        self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).len() >= MOST_IN_FLIGHT / 4
    }

    /// The GPU was seen idle: all that was sent is known to be done, so that what is sent next is
    /// counted from none ([`Queue::nearly_full`]) and waits for none of its own. Only a wait past
    /// [`MOST_IN_FLIGHT`] looked at what was done otherwise: a frame that sent more than half as
    /// many then waited for its own first ones.
    pub fn seen_idle(&self) {
        self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Past `most` submissions not known to be done, waits for all but the newest half of
    /// [`MOST_IN_FLIGHT`] of them (the GPU finishes them in order), and says how long that took;
    /// none: no more than `most`, nothing waited for.
    #[track_caller]
    fn wait_past(&self, most: usize) -> Option<Duration> {
        let wait_for = {
            let mut in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            if in_flight.len() > most {
                let older = in_flight.len() - MOST_IN_FLIGHT / 2;
                in_flight.drain(..older).next_back()
            } else {
                None
            }
        };
        let older = wait_for?;
        let began = Instant::now();
        // (one that runs out of time, or a device lost, is said by the poll if at all)
        let wait = wgpu::PollType::Wait { submission_index: Some(older), timeout: Some(IN_FLIGHT_WAIT_MOST) };
        let _ = crate::poll(&self.device, wait);
        Some(began.elapsed())
    }

    /// [`wgpu::Queue::write_buffer`], counted.
    #[track_caller]
    pub fn write_buffer(&self, buffer: &wgpu::Buffer, offset: wgpu::BufferAddress, data: &[u8]) {
        sent_here();
        self.steps.add("buffer written", Location::caller());
        self.queue.write_buffer(buffer, offset, data);
    }

    /// [`wgpu::Queue::write_texture`], counted.
    #[track_caller]
    pub fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        data_layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        sent_here();
        self.steps.add("texture written", Location::caller());
        self.queue.write_texture(texture, data, data_layout, size);
    }

    /// [`wgpu::Queue::present`], counted (a frame never drawn to is cleared as it is shown).
    #[track_caller]
    pub fn present(&self, frame: wgpu::SurfaceTexture) {
        sent_here();
        self.steps.add("frame shown", Location::caller());
        self.queue.present(frame);
    }
}

impl std::ops::Deref for Queue {
    type Target = wgpu::Queue;

    fn deref(&self) -> &wgpu::Queue {
        &self.queue
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST_IN_FLIGHT, STEPS_KEPT, work_sent_here};
    use std::time::{Duration, Instant};

    /// The log of a device lost tells the last steps sent to the GPU (#592): each submission and
    /// write, and a mark of the app's own ("canvas made"), oldest first, with how long before the
    /// loss and where in the code each was sent from, the caller's line, not the queue's own; at most
    /// `STEPS_KEPT` of them.
    #[test]
    fn the_last_steps_sent_say_where_each_was_sent_from() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("steps"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.note_step("canvas made");
        let marked = line!() - 1;
        gpu.queue.write_buffer(&buffer, 0, &[0; 4]);
        let written = line!() - 1;
        let encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.queue.submit([encoder.finish()]);
        let submitted = line!() - 1;
        let lost = Instant::now();
        let said = gpu.queue.last_steps(lost);
        println!("{said}");
        let tail = [
            format!("canvas made sent.rs:{marked}"),
            format!("buffer written sent.rs:{written}"),
            format!("submit sent.rs:{submitted}"),
        ];
        let at: Vec<usize> = tail.iter().map(|t| said.find(t.as_str()).unwrap_or(usize::MAX)).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1] && w[1] != usize::MAX), "{said}");
        assert!(said.ends_with(&format!("ms before: submit sent.rs:{submitted}")), "{said}");
        assert!(said.split("; ").count() <= STEPS_KEPT, "{said}");
        for _ in 0..2 * STEPS_KEPT {
            gpu.queue.note_step("filler");
        }
        assert_eq!(gpu.queue.last_steps(Instant::now()).split("; ").count(), STEPS_KEPT);
    }

    /// Submissions long done count as at work until the GPU is seen idle: then the queue is counted
    /// from none.
    #[test]
    fn a_queue_seen_idle_is_counted_from_none() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        for _ in 0..MOST_IN_FLIGHT {
            gpu.queue.submit(std::iter::empty());
        }
        gpu.wait().unwrap();
        assert!(gpu.queue.nearly_full() && gpu.queue.filling());
        assert!(gpu.idle());
        gpu.queue.seen_idle();
        assert!(!gpu.queue.nearly_full() && !gpu.queue.filling());
    }

    /// Each submission and write is counted on the thread that makes it, and only there.
    #[test]
    fn what_a_thread_sends_is_counted_on_it_alone() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("counted"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let before = work_sent_here();
        gpu.queue.write_buffer(&buffer, 0, &[1; 16]);
        let encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.queue.submit([encoder.finish()]);
        assert_eq!(work_sent_here() - before, 2);
        // another thread's work isn't this one's
        let elsewhere = {
            let (queue, buffer) = (gpu.queue.clone(), buffer.clone());
            std::thread::spawn(move || {
                let before = work_sent_here();
                queue.write_buffer(&buffer, 16, &[2; 16]);
                queue.submit(std::iter::empty());
                work_sent_here() - before
            })
            .join()
            .unwrap()
        };
        assert_eq!(elsewhere, 2);
        assert_eq!(work_sent_here() - before, 2);
        gpu.wait().unwrap();
        assert_eq!(gpu.errors(), 0);
    }

    /// Small submissions sent in a burst behind long work (copies to and fro of two big textures)
    /// leave the GPU at most [`MOST_IN_FLIGHT`] behind: one past them waits for the GPU. Before,
    /// all of them were left to it at once, wgpu keeping a command pool for each for good (with
    /// what the Adreno Vulkan driver keeps in it). Printed: the most found in flight, and how long
    /// the burst and the long work took. `LONG_WAIT_COPIES` (600) says how much work that is.
    #[test]
    fn a_burst_of_submissions_never_leaves_the_gpu_more_than_its_most_behind() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let copies: usize = std::env::var("LONG_WAIT_COPIES").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
        let size = wgpu::Extent3d { width: 4096, height: 4096, depth_or_array_layers: 1 };
        let texture = |label| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (a, b) = (texture("a"), texture("b"));
        let small = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("small"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // whether `index` is done, looked at without waiting
        let done = |index: &wgpu::SubmissionIndex| {
            let now = wgpu::PollType::Wait { submission_index: Some(index.clone()), timeout: Some(Duration::ZERO) };
            crate::poll(&gpu.device, now).is_ok()
        };
        gpu.wait().unwrap();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for _ in 0..copies {
            encoder.copy_texture_to_texture(a.as_image_copy(), b.as_image_copy(), size);
            encoder.copy_texture_to_texture(b.as_image_copy(), a.as_image_copy(), size);
        }
        let long = gpu.queue.submit([encoder.finish()]);
        let started = Instant::now();
        // the burst: each looked at as it is sent, how many sent the GPU hasn't finished (it
        // finishes them in order)
        let (mut sent, mut first_left, mut most) = (Vec::new(), 0, 0);
        let mut behind_at_first = false;
        for k in 0..4 * MOST_IN_FLIGHT {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.clear_buffer(&small, 0, None);
            sent.push(gpu.queue.submit([encoder.finish()]));
            while sent.get(first_left).is_some_and(done) {
                first_left += 1;
            }
            if k == 0 {
                behind_at_first = !done(&long);
            }
            most = most.max(sent.len() - first_left);
        }
        let burst = started.elapsed();
        gpu.wait().unwrap();
        let worked = started.elapsed();
        println!(
            "{}: {} small submissions sent behind long copies in {} ms, all of it done in {} ms; the most the GPU was \
             behind: {most} (at most {MOST_IN_FLIGHT})",
            gpu.adapter.get_info().name,
            sent.len(),
            burst.as_millis(),
            worked.as_millis()
        );
        assert!(most <= MOST_IN_FLIGHT, "the GPU was {most} submissions behind");
        assert_eq!(gpu.errors(), 0);
        // (a GPU through the long work before the burst came near the most, as OpenGL ES on an
        // Adreno 750 was in 26 ms, has nothing to wait for: shown, not failed)
        if !behind_at_first || most < MOST_IN_FLIGHT / 2 {
            eprintln!("the GPU kept up with the burst: nothing waited");
        }
    }

    /// A queue caught up (as a read does before it takes the canvas) has room for half of
    /// [`MOST_IN_FLIGHT`] submissions more, none of which waits: before, a read's own submissions,
    /// sent in its hold of the canvas, waited there for the older half of the GPU's backlog.
    /// Printed: how many submissions were in flight before and after catching up.
    #[test]
    fn a_caught_up_queue_sends_half_its_most_without_a_wait() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let send = || gpu.queue.submit([gpu.device.create_command_encoder(&Default::default()).finish()]);
        let in_flight = || gpu.queue.in_flight.lock().unwrap().len();
        for _ in 0..MOST_IN_FLIGHT + 5 {
            send();
        }
        let before = in_flight();
        gpu.queue.catch_up();
        let after = in_flight();
        println!("in flight: {before} before catching up, {after} after");
        assert!(before <= MOST_IN_FLIGHT && after <= MOST_IN_FLIGHT / 2, "{before} in flight, then {after}");
        for i in 0..MOST_IN_FLIGHT / 2 {
            send();
            assert_eq!(in_flight(), after + i + 1, "submission {i} after catching up waited");
        }
    }
}
