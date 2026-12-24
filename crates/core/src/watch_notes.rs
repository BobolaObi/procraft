//! What the log says of the device and the app around the painting, each only as it changes, so a
//! long session's log stays short: the platforms tell the core a state by its kind (the thermal
//! state, battery saver, an input device, the display, the window, the settings changed from their
//! defaults) and the line goes in only when it differs from the last told of that kind, at most
//! once each [`STATE_EVERY`] a kind (changes meanwhile counted, the latest told with the next line
//! or as the log is shared); and the app's own thread kept from answering a while (see
//! [`log_main_thread_wait`]), with what was last done; and a plugin slow to start or to answer a
//! hook.
//!
//! See `docs/logging.md` for every kind of line the log holds.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use crate::held::CanvasWait;

/// The least time between two lines of one kind of state.
pub(crate) const STATE_EVERY: Duration = Duration::from_secs(2);

/// The most kinds of state kept (an input device each is one): past it, the oldest go.
const KINDS_MOST: usize = 64;

/// The states told, by kind: the last told and when, and the latest held back since.
#[derive(Default)]
pub(crate) struct States {
    kinds: HashMap<String, State>,
}

struct State {
    told: String,
    at: Instant,
    held: Option<String>,
    changes: u32,
}

impl States {
    /// The line telling state `kind` as `value` at `now`, if it differs from the last told and
    /// none of its kind was told in the last [`STATE_EVERY`]; else it waits (see [`States::due`]).
    pub(crate) fn tell(&mut self, kind: &str, value: &str, now: Instant) -> Option<String> {
        let Some(state) = self.kinds.get_mut(kind) else {
            if self.kinds.len() >= KINDS_MOST
                && let Some(oldest) = self.kinds.iter().min_by_key(|(_, s)| s.at).map(|(k, _)| k.clone())
            {
                self.kinds.remove(&oldest);
            }
            self.kinds.insert(kind.to_owned(), State { told: value.to_owned(), at: now, held: None, changes: 0 });
            return Some(format!("{kind}: {value}"));
        };
        if state.told == value && state.held.is_none() {
            return None;
        }
        if now.saturating_duration_since(state.at) < STATE_EVERY {
            state.held = Some(value.to_owned());
            state.changes += 1;
            return None;
        }
        Some(state.say(kind, value, now))
    }

    /// The lines of the states held back (see [`States::tell`]) that differ from what was told.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<String> {
        let mut lines = Vec::new();
        for (kind, state) in &mut self.kinds {
            if let Some(value) = state.held.take() {
                if value != state.told || state.changes > 1 {
                    lines.push(state.say(kind, &value, now));
                }
                state.changes = 0;
            }
        }
        lines
    }
}

impl State {
    fn say(&mut self, kind: &str, value: &str, now: Instant) -> String {
        let changes = std::mem::take(&mut self.changes);
        self.told = value.to_owned();
        self.at = now;
        self.held = None;
        if changes > 1 {
            format!("{kind}: {value} (changed {changes} times in between)")
        } else {
            format!("{kind}: {value}")
        }
    }
}

static STATES: Mutex<Option<States>> = Mutex::new(None);

/// The device's heat as the platforms last told it (see [`log_state`]): its thermal state and
/// since when, and whether the battery saver is on; said beside a slow frame (a hot tablet slows
/// its GPU and processor).
#[derive(Clone, Default)]
pub(crate) struct Heat {
    thermal: Option<(String, Instant)>,
    saver: bool,
}

impl Heat {
    /// The state `kind` told as `value` at `now`.
    fn told(&mut self, kind: &str, value: &str, now: Instant) {
        match kind {
            "thermal" if self.thermal.as_ref().is_none_or(|(was, _)| was != value) => {
                self.thermal = Some((value.to_owned(), now));
            }
            "battery saver" => self.saver = value == "on",
            _ => {}
        }
    }

    /// `; device: thermal moderate (2) for 95 s, the battery saver on` at `now`; nothing where no
    /// platform told it (the desktop).
    pub(crate) fn said(&self, now: Instant) -> String {
        let thermal = self
            .thermal
            .as_ref()
            .map(|(state, since)| format!("thermal {state} for {} s", now.saturating_duration_since(*since).as_secs()));
        let parts: Vec<String> =
            thermal.into_iter().chain(self.saver.then(|| "the battery saver on".to_owned())).collect();
        if parts.is_empty() { String::new() } else { format!("; device: {}", parts.join(", ")) }
    }
}

#[cfg(not(test))]
static HEAT: Mutex<Heat> = Mutex::new(Heat { thermal: None, saver: false });

// (in the tests, each thread's own: one test's heat never reaches another's lines)
#[cfg(test)]
thread_local! {
    #[allow(clippy::missing_const_for_thread_local)]
    static HEAT: std::cell::RefCell<Heat> = const { std::cell::RefCell::new(Heat { thermal: None, saver: false }) };
}

pub(crate) fn with_heat<T>(f: impl FnOnce(&mut Heat) -> T) -> T {
    #[cfg(not(test))]
    {
        f(&mut HEAT.lock().unwrap_or_else(PoisonError::into_inner))
    }
    #[cfg(test)]
    {
        HEAT.with(|heat| f(&mut heat.borrow_mut()))
    }
}

/// What a slow frame's line says of the device's heat now (see [`Heat::said`]).
pub(crate) fn heat_said() -> String {
    with_heat(|heat| heat.said(Instant::now()))
}

/// Tells the log a state of the device or the app (`kind`: what, `value`: as it is now), if it
/// changed since last told; at most once each [`STATE_EVERY`] a kind. The platforms call it as the
/// app starts and as each changes: the thermal state, battery saver, each input device, the
/// display, the window, the settings changed from their defaults.
#[uniffi::export]
pub fn log_state(kind: String, value: String) {
    with_heat(|heat| heat.told(&kind, &value, Instant::now()));
    let line = {
        let mut states = STATES.lock().unwrap_or_else(PoisonError::into_inner);
        states.get_or_insert_with(States::default).tell(&kind, &value, Instant::now())
    };
    if let Some(line) = line {
        log::info!(target: "state", "{line}");
    }
}

/// The states held back, told now (as the log is shared, or the app goes away).
pub(crate) fn tell_states_now() {
    let lines = match STATES.try_lock() {
        Ok(mut states) => states.as_mut().map(|s| s.due(Instant::now())).unwrap_or_default(),
        Err(TryLockError::Poisoned(p)) => p.into_inner().as_mut().map(|s| s.due(Instant::now())).unwrap_or_default(),
        Err(TryLockError::WouldBlock) => Vec::new(),
    };
    for line in lines {
        log::info!(target: "state", "{line}");
    }
}

/// The app's own thread kept from answering this long (ms) is told.
pub(crate) const WAIT_TOLD_MS: u64 = 250;

/// The least time between two lines telling such waits.
pub(crate) const WAITS_EVERY: Duration = Duration::from_secs(60);

/// The most waits for the canvas kept until the platform's watch tells of the freeze they were in.
const CANVAS_WAITS_KEPT: usize = 64;

/// How long after the app's thread answered again its watch may tell of the wait (Android's looks
/// every 100 ms).
const TOLD_LATE: Duration = Duration::from_millis(150);

/// The waits of the app's own thread since the last line: how many, the longest, and what was last
/// done before it; and what of them was waiting for the canvas.
#[derive(Default)]
pub(crate) struct Waits {
    count: u32,
    longest: u64,
    doing: String,
    told: Option<Instant>,
    /// The thread's latest waits for the canvas, in no freeze told of yet.
    canvas: VecDeque<CanvasWait>,
    /// How many of the freezes were mostly waits for the canvas, how many of those with a frame
    /// holding it at the longest, the time all of them waited for it (ms) and the longest wait.
    mostly: u32,
    by_frames: u32,
    canvas_ms: u64,
    canvas_longest: Option<CanvasWait>,
}

impl Waits {
    /// The app's thread waited for the canvas (told as the wait ends: the freeze it is in, if it is
    /// in one, is told of after).
    fn canvas_waited(&mut self, wait: CanvasWait) {
        if self.canvas.len() >= CANVAS_WAITS_KEPT {
            self.canvas.pop_front();
        }
        self.canvas.push_back(wait);
    }

    /// How much of a freeze of `ms` told at `now` went on waiting for the canvas (ms), and the
    /// longest of its waits.
    fn canvas_in(&self, ms: u64, now: Instant) -> (u64, Option<&CanvasWait>) {
        let over = Duration::from_millis(ms).saturating_add(TOLD_LATE);
        let mut waited = Duration::ZERO;
        let mut longest: Option<&CanvasWait> = None;
        for wait in &self.canvas {
            // (one begun before the freeze counts from the freeze's start)
            let within = wait.long.min(over.saturating_sub(now.saturating_duration_since(wait.ended)));
            if !within.is_zero() {
                waited = waited.saturating_add(within);
                longest = longest.filter(|l| l.long >= wait.long).or(Some(wait));
            }
        }
        (u64::try_from(waited.as_millis()).unwrap_or(u64::MAX).min(ms), longest)
    }

    /// What one freeze of `ms` told at `now` waited for of the canvas, for the run's worst moments.
    fn canvas_said_of(&self, ms: u64, now: Instant) -> String {
        match self.canvas_in(ms, now) {
            (waited, Some(longest)) => {
                format!("; {waited} ms of it waiting for the canvas, the longest wait {}", longest.said())
            }
            _ => "; none of it waiting for the canvas".to_owned(),
        }
    }

    /// What of the freezes counted was waiting for the canvas, and who had it, for their line.
    fn canvas_said(&self) -> String {
        let Some(longest) = &self.canvas_longest else { return "; none of them waiting for the canvas".to_owned() };
        let (mostly, by_frames) = match self.mostly {
            0 => ("none".to_owned(), String::new()),
            n => (n.to_string(), format!(", {} of those held by a frame", self.by_frames)),
        };
        format!(
            "; {mostly} of them mostly waiting for the canvas ({} ms in all){by_frames}, the longest wait {}",
            self.canvas_ms,
            longest.said()
        )
    }

    /// The app's thread kept from answering `ms`, doing `doing` (what the platform could tell: its
    /// stack, the event it was handling; else what was last done), at `now`: the line to log, the
    /// first at once and then at most once each [`WAITS_EVERY`] for all since.
    pub(crate) fn waited(&mut self, ms: u64, doing: &str, now: Instant) -> Option<String> {
        if ms < WAIT_TOLD_MS {
            return None;
        }
        self.count += 1;
        if ms >= self.longest {
            self.longest = ms;
            doing.clone_into(&mut self.doing);
        }
        let (waited, longest) = self.canvas_in(ms, now);
        let longest = longest.cloned();
        // (those kept were this freeze's or before it: the watch asks again only once it has told)
        self.canvas.clear();
        if let Some(longest) = longest {
            self.canvas_ms = self.canvas_ms.saturating_add(waited);
            if waited.saturating_mul(2) >= ms {
                self.mostly += 1;
                self.by_frames += u32::from(longest.behind_a_frame());
            }
            if self.canvas_longest.as_ref().is_none_or(|l| longest.long > l.long) {
                self.canvas_longest = Some(longest);
            }
        }
        self.due(now, false)
    }

    /// The line for the waits counted, if one is due (`now_anyway`: whatever the time since the
    /// last).
    pub(crate) fn due(&mut self, now: Instant, now_anyway: bool) -> Option<String> {
        if self.count == 0 {
            return None;
        }
        let since = self.told.map(|t| now.saturating_duration_since(t));
        if !now_anyway && since.is_some_and(|s| s < WAITS_EVERY) {
            return None;
        }
        let over = since.map_or_else(|| "so far".to_owned(), |s| format!("in the last {} s", s.as_secs()));
        let doing = if self.doing.is_empty() { String::new() } else { format!("; the longest while {}", self.doing) };
        let line = format!(
            "the app's thread kept the input waiting {WAIT_TOLD_MS} ms or more {} times {over}, the longest {} ms{doing}{}",
            self.count,
            self.longest,
            self.canvas_said()
        );
        let canvas = std::mem::take(&mut self.canvas);
        *self = Waits { told: Some(now), canvas, ..Waits::default() };
        Some(line)
    }
}

static WAITS: Mutex<Option<Waits>> = Mutex::new(None);

/// The app's own thread waited for the canvas (see `held::note_wait`, which tells it): kept for the
/// line of the freeze it was in. Never waited for in turn: the watch holds the waits only while it
/// makes its line, and one that ends just then goes uncounted.
pub(crate) fn canvas_waited(wait: CanvasWait) {
    let mut waits = match WAITS.try_lock() {
        Ok(waits) => waits,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    waits.get_or_insert_with(Waits::default).canvas_waited(wait);
}

/// The app's own thread (Android's main looper, the iPad's main thread, the desktop's event loop)
/// kept from answering for `ms`, doing `doing` (its stack or the event it handled, where the
/// platform can tell cheaply; empty for none, and the last action noted is said instead): told
/// from [`WAIT_TOLD_MS`] up, the first at once, then at most once a minute for all since, with what
/// of them was waiting for the canvas and who had it. Called from the platform's watch, off the
/// app's thread (the desktop's from its event loop, as the event ends).
#[uniffi::export]
pub fn log_main_thread_wait(ms: u64, doing: String) {
    if ms < WAIT_TOLD_MS {
        return;
    }
    let doing = if doing.trim().is_empty() {
        crate::trail::last_said().map_or_else(String::new, |last| format!("the last action noted: {last}"))
    } else {
        doing
    };
    let (line, canvas) = {
        let mut waits = WAITS.lock().unwrap_or_else(PoisonError::into_inner);
        let waits = waits.get_or_insert_with(Waits::default);
        let now = Instant::now();
        let canvas = waits.canvas_said_of(ms, now);
        (waits.waited(ms, &doing, now), canvas)
    };
    // among the run's worst moments, if it is one (see `worst.rs`)
    crate::worst::offer(Duration::from_millis(ms), "the app's thread kept from input", || {
        if doing.is_empty() { canvas } else { format!("; {doing}{canvas}") }
    });
    if let Some(line) = line {
        log::warn!(target: "freeze", "{line}");
    }
    // with the touches' last presses and lifts (see `touch_ring.rs`)
    crate::touch_ring::write("as the app's thread was kept from its input");
}

/// The waits not yet told, told now.
pub(crate) fn tell_waits_now() {
    let line = match WAITS.try_lock() {
        Ok(mut waits) => waits.as_mut().and_then(|w| w.due(Instant::now(), true)),
        Err(TryLockError::Poisoned(p)) => p.into_inner().as_mut().and_then(|w| w.due(Instant::now(), true)),
        Err(TryLockError::WouldBlock) => None,
    };
    if let Some(line) = line {
        log::warn!(target: "freeze", "{line}");
    }
}

/// A plugin's hook this slow (or its code this slow to start) is told, at most once each
/// [`PLUGIN_SLOW_EVERY`], with those held back since.
pub(crate) const PLUGIN_SLOW: Duration = Duration::from_millis(100);
const PLUGIN_SLOW_EVERY: Duration = Duration::from_secs(60);

/// Slow plugins since the last line told.
#[derive(Default)]
pub(crate) struct SlowPlugins {
    told: Option<Instant>,
    held: u32,
}

impl SlowPlugins {
    /// Plugin `id`'s `what` took `took` at `now`: the line to log, if it is slow and one is due.
    pub(crate) fn slow(&mut self, id: &str, what: &str, took: Duration, now: Instant) -> Option<String> {
        if took < PLUGIN_SLOW {
            return None;
        }
        if self.told.is_some_and(|t| now.saturating_duration_since(t) < PLUGIN_SLOW_EVERY) {
            self.held += 1;
            return None;
        }
        let held = std::mem::take(&mut self.held);
        self.told = Some(now);
        let more = if held > 0 { format!(" ({held} more slow ones since the last line)") } else { String::new() };
        Some(format!("plugin {id} was slow: {what} took {} ms{more}", took.as_millis()))
    }
}

static SLOW_PLUGINS: Mutex<SlowPlugins> = Mutex::new(SlowPlugins { told: None, held: 0 });

/// Plugin `id`'s `what` (starting its code, a hook) took `took`: told if slow (see
/// [`PLUGIN_SLOW`]).
pub(crate) fn plugin_took(id: &str, what: &str, took: Duration) {
    // (kept for a slow frame's line, if it took a while at all)
    crate::frame_costs::plugin_called(id, what, took);
    if took < PLUGIN_SLOW {
        return;
    }
    let line = SLOW_PLUGINS.lock().unwrap_or_else(PoisonError::into_inner).slow(id, what, took, Instant::now());
    if let Some(line) = line {
        log::warn!(target: "plugins", "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::held::FRAME_THREAD;

    /// A state is told as it starts and as it changes, never again unchanged; changes in a burst
    /// wait for the latest, told with how many there were, or as the log is shared.
    #[test]
    fn a_state_is_told_only_as_it_changes_and_a_burst_once() {
        let mut states = States::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(states.tell("thermal", "none (0)", at(0)).as_deref(), Some("thermal: none (0)"));
        assert_eq!(states.tell("thermal", "none (0)", at(5000)), None, "unchanged");
        assert_eq!(states.tell("battery saver", "off", at(5000)).as_deref(), Some("battery saver: off"));
        assert_eq!(states.tell("thermal", "moderate (2)", at(6000)).as_deref(), Some("thermal: moderate (2)"));
        // a burst within the while: held, the latest told once it is out
        assert_eq!(states.tell("thermal", "severe (3)", at(6500)), None);
        assert_eq!(states.tell("thermal", "moderate (2)", at(7000)), None);
        assert_eq!(states.tell("thermal", "severe (3)", at(7500)), None);
        assert_eq!(
            states.tell("thermal", "severe (3)", at(9000)).as_deref(),
            Some("thermal: severe (3) (changed 3 times in between)")
        );
        assert_eq!(states.tell("thermal", "severe (3)", at(20_000)), None);
        // held, then the log shared: told now
        assert_eq!(states.tell("battery saver", "on", at(8000)).as_deref(), Some("battery saver: on"));
        assert_eq!(states.tell("battery saver", "off", at(8100)), None);
        assert_eq!(states.due(at(8200)), ["battery saver: off"]);
        assert!(states.due(at(8300)).is_empty());
        // flipped back within the while: nothing to tell
        assert_eq!(states.tell("battery saver", "on", at(11_000)).as_deref(), Some("battery saver: on"));
        assert_eq!(states.tell("battery saver", "off", at(11_100)), None);
        assert_eq!(states.tell("battery saver", "on", at(11_200)), None);
        assert_eq!(states.due(at(11_300)), ["battery saver: on (changed 2 times in between)"]);
    }

    /// The heat told last is said beside a slow frame: the thermal state and how long it has been
    /// so, and the battery saver while it is on; nothing before any is told. Saying it costs next
    /// to nothing (a slow frame's line).
    #[test]
    fn a_slow_frame_says_the_device_s_heat() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut heat = Heat::default();
        assert_eq!(heat.said(t0), "");
        heat.told("thermal", "none (0)", t0);
        heat.told("display", "60 Hz", t0);
        assert_eq!(heat.said(at(5000)), "; device: thermal none (0) for 5 s");
        heat.told("thermal", "moderate (2)", at(6000));
        heat.told("thermal", "moderate (2)", at(9000));
        heat.told("battery saver", "on", at(9000));
        assert_eq!(heat.said(at(101_000)), "; device: thermal moderate (2) for 95 s, the battery saver on");
        heat.told("battery saver", "off", at(102_000));
        assert_eq!(heat.said(at(102_000)), "; device: thermal moderate (2) for 96 s");
        // told through the log's states, said on a frame's line (this thread's)
        with_heat(|h| *h = Heat::default());
        log_state("thermal".into(), "severe (3)".into());
        log_state("battery saver".into(), "on".into());
        assert_eq!(heat_said(), "; device: thermal severe (3) for 0 s, the battery saver on");
        let began = Instant::now();
        for _ in 0..10_000 {
            std::hint::black_box(heat_said());
        }
        let each = began.elapsed().as_secs_f64() * 1e6 / 10_000.0;
        println!("the heat said: {each:.3} µs");
        assert!(each < 10.0, "{each:.3} µs");
        with_heat(|h| *h = Heat::default());
    }

    /// However many kinds come (an input device each), the states kept stay bounded.
    #[test]
    fn the_states_kept_stay_bounded() {
        let mut states = States::default();
        let t0 = Instant::now();
        for i in 0..1000u64 {
            let _ = states.tell(&format!("input device {i}"), "a pen", t0 + Duration::from_millis(i));
        }
        assert!(states.kinds.len() <= KINDS_MOST);
    }

    /// The app's thread kept waiting a quarter second or more is told at once the first time, then
    /// at most once a minute for all since, with the longest and what it was doing then; shorter
    /// waits aren't counted.
    #[test]
    fn waits_of_the_app_s_thread_are_told_at_most_once_a_minute() {
        let mut waits = Waits::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert_eq!(waits.waited(249, "x", at(0)), None);
        assert_eq!(
            waits.waited(400, "the last action noted: touch: undo", at(1)).as_deref(),
            Some(
                "the app's thread kept the input waiting 250 ms or more 1 times so far, the longest 400 ms; the longest while the last action noted: touch: undo; none of them waiting for the canvas"
            )
        );
        for i in 0..30 {
            assert_eq!(waits.waited(300 + i * 10, if i == 20 { "at Layers.drop" } else { "" }, at(2 + i)), None);
        }
        assert_eq!(
            waits.waited(260, "", at(62)).as_deref(),
            Some(
                "the app's thread kept the input waiting 250 ms or more 31 times in the last 61 s, the longest 590 ms; none of them waiting for the canvas"
            )
        );
        let _ = waits.waited(1200, "at Layers.drop", at(70));
        assert!(
            waits
                .due(at(71), true)
                .is_some_and(|l| l.contains("the longest 1200 ms; the longest while at Layers.drop"))
        );
        assert_eq!(waits.due(at(200), true), None, "nothing since");
    }

    /// The freezes' line says how many of them were waits for the canvas, how many of those a frame
    /// held it for, the time in all and the longest wait, with who had the canvas (#632: a log said
    /// the thread was kept 9 times and not by what): many short waits in one freeze add up, a wait
    /// from before the freeze or after another's end counts in neither, and one short beside its
    /// freeze doesn't make it the canvas's.
    #[test]
    fn a_freeze_says_whether_it_was_waiting_for_the_canvas_and_who_had_it() {
        let mut waits = Waits::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let ms = Duration::from_millis;
        let place = |line: u32| format!("watch_notes.rs:{line}");
        // the first, told at once: 260 of its 300 ms behind a frame, told 80 ms after it ended; a
        // wait long before isn't its
        waits.canvas_waited(CanvasWait::made_up(ms(240), at(1000), "autosave", ms(240)));
        let line = line!() + 1;
        waits.canvas_waited(CanvasWait::made_up(ms(260), at(9900), FRAME_THREAD, ms(330)));
        let first = at(9980);
        assert_eq!(
            waits.canvas_said_of(300, first),
            format!(
                "; 260 ms of it waiting for the canvas, the longest wait 260 ms at {}: taken at {} on procraft-render \
                 330 ms before",
                place(line),
                place(line)
            )
        );
        assert_eq!(
            waits.waited(300, "", first).unwrap(),
            format!(
                "the app's thread kept the input waiting 250 ms or more 1 times so far, the longest 300 ms; 1 of them \
                 mostly waiting for the canvas (260 ms in all), 1 of those held by a frame, the longest wait 260 ms \
                 at {}: taken at {} on procraft-render 330 ms before",
                place(line),
                place(line)
            )
        );
        // the same wait isn't the next one's as well
        assert_eq!(waits.waited(250, "", at(9990)), None);
        // five waits of 60 ms make most of a freeze of 400
        for i in 0..5 {
            waits.canvas_waited(CanvasWait::made_up(ms(60), at(20_070 + i * 70), FRAME_THREAD, ms(55)));
        }
        assert_eq!(waits.waited(400, "", at(20_400)), None);
        // another thread's hold, the longest wait of them all
        let line = line!() + 1;
        waits.canvas_waited(CanvasWait::made_up(ms(480), at(30_490), "autosave", ms(900)));
        assert_eq!(waits.waited(500, "the last action noted: touch: undo", at(30_500)), None);
        // 20 ms of a second's freeze
        waits.canvas_waited(CanvasWait::made_up(ms(20), at(40_000), FRAME_THREAD, ms(25)));
        assert_eq!(waits.waited(450, "", at(40_100)), None);
        assert_eq!(
            waits.due(at(69_980), false).unwrap(),
            format!(
                "the app's thread kept the input waiting 250 ms or more 4 times in the last 60 s, the longest 500 ms; \
                 the longest while the last action noted: touch: undo; 2 of them mostly waiting for the canvas (800 ms \
                 in all), 1 of those held by a frame, the longest wait 480 ms at {}: taken at {} on autosave 900 ms \
                 before",
                place(line),
                place(line)
            )
        );
        // some of it, and never most
        waits.canvas_waited(CanvasWait::made_up(ms(20), at(80_000), FRAME_THREAD, ms(25)));
        assert_eq!(waits.waited(450, "", at(80_100)), None);
        assert!(waits.due(at(80_200), true).unwrap().contains(
            "the longest 450 ms; none of them mostly waiting for the canvas (20 ms in all), the longest wait 20 ms at "
        ));
        // however many come and no freeze is told, those kept stay bounded
        for i in 0..1000 {
            waits.canvas_waited(CanvasWait::made_up(ms(3), at(90_000 + i), FRAME_THREAD, ms(3)));
        }
        assert_eq!(waits.canvas.len(), CANVAS_WAITS_KEPT);
    }

    /// The app's own thread kept from the canvas by a frame, through the session's lock: the wait is
    /// kept with where it waited and who held it, as is one of the waits that give up after a
    /// while; another thread's isn't.
    #[test]
    fn the_app_s_thread_kept_from_the_canvas_is_noted_and_no_other_is() {
        let Some(s) = crate::tests::session(64, 64) else { return };
        // the canvas held by a frame's thread and asked for meanwhile on a thread `name`
        let asked = |name: &str, ask: fn(&crate::Shared) -> u32| {
            let (holds, held) = std::sync::mpsc::channel();
            let (asks, asking) = std::sync::mpsc::channel();
            let frame = std::thread::Builder::new().name(FRAME_THREAD.to_owned());
            let shared = std::sync::Arc::clone(&s.shared);
            let frame = frame
                .spawn(move || {
                    let guard = shared.lock();
                    holds.send(()).unwrap();
                    asking.recv().unwrap();
                    std::thread::sleep(Duration::from_millis(200));
                    drop(guard);
                })
                .unwrap();
            held.recv().unwrap();
            let shared = std::sync::Arc::clone(&s.shared);
            let app = std::thread::Builder::new().name(name.to_owned());
            let app = app
                .spawn(move || {
                    asks.send(()).unwrap();
                    ask(&shared)
                })
                .unwrap();
            let line = app.join().unwrap();
            frame.join().unwrap();
            // the waits kept from that line of this file, taken out (the next asks from it too)
            let at = format!(" ms at watch_notes.rs:{line}: taken at watch_notes.rs:");
            let mut waits = WAITS.lock().unwrap_or_else(PoisonError::into_inner);
            let kept = std::mem::take(&mut waits.get_or_insert_with(Waits::default).canvas);
            let (asked, others): (VecDeque<_>, VecDeque<_>) =
                kept.into_iter().partition(|w| w.said().contains(&at) && w.behind_a_frame());
            waits.get_or_insert_with(Waits::default).canvas = others;
            asked
        };
        let lock = |shared: &crate::Shared| {
            drop(shared.lock());
            line!() - 1
        };
        let soon = |shared: &crate::Shared| {
            assert!(shared.free_soon(Duration::from_secs(60)), "let go long before");
            line!() - 1
        };
        let waited = asked("main", lock);
        assert_eq!(waited.len(), 1, "{waited:?}");
        assert!(waited[0].said().contains(" on procraft-render "), "{waited:?}");
        assert_eq!(asked("main", soon).len(), 1);
        assert_eq!(asked("thumbnails", lock).len(), 0);
    }

    /// A plugin slow to start or to answer a hook is told; one quick isn't; a run of slow ones
    /// makes one line a minute, saying how many were held back.
    #[test]
    fn a_slow_plugin_is_told_at_most_once_a_minute() {
        let mut slow = SlowPlugins::default();
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(slow.slow("io.example.shapes", "the position hook", ms(99), t0), None);
        assert_eq!(
            slow.slow("io.example.shapes", "starting its code", ms(340), t0).as_deref(),
            Some("plugin io.example.shapes was slow: starting its code took 340 ms")
        );
        for i in 0..5 {
            assert_eq!(slow.slow("io.example.shapes", "the position hook", ms(150), t0 + ms(i * 100)), None);
        }
        let line = slow.slow("io.example.fills", "the fill hook", ms(800), t0 + Duration::from_secs(61)).unwrap();
        assert_eq!(
            line,
            "plugin io.example.fills was slow: the fill hook took 800 ms (5 more slow ones since the last line)"
        );
    }
}
