//! The canvas of an artwork being opened, made ahead of its window (#564): its layers read and put
//! on the GPU from the moment it is opened, on a thread of its own with the app's device, while the
//! app reads the brushes, sets the session up and brings up the canvas's screen and its surface.
//! The window's render thread then waits only for what is left of it, and takes what went wrong
//! making it as if it had gone wrong there (a device lost is made anew, a canvas Vulkan refuses is
//! made on OpenGL ES, the rest told).

use std::sync::Arc;

use procraft_gpu::{Gpu, GpuError};

use crate::{CanvasSession, Shared, device};

/// The canvas being made ahead of the window, and what came of it, for the window's render thread.
#[derive(Default)]
pub(crate) struct Ahead {
    /// It is being made (or the app's device waited for, to make it on): the window waits for it.
    pub(crate) making: bool,
    /// Why it couldn't be made, not told yet: the window's render thread takes it as its own.
    failed: Option<GpuError>,
    /// Its try of the device's backend (see [`device::Showing`]): a driver crashing the app as the
    /// canvas is made counts against the backend, as it does in the window's render thread. Held
    /// until that thread has begun its own.
    showing: Option<device::Showing>,
    /// How many canvases of the artwork's opened layers were begun (for tests: one, made ahead,
    /// and none beside it).
    #[cfg(test)]
    pub(crate) begun: usize,
}

#[uniffi::export]
impl CanvasSession {
    /// Begins making the canvas of an artwork just opened to be shown, on a thread of its own with
    /// the app's GPU device (made by `warm_gpu`): its layers are read and put on the GPU while the
    /// app reads the brushes and brings up the canvas's screen, and the window's first frame waits
    /// only for what is left. Nothing if the app has no device yet, or a lost one: the window makes
    /// the canvas then, as it does without this. Not for an artwork opened only to be exported.
    pub fn begin_canvas(&self) {
        Shared::begin_canvas(&self.shared, None);
    }
}

impl Shared {
    /// [`CanvasSession::begin_canvas`] on `gpu` (none: the app's device, waited for while it is
    /// being made). Nothing if the session has a canvas or a device already, or is being made one.
    pub(crate) fn begin_canvas(shared: &Arc<Shared>, gpu: Option<Gpu>) {
        {
            let mut st = shared.lock();
            if st.canvas.is_some()
                || st.gpu.is_some()
                || st.closed
                || st.pixels_lost
                || st.canvas_making
                || st.canvas_ahead.making
            {
                return;
            }
            st.canvas_ahead.making = true;
        }
        // (a test's budget and memory free, which are its thread's own, go with it)
        #[cfg(test)]
        let tests = (crate::layers::TEST_RESIDENT_BUDGET.get(), device::MEMORY_FREE.get());
        let on = Arc::clone(shared);
        let spawned = std::thread::Builder::new().name("procraft-open".to_owned()).spawn(move || {
            #[cfg(test)]
            {
                crate::layers::TEST_RESIDENT_BUDGET.set(tests.0);
                device::MEMORY_FREE.set(tests.1);
            }
            on.make_ahead(gpu);
        });
        if let Err(e) = spawned {
            log::warn!("the canvas is made with its window: no thread to make it ahead ({e})");
            shared.ahead_made(Ok(()));
        }
    }

    /// The canvas made ahead on `gpu`, else the app's device if it has one (not lost), on this
    /// thread; then the window's render thread told.
    fn make_ahead(&self, gpu: Option<Gpu>) {
        let Some(gpu) = gpu.or_else(|| device::kept().clone()).filter(|g| !g.is_lost()) else {
            return self.ahead_made(Ok(()));
        };
        let showing = device::Showing::begin();
        self.lock().canvas_ahead.showing = Some(showing);
        let started = std::time::Instant::now();
        // a panic (in a driver's wrapper, say) is what went wrong making it, for the window to take
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.make_canvas_untold_on(Some(gpu))))
            .unwrap_or_else(|panic| Err(GpuError::Failed(procraft_gpu::panic_message(panic.as_ref()).to_owned())));
        match &made {
            Ok(()) => log::info!("the canvas made ahead of its window in {} ms", started.elapsed().as_millis()),
            Err(e) => log::warn!("the canvas couldn't be made ahead of its window: {e}"),
        }
        self.ahead_made(made);
    }

    /// The canvas made ahead is done with (`made`): the window's render thread, waiting for it,
    /// takes what went wrong.
    fn ahead_made(&self, made: Result<(), GpuError>) {
        let mut st = self.lock();
        st.canvas_ahead.making = false;
        st.canvas_ahead.failed = made.err();
        self.wake.notify_all();
    }

    /// The canvas as the window's render thread makes it before its first frame: one being made
    /// ahead of the window waited for (none made beside it), and what went wrong there handed back
    /// as if it had gone wrong here; else made here, as [`Shared::make_canvas_untold`] makes it. Back
    /// at once if the window is told to stop meanwhile.
    #[cfg_attr(not(any(target_os = "android", target_os = "ios", test)), allow(dead_code))]
    pub(crate) fn canvas_for_window(&self) -> Result<(), GpuError> {
        let (failed, showing) = {
            let mut st = self.lock();
            while st.canvas_ahead.making && !st.stop {
                self.wake.wait(&mut st);
            }
            // (the window gone: the next one takes what was made, or makes it)
            if st.canvas_ahead.making || st.stop {
                return Ok(());
            }
            (st.canvas_ahead.failed.take(), st.canvas_ahead.showing.take())
        };
        // (the window's own try goes on from here)
        drop(showing);
        match failed {
            Some(e) => Err(e),
            None => self.make_canvas_untold(),
        }
    }
}

/// A canvas begun (for tests: see [`Ahead::begun`]).
#[cfg(test)]
pub(crate) fn begun(st: &mut crate::State) {
    st.canvas_ahead.begun += 1;
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use procraft_engine::view::View;
    use procraft_gpu::{Gpu, GpuError, wgpu};

    use crate::{CanvasSession, Shared};

    /// `dir`'s artwork opened as the gallery opens it, shown whole in a tablet's window, with no
    /// device or canvas yet.
    fn opened(dir: &Path) -> Arc<CanvasSession> {
        let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        let mut st = s.shared.lock();
        let (w, h) = (st.doc.width(), st.doc.height());
        st.window_size = (1600, 2560);
        st.view = Some(View::fit((w, h), (1600, 2560)));
        drop(st);
        s
    }

    fn ms(d: Duration) -> f64 {
        d.as_secs_f64() * 1000.0
    }

    /// #564: an artwork's canvas begun as it opens is made while the app does the rest of its
    /// opening (reading the brushes, setting the session up, bringing up the canvas's screen and
    /// its surface: here a wait of three quarters of what the canvas takes to make), so the
    /// window's render thread, when it comes, waits for about a quarter of it, not all of it: at
    /// most 60% of the canvas's making alone (the least of two rounds each, made alone and begun
    /// ahead in turn, with every other test running). The canvas is the artwork as saved, its undo
    /// history back, and the window makes none beside it. Must fail with the canvas begun only by
    /// the window (it then waits for all of it). The numbers are printed.
    #[test]
    fn a_canvas_begun_as_its_artwork_opens_is_mostly_made_when_its_window_wants_it() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        // the device's pipelines made first, as the app makes them before any artwork opens
        {
            let warm = CanvasSession::new(64, 64);
            warm.shared.lock().gpu = Some(gpu.clone());
            warm.shared.make_canvas();
        }
        let dir = crate::open_cost_tests::saved_artwork("ahead", 2732, 2732, 12, 2, &gpu);
        // (read once into the system's cache first)
        drop(opened(&dir));
        let (mut alone, mut waited) = (Duration::MAX, Duration::MAX);
        for _ in 0..2 {
            // the canvas made alone, as the window makes it
            let s = opened(&dir);
            s.shared.lock().gpu = Some(gpu.clone());
            let t = Instant::now();
            s.shared.make_canvas_untold().unwrap();
            let this = t.elapsed();
            alone = alone.min(this);
            s.release_canvas();
            drop(s);
            let _ = gpu.wait();
            // begun as it opens, the app's own opening meanwhile, then the window's
            let s = opened(&dir);
            Shared::begin_canvas(&s.shared, Some(gpu.clone()));
            std::thread::sleep(this * 3 / 4);
            let t = Instant::now();
            s.shared.canvas_for_window().unwrap();
            waited = waited.min(t.elapsed());
            {
                let st = s.shared.lock();
                assert!(st.canvas.is_some() && st.pending_pixels.is_empty(), "the canvas is in place");
                assert_eq!(st.canvas_ahead.begun, 1, "one canvas made, ahead: none beside it");
                assert!(st.error.is_none() && !st.canvas_failed);
            }
            assert!(s.info().can_undo, "the undo history came back with it");
            // what it shows is the artwork as saved: every layer's pixels as read
            let known = s.shared.saving.lock().unwrap().known(&dir).len();
            assert_eq!(known, 12, "every layer read and known to the next save");
            s.release_canvas();
            drop(s);
            let _ = gpu.wait();
        }
        println!(
            "the canvas made alone in {:.0} ms; begun as it opened, the window waited {:.0} ms for it",
            ms(alone),
            ms(waited)
        );
        assert!(
            waited.as_secs_f64() <= alone.as_secs_f64() * 0.6,
            "the window waited {:.0} ms of the {:.0} ms the canvas takes to make",
            ms(waited),
            ms(alone)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window's render thread coming while the canvas is still being made ahead waits for it
    /// (frames count only with a canvas: one that went on without would show an empty artwork as
    /// opened), makes none beside it, and is let go at once when told to stop. Must fail with the
    /// window making its own (it finds the canvas being made, and goes on without one).
    #[test]
    fn the_window_waits_for_the_canvas_being_made_ahead() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let dir = crate::open_cost_tests::saved_artwork("ahead-wait", 1536, 1536, 6, 0, &gpu);
        let s = opened(&dir);
        Shared::begin_canvas(&s.shared, Some(gpu.clone()));
        s.shared.canvas_for_window().unwrap();
        {
            let st = s.shared.lock();
            assert!(st.canvas.is_some(), "the window had the canvas once it was let go");
            assert_eq!(st.canvas_ahead.begun, 1, "one canvas made: none beside it");
        }
        s.release_canvas();
        // told to stop while it waits: back at once, the canvas going on being made
        let s = opened(&dir);
        Shared::begin_canvas(&s.shared, Some(gpu.clone()));
        let stopper = {
            let shared = Arc::clone(&s.shared);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                let mut st = shared.lock();
                st.stop = true;
                shared.wake.notify_all();
            })
        };
        let t = Instant::now();
        s.shared.canvas_for_window().unwrap();
        let back = t.elapsed();
        assert!(s.shared.lock().canvas.is_none(), "back before the canvas was made");
        stopper.join().unwrap();
        // (then made: the window's next start finds it)
        let until = Instant::now() + Duration::from_secs(60);
        while s.shared.lock().canvas.is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let st = s.shared.lock();
        assert!(st.canvas.is_some(), "made ahead all the same");
        assert_eq!(st.canvas_ahead.begun, 1);
        drop(st);
        println!("a window told to stop came back after {} ms", back.as_millis());
        s.release_canvas();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The canvas made ahead is its artwork's opening as one made with the window is: it holds an
    /// opening's turn until the artwork shows (see `canvas_turns.rs`: what isn't shown makes way for
    /// it). Must fail with the canvas made ahead beside the turns.
    #[test]
    fn a_canvas_made_ahead_has_its_opening_s_turn() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let dir = crate::open_cost_tests::saved_artwork("ahead-turn", 512, 512, 2, 0, &gpu);
        let s = opened(&dir);
        Shared::begin_canvas(&s.shared, Some(gpu));
        let until = Instant::now() + Duration::from_secs(60);
        while s.shared.lock().canvas_ahead.making && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(s.shared.lock().canvas.is_some());
        assert!(s.shared.lock().opening.is_some(), "its opening goes on until it shows");
        s.release_canvas();
        assert!(s.shared.lock().opening.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A canvas that can't be made ahead (here larger than the GPU's textures go) is told by the
    /// window's render thread as if it had made it there, so a device lost making it is made anew
    /// and one Vulkan refuses is made on OpenGL ES (see `render.rs`): handed back once, not told to
    /// the app yet, and not made again beside it. Must fail with the window making its own.
    #[test]
    fn a_canvas_that_can_t_be_made_ahead_is_the_window_s_to_tell() {
        let limits = wgpu::Limits { max_texture_dimension_2d: 1024, ..wgpu::Limits::downlevel_defaults() };
        let Ok(gpu) = Gpu::headless_limited(limits) else { return eprintln!("skipped: no GPU") };
        let s = CanvasSession::new(1500, 64);
        Shared::begin_canvas(&s.shared, Some(gpu.clone()));
        let failed = s.shared.canvas_for_window();
        assert!(matches!(failed, Err(GpuError::TooLarge(..))), "{:?}", failed.err());
        let st = s.shared.lock();
        assert!(st.canvas.is_none() && st.canvas_failed);
        assert!(st.error.is_none(), "not told yet: the window's render thread tells it, or tries elsewhere");
        assert_eq!(st.canvas_ahead.begun, 1, "not made again beside it");
        assert!(st.canvas_ahead.failed.is_none(), "handed back once");
    }
}
