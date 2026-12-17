//! The brush open in the brush studio as its controls see it, beside the canvas's lock: the app's
//! own thread reads and sets it as a slider moves, and never waits for the canvas. Free, the canvas
//! is read and set at once, and the brush copied here as it is then; held longer than a frame
//! usually holds it, the copy is read and set in its place, and the change is made to the brush
//! itself, in its turn, by whoever takes the canvas next (see [`Shared::do_later`]). A slider of
//! the studio's waited on an autosave that held the canvas more than ten seconds, and Android ended
//! the app as not responding.

use std::sync::atomic::Ordering;

use procraft_engine::brush::{Brush, FullGrain};

use crate::touch::mail::WAIT_MOST;
use crate::{CanvasSession, Shared, State};

/// Something set in the session once the canvas is free.
pub(crate) type Later = Box<dyn FnOnce(&mut State) + Send>;

/// The studio's brush as last seen or set, and what is set once the canvas is free, in order.
#[derive(Default)]
pub(crate) struct Desk {
    // (boxed: the session's shared part is kept small, see `stack_tests.rs`)
    open: Option<Box<OnDesk>>,
    later: Vec<Later>,
    /// The folder the brushes' big images are in.
    grains: Option<std::path::PathBuf>,
}

/// The studio's brush, whole, whether a dual brush's second is the part shown, the name it shows,
/// and the one it showed as the studio opened.
struct OnDesk {
    whole: Brush,
    second: bool,
    name: String,
    opened_name: String,
}

/// The studio's brush to read or set: the library's own, or the copy beside the canvas's lock.
pub(crate) struct Bench<'a> {
    pub(crate) whole: &'a mut Brush,
    pub(crate) second: &'a mut bool,
}

impl Bench<'_> {
    /// The part being edited: a dual brush's first or second, as shown.
    pub(crate) fn part(&mut self) -> Option<&mut Brush> {
        if *self.second { self.whole.secondary.as_deref_mut() } else { Some(&mut *self.whole) }
    }

    /// The part being edited, about to change: its preview is drawn afresh from now on.
    pub(crate) fn change(&mut self) -> Option<&mut Brush> {
        // a dual brush's shows both parts
        self.whole.thumbnail = None;
        let brush = self.part()?;
        brush.thumbnail = None;
        Some(brush)
    }
}

impl Shared {
    /// The studio's brush copied to the desk as it is in `st`, after it changed there (the desk
    /// cleared with the studio closed).
    pub(crate) fn desk_seen(&self, st: &mut State) {
        let name = st.studio_at().and_then(|at| st.brush_display_name(at));
        let mut desk = self.desk.lock();
        desk.grains = st.grain_store.folder().map(std::path::Path::to_path_buf);
        let opened_name = desk.open.take().map(|open| open.opened_name);
        if let (Some(name), Some(bench)) = (name, st.bench()) {
            let opened_name = opened_name.unwrap_or_else(|| name.clone());
            desk.open = Some(Box::new(OnDesk { whole: bench.whole.clone(), second: *bench.second, name, opened_name }));
        }
    }

    /// `read` of the studio's brush, the canvas not waited for (see the module's notes); none with
    /// no studio open.
    #[track_caller]
    pub(crate) fn studio_read<T>(&self, read: impl Fn(&mut Bench<'_>) -> T) -> Option<T> {
        if let Some(mut st) = self.studio_lock() {
            return st.bench().map(|mut bench| read(&mut bench));
        }
        let mut desk = self.desk.lock();
        desk.open.as_mut().map(|open| read(&mut Bench { whole: &mut open.whole, second: &mut open.second }))
    }

    /// `edit` of the studio's brush, the canvas not waited for: made now where it is free, else to
    /// the copy, and to the brush itself once the canvas is free. What it gives; none with no
    /// studio open.
    #[track_caller]
    pub(crate) fn studio_edit<T>(&self, edit: impl Fn(&mut Bench<'_>) -> T + Send + 'static) -> Option<T> {
        if let Some(mut st) = self.studio_lock() {
            let made = st.bench().map(|mut bench| edit(&mut bench));
            self.desk_seen(&mut st);
            return made;
        }
        let mut desk = self.desk.lock();
        let open = desk.open.as_mut()?;
        let made = edit(&mut Bench { whole: &mut open.whole, second: &mut open.second });
        let set = Box::new(move |st: &mut State| {
            if let Some(mut bench) = st.bench() {
                edit(&mut bench);
            }
        });
        self.keep_for_later(&mut desk, set);
        Some(made)
    }

    /// The studio's brush named `name` by `set` once the canvas is free, it being held now (see
    /// [`crate::CanvasSession::set_studio_name`]): the name shown meanwhile, the one it had as the
    /// studio opened for a name of nothing. None with no studio open.
    pub(crate) fn studio_name_later(&self, name: &str, set: Later) -> Option<String> {
        let mut desk = self.desk.lock();
        let open = desk.open.as_mut()?;
        open.name = if name.is_empty() { open.opened_name.clone() } else { name.to_owned() };
        let shown = open.name.clone();
        if !name.is_empty() {
            open.whole.name.clone_from(&shown);
            open.whole.stock_name = Some(false);
        }
        self.keep_for_later(&mut desk, set);
        Some(shown)
    }

    /// `set` in the session now if the canvas is free, else by whoever takes it next: never waited
    /// for.
    #[track_caller]
    pub(crate) fn set_soon(&self, set: impl FnOnce(&mut State) + Send + 'static) {
        match self.studio_lock() {
            Some(mut st) => set(&mut st),
            None => self.keep_for_later(&mut self.desk.lock(), Box::new(set)),
        }
    }

    /// The pixels of `grain`, a big image of the studio's brush: with the canvas held, from its file,
    /// as the session reads it. (One not in a file yet only the session has.)
    pub(crate) fn full_grain(&self, grain: &FullGrain) -> Option<std::sync::Arc<Vec<u8>>> {
        if let Some(mut st) = self.studio_lock() {
            return st.grain_store.pixels(grain);
        }
        let folder = self.desk.lock().grains.clone();
        let read = folder.and_then(|folder| crate::grain_store::read(&folder, grain));
        read.map(std::sync::Arc::new).or_else(|| self.lock().grain_store.pixels(grain))
    }

    fn keep_for_later(&self, desk: &mut Desk, set: Later) {
        desk.later.push(set);
        self.set_later.store(true, Ordering::Release);
    }

    /// What was set while the canvas was held, set now that it is (held as `st`), in order.
    pub(crate) fn do_later(&self, st: &mut State) {
        if !self.set_later.load(Ordering::Acquire) {
            return;
        }
        let later = {
            let mut desk = self.desk.lock();
            self.set_later.store(false, Ordering::Release);
            std::mem::take(&mut desk.later)
        };
        for set in later {
            set(st);
        }
    }

    /// The lock for the studio's controls: if the canvas is free, or comes free within a frame's
    /// usual hold.
    #[track_caller]
    pub(crate) fn studio_lock(&self) -> Option<parking_lot::MutexGuard<'_, State>> {
        // (as it was, the canvas waited for: the tests' comparison)
        #[cfg(test)]
        if self.studio_waits.load(Ordering::Relaxed) {
            return Some(self.lock());
        }
        self.lock_soon(WAIT_MOST)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Whether the canvas is free, or comes free within a frame's usual hold: asked on the app's own
    /// thread before what it does with the canvas in one go (a brush chosen, the studio opened),
    /// which it leaves until the canvas is free otherwise (see [`CanvasSession::await_canvas`]).
    pub fn canvas_free_soon(&self) -> bool {
        self.shared.free_soon(WAIT_MOST)
    }

    /// Waits until nothing holds the canvas: on a thread of the app's that may wait, never its own.
    pub fn await_canvas(&self) {
        drop(self.shared.lock());
    }
}

#[cfg(test)]
mod tests {
    // (the helpers too are the test's)
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use crate::CanvasSession;
    use crate::studio::SourceKind;

    /// The longest a call of the studio's may take with the canvas held.
    const CALL_MOST: Duration = Duration::from_millis(60);

    /// What the studio's controls do on the app's own thread with the canvas held by another for
    /// `held` (`waits`: waiting for it, as they did): the longest call and which it was, the values
    /// read back checked along the way, and the brush's own values once the canvas is free.
    fn with_the_canvas_held(held: Duration, waits: bool) -> (Duration, &'static str, Vec<f32>) {
        let s = CanvasSession::new(256, 256);
        s.shared.studio_waits.store(waits, Ordering::Relaxed);
        let opened = s.studio_begin();
        let keys = || vec!["flow".to_owned(), "spacing".to_owned()];
        let before = s.studio_settings(keys());
        let taken = Arc::new(std::sync::Barrier::new(2));
        let holder = {
            let (s, taken) = (Arc::clone(&s), Arc::clone(&taken));
            std::thread::spawn(move || {
                let guard = s.shared.lock();
                taken.wait();
                std::thread::sleep(held);
                drop(guard);
            })
        };
        taken.wait();
        let (mut longest, mut at) = (Duration::ZERO, "");
        let mut timed = |name: &'static str, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            if t.elapsed() > longest {
                (longest, at) = (t.elapsed(), name);
            }
        };
        let flow = || s.studio_settings(vec!["flow".into()])[0];
        for k in 1..=5 {
            let value = 0.1 * k as f32;
            timed("set_studio_setting", &mut || s.set_studio_setting("flow".into(), value));
            timed("studio_settings", &mut || assert!((flow() - value).abs() < 1e-3, "{}", flow()));
        }
        let curve = vec![0.0, 0.0, 0.5, 0.8, 1.0, 1.0];
        timed("set_studio_curve", &mut || s.set_studio_curve(curve.clone()));
        timed("studio_curve", &mut || assert_eq!(s.studio_curve(), curve));
        timed("set_studio_slider_curve", &mut || s.set_studio_slider_curve("max_size".into(), curve.clone()));
        timed("studio_slider_curve", &mut || drop(s.studio_slider_curve("max_size".into())));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name("  Held fast ".into()), "Held fast"));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name(" ".into()), opened, "a blank name"));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name("Held".into()), "Held"));
        timed("studio_about", &mut || drop(s.studio_about()));
        timed("studio_is_dual", &mut || assert!(!s.studio_is_dual()));
        timed("studio_show_second", &mut || s.studio_show_second(true));
        timed("studio_shows_second", &mut || assert!(!s.studio_shows_second(), "a plain brush keeps its one part"));
        timed("set_studio_combine_mode", &mut || s.set_studio_combine_mode(2));
        timed("studio_combine_mode", &mut || assert_eq!(s.studio_combine_mode(), 2));
        timed("studio_source", &mut || drop(s.studio_source(SourceKind::Shape)));
        timed("studio_source_picture", &mut || drop(s.studio_source_picture(SourceKind::Grain)));
        timed("set_input_settings", &mut || s.set_input_settings(0.3, 0.0, 0.0, 0.0, true, Vec::new()));
        timed("set_speed_distance", &mut || s.set_speed_distance(0.5));
        holder.join().unwrap();
        // the brush itself, the canvas free again: each change made, in order
        {
            let mut st = s.shared.lock();
            assert_eq!(st.studio_part(false).unwrap().name, "Held");
            assert!((st.input.stabilization - 0.3).abs() < 1e-6 && (st.input.speed_distance - 0.5).abs() < 1e-6);
        }
        assert_eq!(s.studio_curve(), curve);
        let after = s.studio_settings(keys());
        assert!((after[0] - 0.5).abs() < 1e-3, "{after:?}");
        assert_eq!(after[1], before[1], "what wasn't set stays");
        // cancelled, the brush goes back to how it opened, whatever was set while the canvas was held
        s.studio_end(false);
        assert_eq!(s.studio_begin(), opened);
        assert_eq!(s.studio_settings(keys()), before);
        s.studio_end(false);
        (longest, at, after)
    }

    /// The studio's controls never wait for the canvas: with another thread holding it for two
    /// seconds (a tablet's autosave held it more than ten, and the app was ended as not responding),
    /// every call returns within [`CALL_MOST`] and reads what was last set, and the brush has every
    /// change, in order, once the canvas is free, as after calls that waited (as they did: two
    /// seconds for the first).
    #[test]
    fn the_studio_s_controls_never_wait_for_a_held_canvas() {
        let held = Duration::from_secs(2);
        let (waited, first, as_waited) = with_the_canvas_held(held, true);
        let (longest, at, kept) = with_the_canvas_held(held, false);
        println!("the canvas held 2 s: the studio's longest call {waited:?} ({first}) waiting, {longest:?} ({at}) now");
        assert!(waited >= Duration::from_millis(1800), "the calls that waited weren't held up: {waited:?}");
        assert!(longest <= CALL_MOST, "{at} took {longest:?}");
        assert_eq!(kept, as_waited);
    }
}
