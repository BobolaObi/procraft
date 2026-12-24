//! Who holds a lock, and since when. A call that waits on one a long time (the app's own thread
//! waiting on the canvas would freeze the interface) says in the log what held it, on which thread
//! and for how long, so a log shared after a freeze names its cause.

use std::panic::Location;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A wait on a lock longer than this goes in the log, with what held it.
pub(crate) const LONG_WAIT: Duration = Duration::from_secs(1);

/// A wait of the app's own thread for the canvas shorter than this isn't kept for a freeze's line
/// (see [`CanvasWait`]).
const WAIT_KEPT: Duration = Duration::from_millis(2);

/// The name of the thread that draws a window's frames on the tablets (no longer than the 15 bytes
/// Linux keeps of a thread's name).
pub(crate) const FRAME_THREAD: &str = "procraft-render";

#[cfg(test)]
std::thread_local! {
    /// How many times this thread has taken a lock told to a [`Holder`] (the canvas's): for the
    /// tests' look at what the app's thread takes.
    pub(crate) static TAKEN_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where a lock was last taken, on which thread, and when.
#[derive(Default)]
pub(crate) struct Holder {
    last: parking_lot::Mutex<Option<Taken>>,
}

#[derive(Clone, Debug)]
struct Taken {
    at: &'static Location<'static>,
    thread: Arc<str>,
    since: Instant,
}

impl Holder {
    /// The lock was just taken at `at`, on this thread.
    pub(crate) fn took(&self, at: &'static Location<'static>) {
        #[cfg(test)]
        TAKEN_HERE.with(|n| n.set(n.get() + 1));
        let thread = THREAD.with(Arc::clone);
        *self.last.lock() = Some(Taken { at, thread, since: Instant::now() });
    }

    /// How long ago the lock was last taken (not knowing whether it has been let go since).
    pub(crate) fn taken_ago(&self) -> Option<Duration> {
        self.last.lock().as_ref().map(|t| t.since.elapsed())
    }

    /// The thread that took the lock last (the tests put a wait on it down to that thread).
    #[cfg(test)]
    pub(crate) fn thread(&self) -> Option<Arc<str>> {
        self.last.lock().as_ref().map(|t| Arc::clone(&t.thread))
    }

    /// Who took the lock last, where and how long ago, as the log says it.
    pub(crate) fn said(&self) -> String {
        match self.last.lock().clone() {
            Some(t) => format!("taken at {} on {} {} ms before", place(t.at), t.thread, t.since.elapsed().as_millis()),
            None => "not taken yet".to_owned(),
        }
    }
}

/// A wait of the app's own thread for the canvas, for the line of the freeze it was part of (see
/// `watch_notes.rs`): where it waited, how long and until when, and who had the canvas last as the
/// wait ended, with how long they had had it.
#[derive(Clone, Debug)]
pub(crate) struct CanvasWait {
    at: &'static Location<'static>,
    pub(crate) long: Duration,
    pub(crate) ended: Instant,
    behind: Option<Taken>,
}

impl CanvasWait {
    /// Whether a frame had the canvas.
    pub(crate) fn behind_a_frame(&self) -> bool {
        self.behind.as_ref().is_some_and(|t| &*t.thread == FRAME_THREAD)
    }

    /// "`long` ms at `where`: taken at `where` on `thread` `ms` ms before", before the wait's end.
    pub(crate) fn said(&self) -> String {
        let behind = self.behind.as_ref().map_or_else(String::new, |t| {
            let held = self.ended.saturating_duration_since(t.since).as_millis();
            format!(": taken at {} on {} {held} ms before", place(t.at), t.thread)
        });
        format!("{} ms at {}{behind}", self.long.as_millis(), place(self.at))
    }

    /// A wait of `long` until `ended`, behind `thread`, which had had the canvas for `held`.
    #[cfg(test)]
    #[track_caller]
    pub(crate) fn made_up(long: Duration, ended: Instant, thread: &str, held: Duration) -> CanvasWait {
        let at = Location::caller();
        CanvasWait { at, long, ended, behind: Some(Taken { at, thread: thread.into(), since: ended - held }) }
    }
}

/// This thread waited `long` for the canvas at `at`, whether it then got it or gave up, `holder`
/// still naming who had it: kept for a freeze's line if this is the app's own thread.
pub(crate) fn note_wait(at: &'static Location<'static>, long: Duration, holder: &Holder) {
    if long >= WAIT_KEPT && APPS_OWN.with(|own| *own) {
        let behind = holder.last.lock().clone();
        crate::watch_notes::canvas_waited(CanvasWait { at, long, ended: Instant::now(), behind });
    }
}

/// `at` as the log says it: the file in the crate and the line.
pub(crate) fn place(at: &Location<'_>) -> String {
    let file = at.file().rsplit(['/', '\\']).next().unwrap_or(at.file());
    format!("{file}:{}", at.line())
}

std::thread_local! {
    /// This thread's name, read once.
    static THREAD: Arc<str> = Arc::from(thread_name());
    /// Whether this is the app's own thread, looked at once (see [`apps_own_thread`]).
    static APPS_OWN: bool = apps_own_thread();
}

/// Whether the calling thread is the app's own, which the interface runs on: the process's first,
/// on every platform.
fn apps_own_thread() -> bool {
    #[cfg(target_os = "ios")]
    {
        objc2::MainThreadMarker::new().is_some()
    }
    #[cfg(not(target_os = "ios"))]
    {
        // (the desktop's, which Rust names; on Android Rust didn't start it, and it is the one
        // whose number is the process's)
        std::thread::current().name() == Some("main")
            || crate::device::proc_file("thread-self/stat").is_some_and(|stat| first_thread(&stat, std::process::id()))
    }
}

/// Whether the thread a `/proc/thread-self/stat` tells of (its number first) is the first of the
/// process `process`.
#[cfg_attr(target_os = "ios", allow(dead_code))]
fn first_thread(stat: &str, process: u32) -> bool {
    stat.split_whitespace().next().and_then(|n| n.parse().ok()) == Some(process)
}

#[cfg(test)]
std::thread_local! {
    /// This thread's longest wait on the canvas since it was last taken (see [`take_longest_wait`]).
    static LONGEST: std::cell::Cell<Option<(Duration, &'static Location<'static>)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
std::thread_local! {
    /// What held the canvas as this thread's longest wait on it ended (see [`longest_wait_behind`]).
    static BEHIND: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// This thread waited `long` for the canvas at `at`, `holder` still naming who had it before
/// (kept for the tests' look at what the app's thread waits on: see [`take_longest_wait`]).
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn waited(at: &'static Location<'static>, long: Duration, holder: &Holder) {
    #[cfg(test)]
    LONGEST.with(|most| {
        if most.get().is_none_or(|(was, _)| long > was) {
            most.set(Some((long, at)));
            BEHIND.with(|behind| *behind.borrow_mut() = holder.said());
        }
    });
}

/// Who held the canvas as this thread's longest wait on it ended (where it was taken, on which
/// thread and how long before): a test that finds the wait too long says what it was behind.
#[cfg(test)]
pub(crate) fn longest_wait_behind() -> String {
    BEHIND.with(|behind| behind.borrow().clone())
}

/// This thread's longest wait on the canvas since this was last asked, and where it waited.
#[cfg(test)]
pub(crate) fn take_longest_wait() -> Option<(Duration, &'static Location<'static>)> {
    LONGEST.with(std::cell::Cell::take)
}

/// The calling thread's name, as the log says it: the system's name for it where there is one
/// (the app's own thread, which Rust didn't start, has no name of Rust's).
pub(crate) fn thread_name() -> String {
    if let Some(name) = crate::device::proc_file("thread-self/comm")
        && !name.trim().is_empty()
    {
        return name.trim().to_owned();
    }
    let t = std::thread::current();
    t.name().map_or_else(|| format!("{:?}", t.id()), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's own thread is known where Rust didn't start it (Android's), by its number.
    #[test]
    fn the_app_s_own_thread_is_the_process_s_first() {
        assert!(first_thread("11557 (oid.procraft) S 1071 1071 0 0 -1", 11557));
        assert!(!first_thread("11602 (procraft-render) S 1071 1071 0 0 -1", 11557));
        assert!(!first_thread("", 11557));
        assert!(FRAME_THREAD.len() <= 15, "Linux cuts a thread's name there");
    }

    #[test]
    fn the_holder_says_where_and_on_which_thread_the_lock_was_taken() {
        let h = Holder::default();
        assert_eq!(h.said(), "not taken yet");
        std::thread::Builder::new()
            .name("taker".into())
            .spawn({
                let h = std::sync::Arc::new(h);
                move || {
                    h.took(Location::caller());
                    let said = h.said();
                    assert!(said.starts_with("taken at held.rs:"), "{said}");
                    assert!(said.contains(" on taker "), "{said}");
                    assert!(said.ends_with(" ms before"), "{said}");
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
