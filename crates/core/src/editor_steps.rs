//! Undo and redo inside Crop and Resize and the guide editor: a step for each change made there,
//! kept only while the editor is open (the artwork's own steps wait under it, see
//! [`State::editor_open`]). Done makes one step of the artwork of them all. A change that goes on (a
//! slider dragged, a size typed) is one step until another kind of change is made or the touch is
//! let go ([`CanvasSession::editor_let_go`]).

use procraft_engine::guide::Guide;

use crate::{CanvasSession, State};

/// What a change in an editor is called, and whether it is a step of its own even right after
/// another of its kind (a point added, a kind chosen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) name: &'static str,
    pub(crate) apart: bool,
}

/// A change that goes on until it is let go.
pub(crate) const fn going(name: &'static str) -> Change {
    Change { name, apart: false }
}

/// A change made at once.
pub(crate) const fn once(name: &'static str) -> Change {
    Change { name, apart: true }
}

/// The steps of an open editor, each what was before it (undone, after it) and its name.
pub(crate) struct EditorSteps<T> {
    past: Vec<(T, &'static str)>,
    future: Vec<(T, &'static str)>,
    /// The change going on: more of its kind joins its step.
    going: Option<&'static str>,
}

impl<T> Default for EditorSteps<T> {
    fn default() -> Self {
        EditorSteps { past: Vec::new(), future: Vec::new(), going: None }
    }
}

impl<T: PartialEq> EditorSteps<T> {
    /// `change` took the editor from `before` to `now`: a step, unless nothing changed or it goes
    /// on from the change before it.
    pub(crate) fn note(&mut self, before: T, now: &T, change: Change) {
        if before == *now {
            return;
        }
        self.future.clear();
        if change.apart || self.going != Some(change.name) || self.past.is_empty() {
            self.past.push((before, change.name));
        }
        self.going = (!change.apart).then_some(change.name);
    }

    /// The change going on is done: the next is a step of its own.
    pub(crate) fn let_go(&mut self) {
        self.going = None;
    }

    /// The step before `now` (`undo`), or after it: what the editor goes to, and the step's name.
    /// None left: nothing.
    pub(crate) fn step(&mut self, undo: bool, now: T) -> Option<(T, &'static str)> {
        self.going = None;
        let (from, to) = if undo { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        // (a slider dragged away and back again left a step that changes nothing: passed over)
        while let Some((there, name)) = from.pop() {
            if there != now {
                to.push((now, name));
                return Some((there, name));
            }
        }
        None
    }

    /// Whether there is a step to undo (`undo`) or redo from `now`.
    pub(crate) fn left(&self, undo: bool, now: &T) -> bool {
        if undo { &self.past } else { &self.future }.iter().any(|(there, _)| there != now)
    }
}

/// The guide editor as a step keeps it: the guide, and what Done gives the layer's Drawing Assist.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GuideStep {
    pub(crate) guide: Guide,
    pub(crate) assisted: bool,
}

/// The guide editor's steps while it is open, and the guide as it started from.
pub(crate) struct GuideSteps {
    pub(crate) start: Guide,
    pub(crate) steps: EditorSteps<GuideStep>,
}

impl State {
    /// The guide editor as it stands.
    pub(crate) fn guide_step(&self) -> GuideStep {
        GuideStep { guide: self.doc.guide.clone(), assisted: self.guide_assist.is_some_and(|a| a.for_done) }
    }

    /// The guide editor goes to its step before (`undo`) or after; the step's name.
    fn step_guide(&mut self, undo: bool) -> Option<&'static str> {
        let now = self.guide_step();
        let (to, name) = self.guide_steps.as_mut()?.steps.step(undo, now)?;
        // (a plugin's radial parts are no part of the guide as it is edited)
        self.doc.guide = Guide { radial: self.doc.guide.radial, ..to.guide };
        if let Some(assist) = self.guide_assist.as_mut() {
            assist.for_done = to.assisted;
        }
        Some(name)
    }

    /// Whether the editor open has a step to undo, and one to redo; none outside the editors.
    pub(crate) fn editor_steps_left(&self) -> Option<(bool, bool)> {
        if self.crop_edit.open() {
            return Some(self.crop_steps_left());
        }
        self.guide_before.as_ref()?;
        let now = self.guide_step();
        Some(
            self.guide_steps.as_ref().map_or((false, false), |s| (s.steps.left(true, &now), s.steps.left(false, &now))),
        )
    }
}

impl CanvasSession {
    /// Undo (`undo`) or redo with Crop and Resize or the guide editor open: the editor's own last
    /// change, and its name (none with nothing left: the artwork under it stays as it is). None
    /// outside the editors.
    pub(crate) fn step_editor(&self, undo: bool) -> Option<Option<String>> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if !st.editor_open() {
            return None;
        }
        let name = if st.crop_edit.open() { st.step_crop(undo) } else { st.step_guide(undo) };
        if name.is_some() {
            st.revision += 1;
            self.shared.frame(st);
        }
        Some(name.map(str::to_owned))
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The touch dragging a slider of Crop and Resize's settings or of the guide editor lifted (or
    /// the field typed into was left): what it changed is one undo step there, and what changes next
    /// another. Nothing outside them.
    pub fn editor_let_go(&self) {
        let mut st = self.shared.lock();
        st.crop_edit.let_go();
        if let Some(s) = st.guide_steps.as_mut() {
            s.steps.let_go();
        }
    }
}
