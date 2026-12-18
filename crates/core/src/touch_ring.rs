//! The touches' ring: the last [`KEPT`] presses and lifts on the canvas (which pointer, what kind,
//! its pressure, where, how late after its event the touches took it, and as it lifts what it did:
//! a stroke, a gesture, the hand's touch left alone, a menu, nothing), kept in a ring of fixed size
//! and written into the log only when lag or a freeze wants explaining: with a slow frame's line, a
//! call that waited long for the canvas, a stroke that lagged (see `stroke_lag.rs`), the app's
//! thread kept from its input, a gesture of more than one finger that did nothing, and a crash.
//! Each is written once; a write comes at most once each [`WRITE_EVERY`] and says at most
//! [`WRITE_MOST`] of them (a crash's says the last ones, written before or not), so the log's size
//! stays bounded however laggy the drawing (see the test of a half hour's). Besides, a press that
//! started nothing (a tap that hit no tool) says so in a short line of its own, at most once each
//! [`NOTHING_EVERY`], with how many more since.
//!
//! Noting a press or a lift costs a lock held for a copy of a few dozen bytes: nothing is allocated
//! and nothing written then; moves aren't noted.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use crate::touch::mail::Input;
use crate::{PenSample, PointerKind, TouchCommand};

/// How many presses and lifts the ring keeps.
pub(crate) const KEPT: usize = 200;

/// The least time between two writes of the ring (but a crash's).
pub(crate) const WRITE_EVERY: Duration = Duration::from_secs(60);

/// The most entries a write says (the newest).
pub(crate) const WRITE_MOST: usize = 30;

/// The least time between two lines of presses that started nothing.
pub(crate) const NOTHING_EVERY: Duration = Duration::from_secs(10);

/// The most pointers followed at once.
const POINTERS_MOST: usize = 10;

/// Places are said to this many window pixels.
const PLACE_STEP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Down,
    Up,
    /// The system took the pointer back (a palm).
    TakenBack,
    /// The system called all the touches off.
    CalledOff,
    /// Its lift never came (the platform's pointers no longer have it).
    Lost,
}

/// One press or lift, as kept.
#[derive(Clone, Copy, Debug)]
struct Entry {
    at: Instant,
    what: What,
    id: u64,
    kind: Option<PointerKind>,
    pressure: f32,
    /// Where, window pixels.
    place: (f32, f32),
    /// How long after its event the touches took it (ms; not a number: not known).
    late: f32,
    /// For a lift: how long it was down, and what it did.
    held: Duration,
    did: &'static str,
}

/// A press: from the first pointer landing with none down to the last lifting.
#[derive(Clone, Copy, Debug)]
struct Press {
    since: Instant,
    kind: PointerKind,
    place: (f32, f32),
    late: f32,
    /// The most pointers down at once.
    pointers: u8,
    /// What it did, as far as told (none yet: nothing); what the last to lift was doing.
    did: Option<&'static str>,
    last: &'static str,
}

/// The ring (see the module's notes).
pub(crate) struct Ring {
    entries: [Option<Entry>; KEPT],
    noted: u64,
    written: u64,
    /// The pointers down: each one's id, kind and when it landed.
    down: [Option<(u64, PointerKind, Instant)>; POINTERS_MOST],
    press: Option<Press>,
    last_write: Option<Instant>,
    nothing_told: Option<Instant>,
    /// Presses that started nothing since the last line of them said them.
    nothing_unsaid: u32,
}

/// An input as the ring notes it, read before the touches take it (what a lifting pointer is
/// doing: see [`crate::CanvasSession::doing`]).
pub(crate) enum Seen {
    Down { id: u64, kind: PointerKind, sample: PenSample, late: f32 },
    Up { id: u64, sample: Option<PenSample>, doing: (&'static str, bool) },
    TakenBack { id: u64, doing: (&'static str, bool) },
    CalledOff,
    Pointers(Vec<u64>),
}

impl Seen {
    /// `input` as the ring notes it (none for moves and the rest), `doing` saying what a pointer is
    /// doing as it lifts.
    pub(crate) fn of(input: &Input, doing: impl Fn(u64) -> (&'static str, bool)) -> Option<Seen> {
        Some(match input {
            Input::Down(id, kind, samples) => {
                let sample = *samples.last()?;
                let late = crate::stroke_lag::event_clock_ms()
                    .and_then(|now| crate::stroke_lag::event_late(now, sample.time_ms))
                    .unwrap_or(f32::NAN);
                Seen::Down { id: *id, kind: *kind, sample, late }
            }
            Input::Up(id, samples) => Seen::Up { id: *id, sample: samples.last().copied(), doing: doing(*id) },
            Input::CancelOne(id) => Seen::TakenBack { id: *id, doing: doing(*id) },
            Input::Cancel => Seen::CalledOff,
            Input::Pointers(ids) => Seen::Pointers(ids.clone()),
            Input::Moves(_) | Input::Move(..) | Input::Tick(_) | Input::Told(_) => return None,
        })
    }
}

/// What noting an input asks to be logged: a line for a press that started nothing, and whether
/// the ring is to be written (a gesture that did nothing).
#[derive(Default)]
pub(crate) struct Noted {
    pub(crate) nothing: Option<String>,
    pub(crate) write: bool,
}

impl Default for Ring {
    fn default() -> Ring {
        Ring::new()
    }
}

impl Ring {
    pub(crate) const fn new() -> Ring {
        Ring {
            entries: [None; KEPT],
            noted: 0,
            written: 0,
            down: [None; POINTERS_MOST],
            press: None,
            last_write: None,
            nothing_told: None,
            nothing_unsaid: 0,
        }
    }

    fn push(&mut self, e: Entry) {
        let at = usize::try_from(self.noted % KEPT as u64).unwrap_or(0);
        if let Some(slot) = self.entries.get_mut(at) {
            *slot = Some(e);
        }
        self.noted += 1;
    }

    fn pointers_down(&self) -> usize {
        self.down.iter().flatten().count()
    }

    /// Lets go of pointer `id`: its kind and when it landed, if it was down.
    fn let_go(&mut self, id: u64) -> Option<(PointerKind, Instant)> {
        let slot = self.down.iter_mut().find(|d| d.is_some_and(|(i, _, _)| i == id))?;
        slot.take().map(|(_, kind, since)| (kind, since))
    }

    /// Notes `seen` at `now`, the touches having asked `gesture` of the app with it (a command the
    /// actions trail names, if any): what is to be logged.
    pub(crate) fn note(&mut self, now: Instant, seen: Option<Seen>, gesture: Option<&'static str>) -> Noted {
        let Some(seen) = seen else {
            self.did(gesture);
            return Noted::default();
        };
        let blank = |what, id, kind, at: Instant| Entry {
            at,
            what,
            id,
            kind,
            pressure: 0.0,
            place: (f32::NAN, f32::NAN),
            late: f32::NAN,
            held: Duration::ZERO,
            did: "",
        };
        match seen {
            Seen::Down { id, kind, sample, late } => {
                // (a pointer still held under its number lost its lift)
                let _ = self.let_go(id);
                if self.pointers_down() == 0 {
                    self.press = Some(Press {
                        since: now,
                        kind,
                        place: (sample.x, sample.y),
                        late,
                        pointers: 0,
                        did: None,
                        last: "",
                    });
                }
                if let Some(slot) = self.down.iter_mut().find(|d| d.is_none()) {
                    *slot = Some((id, kind, now));
                }
                let n = u8::try_from(self.pointers_down()).unwrap_or(u8::MAX);
                if let Some(press) = self.press.as_mut() {
                    press.pointers = press.pointers.max(n);
                }
                self.push(Entry {
                    pressure: sample.pressure,
                    place: (sample.x, sample.y),
                    late,
                    ..blank(What::Down, id, Some(kind), now)
                });
            }
            Seen::Up { id, sample, doing } => {
                let did = gesture.unwrap_or(doing.0);
                self.lifted(now, id, What::Up, did, doing.1 || gesture.is_some(), sample);
            }
            Seen::TakenBack { id, doing } => self.lifted(now, id, What::TakenBack, doing.0, true, None),
            Seen::CalledOff => {
                self.down = [None; POINTERS_MOST];
                if let Some(press) = self.press.as_mut() {
                    press.did.get_or_insert("called off by the system");
                }
                self.push(blank(What::CalledOff, 0, None, now));
            }
            Seen::Pointers(ids) => {
                let lost: Vec<u64> =
                    self.down.iter().flatten().map(|(id, _, _)| *id).filter(|id| !ids.contains(id)).collect();
                for id in lost {
                    self.lifted(now, id, What::Lost, "", false, None);
                }
            }
        }
        self.did(gesture);
        if self.pointers_down() > 0 {
            return Noted::default();
        }
        let Some(press) = self.press.take() else { return Noted::default() };
        if press.did.is_some() {
            return Noted::default();
        }
        self.nothing_unsaid += 1;
        let due = self.nothing_told.is_none_or(|told| now.saturating_duration_since(told) >= NOTHING_EVERY);
        let nothing = due.then(|| {
            self.nothing_told = Some(now);
            let more = std::mem::take(&mut self.nothing_unsaid).saturating_sub(1);
            nothing_line(&press, now, more)
        });
        Noted { nothing, write: press.pointers >= 2 }
    }

    /// The press under way did `gesture` (a command the touches asked of the app), if any.
    fn did(&mut self, gesture: Option<&'static str>) {
        if let (Some(g), Some(press)) = (gesture, self.press.as_mut()) {
            press.did.get_or_insert(g);
        }
    }

    /// Pointer `id` lifted (`what` says how) at `now` doing `did` (`something`: anything), last at
    /// `sample`.
    fn lifted(
        &mut self,
        now: Instant,
        id: u64,
        what: What,
        did: &'static str,
        something: bool,
        sample: Option<PenSample>,
    ) {
        let (kind, held) = match self.let_go(id) {
            Some((kind, since)) => (Some(kind), now.saturating_duration_since(since)),
            None => (None, Duration::ZERO),
        };
        if let Some(press) = self.press.as_mut() {
            if something {
                press.did.get_or_insert(did);
            }
            press.last = did;
            if what == What::TakenBack {
                press.did.get_or_insert("taken back by the system");
            }
        }
        self.push(Entry {
            at: now,
            what,
            id,
            kind,
            pressure: sample.map_or(0.0, |s| s.pressure),
            place: sample.map_or((f32::NAN, f32::NAN), |s| (s.x, s.y)),
            late: f32::NAN,
            held,
            did,
        });
    }

    /// What the log says of the ring at `now` (`why`: what for), if anything is to be said: the
    /// entries not yet written (the newest [`WRITE_MOST`]), unless one was written within
    /// [`WRITE_EVERY`]; or, `recent` (a crash), the newest whether written or not. Marked written.
    pub(crate) fn said(&mut self, now: Instant, why: &str, recent: bool) -> Option<String> {
        if !recent && self.last_write.is_some_and(|w| now.saturating_duration_since(w) < WRITE_EVERY) {
            return None;
        }
        let oldest = self.noted.saturating_sub(KEPT as u64);
        let from = if recent { oldest } else { self.written.max(oldest) };
        let shown = self.noted.saturating_sub(WRITE_MOST as u64).max(from);
        if shown >= self.noted {
            return None;
        }
        let left_out = shown - from;
        let entries: Vec<Entry> = (shown..self.noted)
            .filter_map(|i| usize::try_from(i % KEPT as u64).ok())
            .filter_map(|i| self.entries.get(i).copied().flatten())
            .collect();
        self.written = self.noted;
        self.last_write = Some(now);
        let n = entries.len();
        let older = if left_out > 0 { format!(", {left_out} before them left out") } else { String::new() };
        let mut out = format!("the last {n} touches ({} in this run so far{older}), oldest first, {why}:", self.noted);
        for e in &entries {
            let ago = now.saturating_duration_since(e.at).as_secs_f32();
            let _ = write!(out, "\n    -{ago:.1} s  ");
            tell(e, &mut out);
        }
        Some(out)
    }
}

/// A pointer's kind, as the log says it.
fn kind_said(kind: Option<PointerKind>) -> &'static str {
    match kind {
        Some(PointerKind::Finger) => "finger",
        Some(PointerKind::Stylus) => "pen",
        Some(PointerKind::StylusEraser) => "pen's eraser",
        Some(PointerKind::Mouse) => "mouse",
        None => "pointer",
    }
}

/// `place` as the log says it: " at x,y px" (to [`PLACE_STEP`]), nothing where it isn't known.
fn place_said(place: (f32, f32)) -> String {
    if !(place.0.is_finite() && place.1.is_finite()) {
        return String::new();
    }
    let step = |v: f32| (v / PLACE_STEP).round() as i64 * PLACE_STEP as i64;
    format!(" at {},{} px", step(place.0), step(place.1))
}

/// How late after its event a touch was taken, as the log says it: nothing where it isn't known.
fn late_said(late: f32) -> String {
    if late.is_finite() { format!(", taken {late:.1} ms after its event") } else { String::new() }
}

/// What entry `e` says.
fn tell(e: &Entry, out: &mut String) {
    let kind = kind_said(e.kind);
    let place = place_said(e.place);
    let held = e.held.as_millis();
    let _ = match e.what {
        What::Down => {
            let pressure = if matches!(e.kind, Some(PointerKind::Stylus | PointerKind::StylusEraser)) {
                format!(", pressure {:.2}", e.pressure)
            } else {
                String::new()
            };
            write!(out, "down #{} {kind}{pressure}{place}{}", e.id, late_said(e.late))
        }
        What::Up => write!(out, "up #{} {kind}{place} after {held} ms: {}", e.id, e.did),
        What::TakenBack => write!(out, "taken back by the system #{} {kind} after {held} ms (a palm): {}", e.id, e.did),
        What::CalledOff => write!(out, "all called off by the system"),
        What::Lost => write!(out, "#{} {kind}'s lift never came, after {held} ms", e.id),
    };
}

/// The line of a press that started nothing, at `now`, with `more` such since the last line.
fn nothing_line(press: &Press, now: Instant, more: u32) -> String {
    let held = now.saturating_duration_since(press.since).as_millis();
    let pointers = if press.pointers > 1 { format!(", {} pointers", press.pointers) } else { String::new() };
    let more = if more > 0 { format!(" ({more} more since the last such line)") } else { String::new() };
    let last = if press.last.is_empty() { String::new() } else { format!(" ({})", press.last) };
    format!(
        "a press started nothing: a {}{} for {held} ms{pointers}{}{last}{more}",
        kind_said(Some(press.kind)),
        place_said(press.place),
        late_said(press.late)
    )
}

/// The app's ring.
static RING: Mutex<Ring> = Mutex::new(Ring::new());

fn ring() -> MutexGuard<'static, Ring> {
    RING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A write the ring was asked for where it couldn't be written then (the canvas held), and why.
static WANTED: AtomicBool = AtomicBool::new(false);
static WANTED_WHY: Mutex<&'static str> = Mutex::new("");

/// The touches took `seen` (as read before they took it), asking `out` of the app: noted; a line
/// for a press that started nothing, and the ring after a gesture that did nothing; and a write
/// asked for before, now nothing holds the canvas here.
pub(crate) fn took(seen: Option<Seen>, out: &[TouchCommand]) {
    let gesture = out.iter().find_map(crate::trail::gesture_of);
    if seen.is_some() || gesture.is_some() {
        let noted = ring().note(Instant::now(), seen, gesture);
        if let Some(line) = noted.nothing {
            #[cfg(test)]
            TOLD.lock().unwrap_or_else(PoisonError::into_inner).push(line.clone());
            log::info!(target: "touches", "{line}");
        }
        if noted.write {
            write("after a gesture that did nothing");
        }
    }
    write_wanted();
}

/// Asks for the ring to be written (`why`: what for) once nothing holds the canvas (see
/// [`write_wanted`]).
pub(crate) fn want(why: &'static str) {
    *WANTED_WHY.lock().unwrap_or_else(PoisonError::into_inner) = why;
    WANTED.store(true, Ordering::Release);
}

/// Writes the ring if a write was asked for (see [`want`]).
pub(crate) fn write_wanted() {
    if WANTED.swap(false, Ordering::AcqRel) {
        let why = *WANTED_WHY.lock().unwrap_or_else(PoisonError::into_inner);
        write(why);
    }
}

/// Writes the entries not yet written into the log (`why`: what for), unless the ring was written
/// lately (see [`WRITE_EVERY`]); never waits for the ring.
pub(crate) fn write(why: &str) {
    write_with(why, false);
}

/// Writes the newest entries into the log as the app crashes, written before or not.
pub(crate) fn write_recent(why: &str) {
    write_with(why, true);
}

fn write_with(why: &str, recent: bool) {
    let mut kept = match RING.try_lock() {
        Ok(kept) => kept,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let text = kept.said(Instant::now(), why, recent);
    drop(kept);
    if let Some(text) = text {
        #[cfg(test)]
        TOLD.lock().unwrap_or_else(PoisonError::into_inner).push(text.clone());
        log::info!(target: "touches", "{text}");
    }
}

/// What the ring wrote into the log, for the tests to read.
#[cfg(test)]
pub(crate) static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    fn sample(x: f32, y: f32, pressure: f32) -> PenSample {
        PenSample { x, y, pressure, tilt: 0.0, orientation: 0.0, time_ms: 0.0, roll: 0.0 }
    }

    fn down(id: u64, kind: PointerKind, x: f32, late: f32) -> Option<Seen> {
        Some(Seen::Down { id, kind, sample: sample(x, 800.0, 0.42), late })
    }

    fn up(id: u64, x: f32, doing: (&'static str, bool)) -> Option<Seen> {
        Some(Seen::Up { id, sample: Some(sample(x, 820.0, 0.1)), doing })
    }

    /// Each press and lift is kept with what it was (the pointer, its kind and pressure, where, how
    /// late after its event the touches took it) and, lifting, what it did; written once, oldest
    /// first, with how long before each was.
    #[test]
    fn the_ring_says_each_press_and_lift() {
        let t0 = Instant::now();
        let mut ring = Ring::new();
        assert!(ring.note(t0, down(3, PointerKind::Stylus, 1203.0, 3.13), None).nothing.is_none());
        assert!(ring.note(at(t0, 300), up(3, 1296.0, ("a stroke", true)), None).nothing.is_none());
        // a finger resting meanwhile, the hand's, taken back by the system
        ring.note(at(t0, 400), down(4, PointerKind::Finger, 100.0, f32::NAN), None);
        ring.note(at(t0, 800), Some(Seen::TakenBack { id: 4, doing: ("the hand's, left alone", true) }), None);
        // two fingers tapped: an undo
        ring.note(at(t0, 1000), down(5, PointerKind::Finger, 500.0, 2.0), None);
        ring.note(at(t0, 1010), down(6, PointerKind::Finger, 700.0, 2.0), None);
        ring.note(at(t0, 1090), up(5, 500.0, ("a gesture", true)), Some("undo"));
        ring.note(at(t0, 1100), up(6, 700.0, ("a gesture", true)), None);
        ring.note(at(t0, 1200), Some(Seen::CalledOff), None);
        let said = ring.said(at(t0, 2000), "with a slow frame", false).unwrap();
        assert_eq!(
            said,
            "the last 9 touches (9 in this run so far), oldest first, with a slow frame:\n    -2.0 s  down #3 pen, \
             pressure 0.42 at 1200,800 px, taken 3.1 ms after its event\n    -1.7 s  up #3 pen at 1300,820 px after \
             300 ms: a stroke\n    -1.6 s  down #4 finger at 100,800 px\n    -1.2 s  taken back by the system #4 \
             finger after 400 ms (a palm): the hand's, left alone\n    -1.0 s  down #5 finger at 500,800 px, taken \
             2.0 ms after its event\n    -1.0 s  down #6 finger at 700,800 px, taken 2.0 ms after its event\n    \
             -0.9 s  up #5 finger at 500,820 px after 90 ms: undo\n    -0.9 s  up #6 finger at 700,820 px after 90 \
             ms: a gesture\n    -0.8 s  all called off by the system"
        );
        // written once
        assert!(ring.said(at(t0, 200_000), "again", false).is_none());
        // a crash says the newest, written or not
        assert!(ring.said(at(t0, 200_000), "as the app crashed", true).unwrap().starts_with("the last 9 touches"));
    }

    /// A press that did nothing says so in a line of its own (at most once each
    /// [`NOTHING_EVERY`], with how many more since), and wants the ring written only where it was a
    /// gesture of more than one finger; one that drew, or made a gesture, says nothing.
    #[test]
    fn a_press_that_started_nothing_says_so() {
        let t0 = Instant::now();
        let mut ring = Ring::new();
        ring.note(t0, down(1, PointerKind::Finger, 400.0, 2.5), None);
        let noted = ring.note(at(t0, 90), up(1, 400.0, ("nothing (the touches idle)", false)), None);
        assert_eq!(
            noted.nothing.as_deref(),
            Some(
                "a press started nothing: a finger at 400,800 px for 90 ms, taken 2.5 ms after its event (nothing (the \
                 touches idle))"
            )
        );
        assert!(!noted.write);
        // two more soon after: counted, not said
        for k in 1..=2 {
            ring.note(at(t0, 1000 * k), down(1, PointerKind::Finger, 400.0, 2.5), None);
            assert!(ring.note(at(t0, 1000 * k + 50), up(1, 400.0, ("nothing", false)), None).nothing.is_none());
        }
        // a pen's stroke, a tap that opened the quick menu: nothing said
        ring.note(at(t0, 4000), down(2, PointerKind::Stylus, 400.0, 1.0), None);
        assert!(ring.note(at(t0, 4100), up(2, 400.0, ("a stroke", true)), None).nothing.is_none());
        ring.note(at(t0, 5000), down(2, PointerKind::Finger, 400.0, 1.0), Some("the quick menu"));
        assert!(ring.note(at(t0, 5100), up(2, 400.0, ("nothing", false)), None).nothing.is_none());
        // two fingers tapped past the wait, doing nothing: said with the two before, and the ring
        // wanted
        ring.note(at(t0, 11_000), down(7, PointerKind::Finger, 400.0, 1.0), None);
        ring.note(at(t0, 11_010), down(8, PointerKind::Finger, 600.0, 1.0), None);
        assert!(ring.note(at(t0, 11_080), up(7, 400.0, ("nothing", false)), None).nothing.is_none());
        let noted = ring.note(at(t0, 11_090), up(8, 600.0, ("nothing", false)), None);
        assert_eq!(
            noted.nothing.as_deref(),
            Some(
                "a press started nothing: a finger at 400,800 px for 90 ms, 2 pointers, taken 1.0 ms after its event \
                 (nothing) (2 more since the last such line)"
            )
        );
        assert!(noted.write);
    }

    /// A pointer whose lift never came (the platform's pointers no longer list it, or another
    /// lands under its number) is let go, so the press ends.
    #[test]
    fn a_lift_that_never_came_ends_the_press() {
        let t0 = Instant::now();
        let mut ring = Ring::new();
        ring.note(t0, down(1, PointerKind::Finger, 0.0, 1.0), None);
        ring.note(at(t0, 10), down(2, PointerKind::Finger, 0.0, 1.0), None);
        let noted = ring.note(at(t0, 2000), Some(Seen::Pointers(vec![])), None);
        assert!(noted.nothing.is_some() && noted.write);
        let said = ring.said(at(t0, 2000), "now", false).unwrap();
        assert!(said.ends_with("#2 finger's lift never came, after 1990 ms"), "{said}");
        // landing again under a number held
        ring.note(at(t0, 3000), down(1, PointerKind::Stylus, 0.0, 1.0), None);
        ring.note(at(t0, 3100), down(1, PointerKind::Stylus, 0.0, 1.0), None);
        assert_eq!(ring.pointers_down(), 1);
    }

    /// The ring writes at most [`WRITE_MOST`] entries, at most once each [`WRITE_EVERY`] (a crash's
    /// whenever), and keeps the last [`KEPT`].
    #[test]
    fn writes_are_few_and_short() {
        let t0 = Instant::now();
        let mut ring = Ring::new();
        for k in 0..500u64 {
            ring.note(at(t0, k * 10), down(1, PointerKind::Stylus, 0.0, 1.0), None);
            ring.note(at(t0, k * 10 + 5), up(1, 0.0, ("a stroke", true)), None);
        }
        let said = ring.said(at(t0, 6000), "after a stroke that lagged", false).unwrap();
        assert!(said.starts_with("the last 30 touches (1000 in this run so far, 170 before them left out)"), "{said}");
        assert_eq!(said.lines().count(), 1 + WRITE_MOST);
        ring.note(at(t0, 7000), down(1, PointerKind::Stylus, 0.0, 1.0), None);
        assert!(ring.said(at(t0, 7000), "again", false).is_none(), "within a minute");
        assert!(ring.said(at(t0, 7000), "as the app crashed", true).is_some());
        ring.note(at(t0, 8000), down(1, PointerKind::Stylus, 0.0, 1.0), None);
        let later = ring.said(at(t0, 7000) + WRITE_EVERY, "again", false).unwrap();
        assert!(later.starts_with("the last 1 touches (1002 in this run so far)"), "{later}");
    }

    /// The log's size over half an hour of drawing as laggy as can be: a stroke every 1.5 s, every
    /// one lagged (the ring asked for each time), and a tap that started nothing every 4 s. What
    /// the ring and its lines add stays under 100 KB (the log keeps 640 KB of a run's).
    #[test]
    fn half_an_hour_of_laggy_drawing_adds_little_to_the_log() {
        let t0 = Instant::now();
        let mut ring = Ring::new();
        let mut bytes = 0usize;
        let (mut lines, mut writes) = (0, 0);
        let mut ms = 0u64;
        while ms < 30 * 60 * 1000 {
            ring.note(at(t0, ms), down(1, PointerKind::Stylus, 1200.0, 3.0), None);
            ring.note(at(t0, ms + 600), up(1, 1500.0, ("a stroke", true)), None);
            if let Some(text) = ring.said(at(t0, ms + 600), "after a stroke that lagged", false) {
                bytes += text.len();
                writes += 1;
            }
            if ms % 4000 < 1500 {
                ring.note(at(t0, ms + 900), down(2, PointerKind::Finger, 300.0, 2.0), None);
                let noted = ring.note(at(t0, ms + 980), up(2, 300.0, ("nothing", false)), None);
                if let Some(line) = noted.nothing {
                    bytes += line.len();
                    lines += 1;
                }
            }
            ms += 1500;
        }
        println!("half an hour: {writes} writes of the ring, {lines} lines of presses that did nothing, {bytes} bytes");
        assert!(bytes < 100 << 10, "{bytes} bytes");
    }

    /// Noting a press and a lift costs well under a microsecond each, through the ring's lock as
    /// the touches take them (the event clock read for the press): the fastest of five runs counts.
    #[test]
    fn noting_a_press_and_a_lift_costs_well_under_a_microsecond() {
        const PRESSES: usize = 20_000;
        let ring = Mutex::new(Ring::new());
        let mut fastest = f64::MAX;
        for _ in 0..5 {
            let began = Instant::now();
            for _ in 0..PRESSES {
                let input = Input::Down(1, PointerKind::Stylus, vec![sample(10.0, 10.0, 0.5)]);
                let seen = Seen::of(&input, |_| ("a stroke", true));
                ring.lock().unwrap().note(Instant::now(), seen, None);
                let input = Input::Up(1, Vec::new());
                let seen = Seen::of(&input, |_| ("a stroke", true));
                ring.lock().unwrap().note(Instant::now(), seen, None);
            }
            fastest = fastest.min(began.elapsed().as_secs_f64() * 1e6 / (2 * PRESSES) as f64);
        }
        println!("noting a press or a lift: {fastest:.3} µs (the fastest of 5 runs; the inputs made too)");
        assert!(fastest < 1.0, "{fastest:.3} µs");
    }
}
