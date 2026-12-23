//! What the painter does while a plugin's step is open (its message changing the artwork): a stroke
//! begun then, its samples and its end, undo and redo. None may join the plugin's step, and none is
//! lost: each is put by, in order, without a wait, and done as the step ends, on the thread that
//! ended it. A stroke whose pen is still down then goes on as any other.
//!
//! A version 2 plugin holds its step for [`MOST_PEN_HELD`] at most once something waits here: then
//! the step ends early, between two of its calls or its code's slices, and what it changes after
//! that is a step of its own, begun once the pen has lifted (see `plugin_host.rs`).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::{CanvasSession, PenSample, PointerKind, State, ToolKind, plugin_host, plugin_run, trail};

/// The longest a version 2 plugin's step goes on with the pen, undo or redo waiting for it, once the
/// plugin's code is back between two calls.
pub(crate) const MOST_PEN_HELD: Duration = Duration::from_millis(100);
/// The longest a save waits for them.
const MOST_SAVE_WAIT: Duration = Duration::from_secs(2);

/// What waits for the plugin's step to end.
#[derive(Default)]
pub(crate) struct HeldPen {
    waiting: VecDeque<Waits>,
    /// Since when the first of them has waited.
    since: Option<Instant>,
    /// The last stroke waiting has its pen still down: its input waits too.
    open: bool,
    /// The thread doing them, while one is.
    letting_go: Option<std::thread::ThreadId>,
    /// The canvas is held to do the strokes among them: they pass.
    passing: bool,
    /// The threads whose plugin steps are open.
    stepping_on: Vec<std::thread::ThreadId>,
    /// How many times what waited was done.
    pub(crate) times: u64,
    /// The longest the pen has waited, for the tests.
    #[cfg(test)]
    pub(crate) longest: Duration,
}

enum Waits {
    Begin(PointerKind, Vec<PenSample>, PenDown),
    Add(Vec<PenSample>),
    End(Vec<PenSample>),
    Undo,
    Redo,
}

/// What a stroke is drawn with, as it was when its pen came down.
#[derive(Clone, Copy)]
struct PenDown {
    view: Option<procraft_engine::view::View>,
    tool: ToolKind,
    assist: bool,
    color: [f32; 3],
    secondary: [f32; 3],
}

impl PenDown {
    fn of(st: &State) -> PenDown {
        PenDown { view: st.view, tool: st.tool, assist: st.force_assist, color: st.color, secondary: st.secondary }
    }

    fn put(self, st: &mut State) {
        st.view = self.view;
        st.tool = self.tool;
        st.force_assist = self.assist;
        st.color = self.color;
        st.secondary = self.secondary;
    }
}

impl HeldPen {
    /// Whether nothing waits, nor is being done.
    pub(crate) fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.letting_go.is_none()
    }

    fn push(&mut self, waits: Waits) {
        self.since.get_or_insert_with(Instant::now);
        self.waiting.push_back(waits);
    }

    /// Whether something has waited so long that the step open is to end.
    pub(crate) fn waited_enough(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed() >= MOST_PEN_HELD)
    }

    /// A plugin's step begun on this thread, or one of its ended.
    pub(crate) fn step_begun(&mut self) {
        self.stepping_on.push(std::thread::current().id());
    }

    pub(crate) fn step_ended(&mut self) {
        let me = std::thread::current().id();
        if let Some(at) = self.stepping_on.iter().rposition(|id| *id == me) {
            self.stepping_on.remove(at);
        } else {
            self.stepping_on.pop();
        }
    }

    fn steps_here(&self) -> bool {
        self.stepping_on.contains(&std::thread::current().id())
    }
}

impl State {
    /// Whether what the painter does now waits: a plugin's step is open, or what waited for one is
    /// still being done.
    fn holds_pen(&self) -> bool {
        self.plugin_stepping > 0 || !self.held_pen.is_empty()
    }

    /// A stroke beginning put by, if it must wait.
    pub(crate) fn hold_begin(&mut self, pointer: PointerKind, samples: &[PenSample]) -> bool {
        // (a plugin's own artwork takes its touches itself, whatever step is open)
        if self.held_pen.passing || self.plugin_artwork.is_some() || !self.holds_pen() {
            return false;
        }
        let with = PenDown::of(self);
        self.held_pen.push(Waits::Begin(pointer, samples.to_vec(), with));
        self.held_pen.open = true;
        true
    }

    /// Whether the open stroke waits, its input with it.
    pub(crate) fn stroke_waits(&self) -> bool {
        self.held_pen.open && !self.held_pen.passing
    }

    /// Whether strokes that waited are being done now.
    pub(crate) fn held_pen_passes(&self) -> bool {
        self.held_pen.passing
    }

    /// The waiting stroke's next samples put by, if it waits.
    pub(crate) fn hold_add(&mut self, samples: &[PenSample]) -> bool {
        if !self.stroke_waits() {
            return false;
        }
        match self.held_pen.waiting.back_mut() {
            Some(Waits::Add(before)) => before.extend_from_slice(samples),
            _ => self.held_pen.push(Waits::Add(samples.to_vec())),
        }
        true
    }

    /// The waiting stroke's end put by, if it waits.
    pub(crate) fn hold_end(&mut self, samples: &[PenSample]) -> bool {
        if !self.stroke_waits() {
            return false;
        }
        self.held_pen.push(Waits::End(samples.to_vec()));
        self.held_pen.open = false;
        true
    }

    /// The waiting stroke called off: whether it was all still waiting (nothing of it drawn).
    pub(crate) fn hold_cancel(&mut self) -> bool {
        if !self.stroke_waits() {
            return false;
        }
        let held = &mut self.held_pen;
        held.open = false;
        let begun = held.waiting.iter().rposition(|w| matches!(w, Waits::Begin(..)));
        let from = begun.unwrap_or(0);
        // (an undo asked for since stays)
        let mut at = 0;
        held.waiting.retain(|w| {
            at += 1;
            at <= from || matches!(w, Waits::Undo | Waits::Redo)
        });
        if held.waiting.is_empty() {
            held.since = None;
        }
        begun.is_some()
    }

    /// Undo (or redo) put by, if it must wait. One a plugin asks for inside its own step is turned
    /// away: that step isn't one yet.
    fn hold_step_back(&mut self, undo: bool) -> bool {
        if self.held_pen.letting_go == Some(std::thread::current().id()) || !self.holds_pen() {
            return false;
        }
        if self.held_pen.steps_here() {
            trail::note(trail::Act::UndoRefused, [0; 3]);
        } else {
            self.held_pen.push(if undo { Waits::Undo } else { Waits::Redo });
        }
        true
    }
}

impl CanvasSession {
    /// Undo (or redo) put by, if a plugin's step is open (see [`State::hold_step_back`]).
    pub(crate) fn step_back_waits(&self, undo: bool) -> bool {
        self.shared.lock().hold_step_back(undo)
    }

    /// Whether undo would wait now.
    pub(crate) fn step_back_would_wait(&self) -> bool {
        let st = self.shared.lock();
        st.held_pen.letting_go != Some(std::thread::current().id()) && st.holds_pen()
    }

    /// What waited for a plugin's step done now that it ended (`guard`: the canvas, held since its
    /// end, so nothing comes in between), in order. Another plugin's step still open does it as it
    /// ends.
    pub(crate) fn let_held_pen_go<'a>(&'a self, mut guard: parking_lot::MutexGuard<'a, State>) {
        if guard.plugin_stepping > 0 || guard.held_pen.letting_go.is_some() {
            return;
        }
        let Some(since) = guard.held_pen.since else { return };
        guard.held_pen.letting_go = Some(std::thread::current().id());
        guard.held_pen.times += 1;
        let waited = since.elapsed();
        #[cfg(test)]
        {
            guard.held_pen.longest = guard.held_pen.longest.max(waited);
        }
        let mut begun = Vec::new();
        let mut kept = false;
        loop {
            let st = &mut *guard;
            // (a step begun while one of them was undone: that one's end goes on with the rest)
            if st.plugin_stepping > 0 {
                break;
            }
            kept |= self.pass_strokes(st, &mut begun);
            let Some(step) = st.held_pen.waiting.pop_front() else {
                (st.held_pen.since, st.held_pen.open) = (None, false);
                break;
            };
            drop(guard);
            if matches!(step, Waits::Redo) {
                self.redo_now_noted();
            } else {
                self.undo_now_noted();
            }
            guard = self.shared.lock();
        }
        guard.held_pen.letting_go = None;
        let hooks = guard.hooks.clone().filter(|h| h.v2_listens(plugin_host::PluginEvent::StrokeStart));
        self.shared.frame(&mut guard);
        drop(guard);
        if waited >= Duration::from_millis(30) {
            log::info!("the pen (or undo) waited {} ms for a plugin's change to end", waited.as_millis());
        }
        for tool in begun {
            if let Some(hooks) = &hooks {
                let fields = serde_json::json!({ "tool": crate::plugin_api::tool_name(tool) });
                hooks.post_v2(plugin_host::PluginEvent::StrokeStart, &fields);
            }
        }
        if kept {
            self.tell_plugins(plugin_run::Hook::StrokeKept);
        }
    }

    /// The strokes waiting up to the next undo or redo drawn, each as its pen came down: the tools
    /// they were `begun` with; and whether plugins are to be told one was kept.
    fn pass_strokes(&self, st: &mut State, begun: &mut Vec<ToolKind>) -> bool {
        let now = PenDown::of(st);
        let mut kept = false;
        st.held_pen.passing = true;
        while let Some(waits) = st.held_pen.waiting.pop_front_if(|w| !matches!(w, Waits::Undo | Waits::Redo)) {
            match waits {
                Waits::Begin(pointer, samples, with) => {
                    with.put(st);
                    begun.push(with.tool);
                    self.stroke_begin_held(st, pointer, samples);
                }
                Waits::Add(samples) => self.shared.add_samples(st, samples, true),
                Waits::End(samples) => {
                    kept |= self.shared.end_stroke_now(st, samples);
                    now.put(st);
                }
                Waits::Undo | Waits::Redo => {}
            }
        }
        // (one whose pen is still down goes on with the view and the tool as they are)
        now.put(st);
        st.held_pen.passing = false;
        kept
    }

    /// Waits (a save, never the interface's thread) until what waits for a plugin's step is done, so
    /// that it is in what is saved. Not from the plugin whose step it is.
    pub(crate) fn await_held_pen(&self) {
        let started = Instant::now();
        while started.elapsed() < MOST_SAVE_WAIT {
            {
                let st = self.shared.lock();
                if st.held_pen.is_empty() || st.held_pen.steps_here() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
#[path = "held_pen_tests.rs"]
mod tests;
