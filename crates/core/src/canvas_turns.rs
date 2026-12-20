//! One canvas at a time where none is shown: an artwork opened to be exported, previewed or packaged
//! is on the GPU as a whole canvas of its own, however little of it is wanted. Two at once took a
//! tablet of 6 GB past what it had: Preview asking again as its window changed, two files asked of
//! one drag, a plugin's folder's package made while another artwork opened (#617, discord).
//!
//! So each takes its turn ([`Turns::take`]) before its canvas is made and holds it until the canvas
//! has gone. What is wanted no more is called off: a preview when another is asked for, a preview
//! and a folder's package when an artwork opens to be painted on ([`Turns::opening`]), which waits a
//! moment for their memory, and for that of an artwork left while it still opened. An export someone asked for is never called off; it waits for its turn,
//! and for an opening to show, [`WAITS_MOST`] at most: it goes on beside what is there after that,
//! as it did, rather than never.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What a canvas not shown is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// A picture to look at in the gallery, by when it was asked for ([`asked_now`]): the newest is the
    /// one wanted, also where the one before took longer to read and comes for its turn after it.
    Preview(u64),
    /// A file someone asked for.
    Export,
    /// A package for a plugin's folder: made when nothing else is going on, or tried again later.
    Folder,
}

/// When something is asked for: more than at any time before.
pub(crate) fn asked_now() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl For {
    fn is_preview(self) -> bool {
        matches!(self, For::Preview(_))
    }

    /// Whether it is called off when an artwork opens to be painted on.
    fn gives_way(self) -> bool {
        self != For::Export
    }
}

/// The longest an export waits for its turn (a preview: [`PREVIEW_WAITS_MOST`]).
const WAITS_MOST: Duration = Duration::from_secs(30);
const PREVIEW_WAITS_MOST: Duration = Duration::from_secs(5);

/// The longest an opening waits for what it called off to let its canvas go: about a layer read, or
/// a part of a picture composited.
const OPENING_WAITS_MOST: Duration = Duration::from_secs(2);

/// How long a wait goes on before it looks again whether it is called off.
const SLICE: Duration = Duration::from_millis(25);

/// A canvas's turn taken.
struct Held {
    id: u64,
    what: For,
    /// Set to call it off.
    off: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    /// The last turn asked for.
    asked: u64,
    held: Vec<Held>,
    /// When the newest preview was asked for: those before it are wanted no more.
    preview: u64,
    /// Artworks opening to be painted on, not shown yet: each one's id, and whether it was left.
    opening: Vec<(u64, Arc<AtomicBool>)>,
}

/// The turns (see the module's note): the app's, or a test's own.
#[derive(Default)]
pub(crate) struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

/// The app's turns. A test's own on its thread if it set some ([`use_on_this_thread`]), else ones no
/// other canvas takes: tests run side by side.
pub(crate) fn turns() -> Arc<Turns> {
    #[cfg(test)]
    return OWN.with(|own| own.borrow().clone()).unwrap_or_default();
    #[cfg(not(test))]
    {
        static TURNS: std::sync::LazyLock<Arc<Turns>> = std::sync::LazyLock::new(Arc::default);
        Arc::clone(&TURNS)
    }
}

#[cfg(test)]
thread_local! {
    static OWN: std::cell::RefCell<Option<Arc<Turns>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// An artwork left while its canvas is made on this thread has it made to the end, as it was: for a
    /// test of what that held.
    pub(crate) static LEFT_GOES_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn use_on_this_thread(turns: Option<Arc<Turns>>) {
    OWN.with(|own| *own.borrow_mut() = turns);
}

/// The turn of a canvas that isn't shown: the next one's as this is dropped, after the canvas.
pub(crate) struct Turn {
    turns: Arc<Turns>,
    id: u64,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turns.state().held.retain(|h| h.id != self.id);
        self.turns.changed.notify_all();
    }
}

/// An artwork opening to be painted on: what isn't shown waits until this is dropped, as it shows.
pub(crate) struct Opening {
    turns: Arc<Turns>,
    id: u64,
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.turns.state().opening.retain(|(id, _)| *id != self.id);
        self.turns.changed.notify_all();
    }
}

/// For the tests of what takes them.
#[cfg(test)]
impl Turns {
    pub(crate) fn asked(&self) -> u64 {
        self.state().asked
    }

    pub(crate) fn held(&self) -> usize {
        self.state().held.len()
    }

    pub(crate) fn openings(&self) -> usize {
        self.state().opening.len()
    }
}

impl Turns {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for the turn of a canvas made for `what`, `off` set from then on if it is called off;
    /// none if it already is, `stop` says it is wanted no more (a Cancel), or, for a plugin's folder,
    /// something else goes on. Never called with the canvas's lock held.
    pub(crate) fn take(self: &Arc<Self>, what: For, off: &Arc<AtomicBool>, stop: &dyn Fn() -> bool) -> Option<Turn> {
        let began = Instant::now();
        let most = if what.is_preview() { PREVIEW_WAITS_MOST } else { WAITS_MOST };
        let mut state = self.state();
        state.asked += 1;
        let id = state.asked;
        if let For::Preview(asked) = what {
            if state.preview > asked {
                return None;
            }
            state.preview = asked;
            for held in state.held.iter().filter(|h| h.what.is_preview()) {
                held.off.store(true, Ordering::Release);
            }
            // (those waiting hear that theirs is wanted no more)
            self.changed.notify_all();
        }
        loop {
            if off.load(Ordering::Acquire) || stop() || matches!(what, For::Preview(asked) if state.preview != asked) {
                return None;
            }
            let free = state.held.is_empty() && state.opening.is_empty();
            if !free && what == For::Folder {
                return None;
            }
            let waited = began.elapsed();
            if free || waited >= most {
                if !free {
                    log::warn!(
                        "a canvas for {what:?} made beside {} others not shown and {} artworks opening, after {} ms",
                        state.held.len(),
                        state.opening.len(),
                        waited.as_millis()
                    );
                }
                state.held.push(Held { id, what, off: Arc::clone(off) });
                return Some(Turn { turns: Arc::clone(self), id });
            }
            state = self.changed.wait_timeout(state, SLICE).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// An artwork opens to be painted on, its canvas about to be made: what gives way is called off,
    /// and waited for, as is an artwork left before it showed, [`OPENING_WAITS_MOST`] at most. `left` is
    /// set once this one is left. Whether anything was waited for.
    pub(crate) fn opening(self: &Arc<Self>, left: &Arc<AtomicBool>) -> (Opening, bool) {
        let began = Instant::now();
        let mut state = self.state();
        state.asked += 1;
        let id = state.asked;
        let lets_go = |state: &State| {
            let gone = |(at, left): &(u64, Arc<AtomicBool>)| *at != id && left.load(Ordering::Acquire);
            state.held.iter().any(|h| h.what.gives_way()) || state.opening.iter().any(gone)
        };
        state.opening.push((id, Arc::clone(left)));
        // (and the previews still waiting)
        state.preview = asked_now();
        let any = lets_go(&state);
        for held in state.held.iter().filter(|h| h.what.gives_way()) {
            held.off.store(true, Ordering::Release);
        }
        self.changed.notify_all();
        while lets_go(&state) && began.elapsed() < OPENING_WAITS_MOST {
            state = self.changed.wait_timeout(state, SLICE).unwrap_or_else(PoisonError::into_inner).0;
        }
        drop(state);
        if any {
            log::info!(
                "an artwork opens: the canvases wanted no more let go of first, in {} ms",
                began.elapsed().as_millis()
            );
        }
        (Opening { turns: Arc::clone(self), id }, any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag() -> Arc<AtomicBool> {
        Arc::default()
    }

    fn set(off: &AtomicBool) -> bool {
        off.load(Ordering::Acquire)
    }

    /// Exports take turns, each once the one before has gone; the newest preview is the one made, those
    /// before it called off, working or waiting; a Cancel ends a wait.
    #[test]
    fn a_canvas_not_shown_waits_for_the_one_before_it() {
        let turns = Arc::new(Turns::default());
        let never = || false;
        let (a, b) = (flag(), flag());
        let first = turns.take(For::Export, &a, &never).unwrap();
        let (order, second) = (Arc::new(Mutex::new(Vec::new())), Arc::clone(&turns));
        let heard = Arc::clone(&order);
        let waits = std::thread::spawn(move || {
            let turn = second.take(For::Export, &b, &|| false);
            heard.lock().unwrap().push("second");
            drop(turn);
        });
        std::thread::sleep(Duration::from_millis(80));
        order.lock().unwrap().push("first gone");
        drop(first);
        waits.join().unwrap();
        assert_eq!(*order.lock().unwrap(), ["first gone", "second"]);
        assert!(!set(&a), "an export is never called off by another");

        // a preview at work, one waiting, then a third: the first two wanted no more
        let offs = [flag(), flag(), flag()];
        let working = turns.take(For::Preview(asked_now()), &offs[0], &never).unwrap();
        let (off, at) = (Arc::clone(&offs[1]), Arc::clone(&turns));
        let waiting = std::thread::spawn(move || at.take(For::Preview(asked_now()), &off, &|| false).is_none());
        while turns.state().asked < 4 {
            std::thread::yield_now();
        }
        assert!(set(&offs[0]), "the one at work called off by the next");
        let (off, at) = (Arc::clone(&offs[2]), Arc::clone(&turns));
        let newest = std::thread::spawn(move || at.take(For::Preview(asked_now()), &off, &|| false).is_some());
        assert!(waiting.join().unwrap(), "the one waiting called off by the one after");
        drop(working);
        assert!(newest.join().unwrap());
        assert!(!set(&offs[2]) && turns.state().held.is_empty());

        // one asked for before another, its artwork read only after the other has its turn: it is the
        // one wanted no more, and the other goes on
        let (slow, quick) = (asked_now(), asked_now());
        let (a, b) = (flag(), flag());
        let shown = turns.take(For::Preview(quick), &b, &never).unwrap();
        assert!(turns.take(For::Preview(slow), &a, &never).is_none());
        assert!(!set(&b), "the newest goes on");
        drop(shown);

        // a Cancel while it waits
        let held = turns.take(For::Export, &flag(), &never).unwrap();
        let began = Instant::now();
        assert!(turns.take(For::Export, &flag(), &|| began.elapsed() > Duration::from_millis(50)).is_none());
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(held);
    }

    /// An artwork opening calls off a preview and a folder's package, and waits for them to go; an export
    /// it leaves alone, and one asked for meanwhile waits until the artwork shows. A folder's package is
    /// for another time while anything else goes on.
    #[test]
    fn an_artwork_opening_goes_before_what_is_not_shown() {
        let turns = Arc::new(Turns::default());
        let never = || false;
        for (what, gives_way) in [(For::Preview(asked_now()), true), (For::Folder, true), (For::Export, false)] {
            let off = flag();
            let turn = turns.take(what, &off, &never).unwrap();
            let gone = Arc::clone(&off);
            // (as its canvas goes once it hears)
            let lets_go = std::thread::spawn(move || {
                while !set(&gone) && turn.turns.openings() == 0 {
                    std::thread::yield_now();
                }
                std::thread::sleep(Duration::from_millis(40));
                drop(turn);
            });
            let (opening, any) = turns.opening(&flag());
            assert_eq!((any, set(&off)), (gives_way, gives_way), "{what:?}");
            if gives_way {
                assert!(turns.state().held.is_empty(), "{what:?}: waited for");
            }
            lets_go.join().unwrap();
            assert!(turns.take(For::Folder, &flag(), &never).is_none(), "not while one opens");
            let (at, off) = (Arc::clone(&turns), flag());
            let export = std::thread::spawn(move || {
                let turn = at.take(For::Export, &off, &|| false);
                (turn.is_some(), at.openings())
            });
            std::thread::sleep(Duration::from_millis(60));
            drop(opening);
            assert_eq!(export.join().unwrap(), (true, 0), "made once the artwork shows");
        }
        // an artwork left while it opened is waited for by the next, one still wanted isn't
        let left = flag();
        let (first, _) = turns.opening(&left);
        let (second, waited) = turns.opening(&flag());
        assert!(!waited, "the first still wanted");
        drop(second);
        left.store(true, Ordering::Release);
        let goes = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            drop(first);
        });
        let (third, waited) = turns.opening(&flag());
        assert!(waited && turns.openings() == 1, "gone before the next goes on");
        goes.join().unwrap();
        drop(third);
        let held = turns.take(For::Export, &flag(), &never).unwrap();
        assert!(turns.take(For::Folder, &flag(), &never).is_none(), "not beside an export");
        drop(held);
        assert!(turns.take(For::Folder, &flag(), &never).is_some());
    }
}
