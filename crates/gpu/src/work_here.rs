//! What a thread has given a GPU to do and waited on it for, counted: the same however busy the
//! computer is, where a clock isn't. For tests that hold a frame, or a call on the app's thread, to so
//! much work (see [`work_here`]).

use std::cell::Cell;
use std::panic::Location;

/// What a thread did so far (see [`work_here`]), or between two looks ([`WorkHere::since`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkHere {
    /// The submissions made.
    pub submissions: u64,
    /// The render passes begun.
    pub passes: u64,
    /// The work of strokes' stamps sent, as the canvas counts work.
    pub stamps: u64,
    /// The whole canvases made, their textures with them.
    pub canvases: u64,
    /// What the GPU takes over what was sent, ms, where it is modelled (see [`crate::SlowModel`]).
    pub gpu_ms: f64,
    /// The waits for a modelled GPU still at the work waited for, and how long they were, ms.
    pub waits: u64,
    pub waited_ms: f64,
    /// Where in the code the last of those waits was.
    pub waited_at: Option<&'static Location<'static>>,
}

impl WorkHere {
    /// What was done since `before`.
    #[must_use]
    pub fn since(self, before: WorkHere) -> WorkHere {
        WorkHere {
            submissions: self.submissions.wrapping_sub(before.submissions),
            passes: self.passes.wrapping_sub(before.passes),
            stamps: self.stamps.wrapping_sub(before.stamps),
            canvases: self.canvases.wrapping_sub(before.canvases),
            gpu_ms: self.gpu_ms - before.gpu_ms,
            waits: self.waits.wrapping_sub(before.waits),
            waited_ms: self.waited_ms - before.waited_ms,
            waited_at: self.waited_at.filter(|_| self.waits != before.waits),
        }
    }
}

thread_local! {
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static HERE: Cell<WorkHere> = const {
        Cell::new(WorkHere {
            submissions: 0,
            passes: 0,
            stamps: 0,
            canvases: 0,
            gpu_ms: 0.0,
            waits: 0,
            waited_ms: 0.0,
            waited_at: None,
        })
    };
}

/// What this thread has given any GPU to do, and waited for, so far.
pub fn work_here() -> WorkHere {
    WorkHere { passes: crate::work_said::passes_begun(), ..HERE.with(Cell::get) }
}

/// Counts something of this thread's.
pub(crate) fn count(add: impl FnOnce(&mut WorkHere)) {
    HERE.with(|here| {
        let mut w = here.get();
        add(&mut w);
        here.set(w);
    });
}
