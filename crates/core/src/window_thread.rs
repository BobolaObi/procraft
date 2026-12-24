//! The thread that draws into the window, and letting the window go without waiting on it for long.
//!
//! The system takes the window away on the interface's thread (Home, the lock button), perhaps while
//! that thread is still making the GPU's device, its pipelines or the canvas: seconds on a slow
//! tablet, and nothing there can be stopped part way. So the window's going waits [`LET_GO_WAIT`] at
//! most; a thread not through by then ends by itself (it holds the window's own reference, which
//! outlives the system's), and the next window's thread waits for it before it draws.

use crate::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the window's going waits for its thread: many frames, and well short of what makes the
/// system ask whether to close the app.
const LET_GO_WAIT: Duration = Duration::from_millis(500);

/// How often it looks whether the thread is through.
const LET_GO_LOOK: Duration = Duration::from_millis(1);

/// A window's thread, and whether its window was let go.
struct Running {
    handle: std::thread::JoinHandle<()>,
    gone: Arc<AtomicBool>,
    /// Only asked to stop so far (see [`Shared::ask_window_to_go`]).
    asked: bool,
}

/// The window's thread (see the module's notes).
#[derive(Default)]
pub(crate) struct WindowThread {
    now: Mutex<Option<Running>>,
    /// One whose window went while it was still at work.
    ending: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Shared {
    /// Begins a thread that draws into a window with `draw`, until [`Shared::let_window_go`] (which
    /// the window before must have had): once the one before it has ended.
    #[cfg_attr(not(any(target_os = "android", target_os = "ios", test)), allow(dead_code))]
    pub(crate) fn begin_window_thread(
        self: &Arc<Self>,
        draw: impl FnOnce(&Arc<Shared>) + Send + 'static,
    ) -> std::io::Result<()> {
        let before = self.thread.ending.lock().unwrap_or_else(PoisonError::into_inner).take();
        if before.is_none() {
            self.lock().stop = false;
        }
        let gone = Arc::new(AtomicBool::new(false));
        let (shared, let_go) = (Arc::clone(self), Arc::clone(&gone));
        let handle = std::thread::Builder::new().name(crate::held::FRAME_THREAD.to_owned()).spawn(move || {
            if let Some(before) = before {
                let _ = before.join();
                let mut st = shared.lock();
                // (this window gone as well meanwhile: `stop` is its own)
                if let_go.load(Ordering::Relaxed) {
                    return;
                }
                st.stop = false;
                drop(st);
                // (it said none would take the pen's input, as it ended)
                shared.set_frames_take_pen(true);
            }
            draw(&shared);
        })?;
        *self.thread.now.lock().unwrap_or_else(PoisonError::into_inner) = Some(Running { handle, gone, asked: false });
        Ok(())
    }

    /// Asks the window's thread, if there is one, to stop, and returns at once: whoever lets go of the
    /// window or the canvas next waits for it.
    pub(crate) fn ask_window_to_go(&self) {
        if let Some(running) = self.thread.now.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            let mut st = self.lock();
            running.asked = true;
            running.gone.store(true, Ordering::Relaxed);
            st.stop = true;
            self.wake.notify_all();
        }
    }

    /// Waits for a window's thread that was asked to stop, however long it is still at work: off the
    /// interface's thread, before the canvas it may be making is let go.
    pub(crate) fn wait_for_window_asked_to_go(&self) {
        let asked = {
            let mut now = self.thread.now.lock().unwrap_or_else(PoisonError::into_inner);
            if now.as_ref().is_some_and(|r| r.asked) { now.take() } else { None }
        };
        if let Some(Running { handle, .. }) = asked {
            let _ = handle.join();
            self.lock().stop = false;
        }
    }

    /// Whether the window has a thread not let go of yet.
    #[cfg(test)]
    pub(crate) fn has_window_thread(&self) -> bool {
        self.thread.now.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    /// Ends the window's thread, if there is one: waited for, [`LET_GO_WAIT`] at most.
    pub(crate) fn let_window_go(&self) {
        let Some(Running { handle, gone, .. }) = self.thread.now.lock().unwrap_or_else(PoisonError::into_inner).take()
        else {
            return;
        };
        {
            let mut st = self.lock();
            gone.store(true, Ordering::Relaxed);
            st.stop = true;
            self.wake.notify_all();
        }
        let until = Instant::now() + LET_GO_WAIT;
        while !handle.is_finished() {
            if Instant::now() >= until {
                log::warn!("the window went while its thread was still at work: it ends by itself");
                *self.thread.ending.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
                return;
            }
            std::thread::sleep(LET_GO_LOOK);
        }
        let _ = handle.join();
        self.lock().stop = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Waits for the window to go, as the render loop does.
    fn until_stopped(shared: &Shared) {
        let mut st = shared.lock();
        while !st.stop {
            shared.wake.wait(&mut st);
        }
    }

    /// The window gone while its thread makes the device (seconds in a driver's call on a slow
    /// tablet): the interface goes on at once, and a window given meanwhile is drawn into once that
    /// thread is through, by its own thread alone, and let go as ever.
    #[test]
    fn a_window_gone_while_its_thread_is_busy_is_let_go_at_once_and_the_next_one_draws() {
        let s = crate::CanvasSession::new(64, 64);
        let (made, making) = mpsc::channel::<()>();
        let (said, says) = mpsc::channel::<&str>();
        let first = said.clone();
        s.shared
            .begin_window_thread(move |shared| {
                let _ = making.recv_timeout(Duration::from_secs(10));
                until_stopped(shared);
                let _ = first.send("the first ended");
            })
            .unwrap();
        let t = Instant::now();
        s.detach_window();
        assert!(t.elapsed() < Duration::from_secs(2), "the window's going waited {:?}", t.elapsed());
        // two more windows while it is still at work, the first of them gone again
        s.shared.begin_window_thread(|_| panic!("drew into a window long gone")).unwrap();
        s.detach_window();
        s.shared
            .begin_window_thread(move |shared| {
                let _ = said.send("the last draws");
                until_stopped(shared);
                let _ = said.send("the last ended");
            })
            .unwrap();
        assert!(says.recv_timeout(Duration::from_millis(100)).is_err(), "nothing draws beside the first");
        made.send(()).unwrap();
        let wait = Duration::from_secs(10);
        assert_eq!(says.recv_timeout(wait), Ok("the first ended"));
        assert_eq!(says.recv_timeout(wait), Ok("the last draws"));
        assert!(says.recv_timeout(Duration::from_millis(100)).is_err(), "it goes on until its own window goes");
        s.detach_window();
        assert_eq!(says.recv_timeout(wait), Ok("the last ended"));
        assert!(!s.shared.lock().stop, "nothing left stopped");
    }
}
