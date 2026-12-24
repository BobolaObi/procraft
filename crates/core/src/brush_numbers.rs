//! Brushes, sets and brush libraries named by their numbers: what the apps ask to be done to one of
//! them, they ask by the number the library told it with ([`crate::BrushInfo`], [`crate::BrushSetInfo`],
//! [`crate::BrushLibraryInfo`]). A place in the library is another brush's as soon as one above it comes
//! or goes, and what is asked often waits (a menu, a question, a drag, the studio, a file being written)
//! while brushes are read in, a plugin's set joins or a library is copied; a number stays its brush's,
//! wherever it goes, for as long as the app runs. Each call looks its brush up and changes it under one
//! lock, and answers false (or none) for one that is gone, changing nothing. Never kept in a file, nor
//! told to plugins, which know brushes by keys of their own.

use crate::brush_library::{BrushDropOver, BrushPlace, BrushPlaceChange};
use crate::{BrushInfo, CanvasSession, MobileError, State};

impl State {
    /// Where the brush of number `id` is now; none if it is gone.
    pub(crate) fn brush_place(&self, id: u64) -> Option<(usize, usize)> {
        if id == 0 {
            return None;
        }
        self.library.iter().enumerate().find_map(|(s, set)| {
            let i = set.slots.iter().position(|slot| slot.id == id)?;
            (i < set.brushes.len()).then_some((s, i))
        })
    }

    /// Where the set of number `id` is now; none if it is gone.
    pub(crate) fn set_place(&self, id: u64) -> Option<usize> {
        self.library.iter().position(|set| set.id == id)
    }

    /// Where the brushes of numbers `ids` are now, if they are all there and in one set: the set, and
    /// their places in it.
    fn brush_places(&self, ids: &[u64]) -> Option<(usize, Vec<usize>)> {
        let places = ids.iter().map(|&id| self.brush_place(id)).collect::<Option<Vec<_>>>()?;
        let &(set, _) = places.first()?;
        places.iter().all(|p| p.0 == set).then(|| (set, places.iter().map(|p| p.1).collect()))
    }
}

impl CanvasSession {
    /// `change` made to the brush of number `id` where it is; false if it is gone.
    fn on_brush(&self, id: u64, change: impl FnOnce(&mut State, (usize, usize)) -> bool) -> bool {
        let mut st = self.shared.lock();
        st.brush_place(id).is_some_and(|at| change(&mut st, at))
    }

    /// `change` made to the set of number `id` where it is; false if it is gone.
    fn on_set(&self, id: u64, change: impl FnOnce(&mut State, usize) -> bool) -> bool {
        let mut st = self.shared.lock();
        st.set_place(id).is_some_and(|at| change(&mut st, at))
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The brush of number `brush` as it is now, and where; none if it is gone.
    pub fn brush_by_id(&self, brush: u64) -> Option<BrushInfo> {
        let st = self.shared.lock();
        st.brush_info(st.brush_place(brush)?)
    }

    /// Chooses the brush the current tool uses.
    pub fn select_brush_by_id(&self, brush: u64) -> bool {
        self.choose_brush(|st| st.brush_place(brush))
    }

    /// The brush last chosen in set `set`, or its first brush if none has been or that one is gone;
    /// none for a set with no brushes. A set opened in the library, tapped or rested on by a dragged
    /// brush, makes it the current tool's brush at once, so the brush shown highlighted is always
    /// the one in use (as the original keeps one brush per set, the first until one is chosen).
    pub fn brush_set_choice_by_id(&self, set: u64) -> Option<BrushInfo> {
        let st = self.shared.lock();
        let s = st.set_place(set)?;
        let count = st.library.get(s)?.brushes.len();
        st.brush_info((s, st.set_choice(s).filter(|&i| i < count).unwrap_or(0)))
    }

    /// Pins a brush in the Recent set (out of the brushes that give way), or unpins it (back among
    /// them as the latest). Whether that changed it.
    pub fn pin_recent_brush_by_id(&self, brush: u64, pinned: bool) -> bool {
        self.on_brush(brush, |st, at| st.pin_recent_brush(at, pinned))
    }

    /// Takes a brush out of the Recent set, pinned or not. False if it wasn't there.
    pub fn clear_recent_brush_by_id(&self, brush: u64) -> bool {
        self.on_brush(brush, State::clear_recent_brush)
    }

    /// The key a QuickMenu button keeps for a brush, session after session (the same for the same
    /// brush), which then follows the brush about the library; 0 if it is gone.
    pub fn quick_brush_key_by_id(&self, brush: u64) -> u64 {
        let mut st = self.shared.lock();
        st.brush_place(brush).map_or(0, |at| st.quick_brush_key(at))
    }

    /// A copy of a brush just above it in its set, numbered after it ("Yarra" gives "Yarra 2", then
    /// "Yarra 3"), the user's own to combine. Whether it was made.
    pub fn duplicate_brush_by_id(&self, brush: u64) -> bool {
        self.on_brush(brush, State::duplicate_brush)
    }

    /// Names a brush, trimmed and at most 256 characters; a name of nothing but spaces leaves it as
    /// it was. Whether it changed.
    pub fn rename_brush_by_id(&self, brush: u64, name: String) -> bool {
        self.on_brush(brush, |st, at| st.rename_brush(at, &name))
    }

    /// A brush back to how it came with the app, keeping its name, reset point and slider places.
    /// Whether it changed (see [`Self::brush_resettable`]).
    pub fn reset_brush_by_id(&self, brush: u64) -> bool {
        self.on_brush(brush, State::reset_brush)
    }

    /// Removes a brush; a tool that used it takes the one now in its place.
    pub fn delete_brush_by_id(&self, brush: u64) -> bool {
        self.on_brush(brush, State::delete_brush)
    }

    /// Brush `second` becomes brush `first`'s second (a dual brush: two strokes along the same
    /// path): it leaves their set, `first` keeping its place, and a tool that used either uses the
    /// dual brush. False if they aren't two brushes of one set, or can't be combined (see
    /// [`Self::combine_refusal_by_id`]).
    pub fn combine_brushes_by_id(&self, first: u64, second: u64) -> bool {
        let mut st = self.shared.lock();
        match st.brush_places(&[first, second]) {
            Some((set, places)) => matches!(places[..], [a, b] if st.combine_brushes(set, a, b)),
            None => false,
        }
    }

    /// Why brushes `first` and `second`, both picked in one set, can't be combined, in words to show;
    /// none when they can be. A combined brush takes no other until it is uncombined, and a brush
    /// the app comes with none until it is duplicated (the copy is the user's own).
    pub fn combine_refusal_by_id(&self, first: u64, second: u64) -> Option<String> {
        let st = self.shared.lock();
        let (set, places) = st.brush_places(&[first, second])?;
        let &[a, b] = &places[..] else { return None };
        st.combine_refusal(set, a, b)
    }

    /// A dual brush comes apart: its second goes back into the set just below it. False if it isn't
    /// a dual brush.
    pub fn uncombine_brush_by_id(&self, brush: u64) -> bool {
        self.on_brush(brush, State::uncombine_brush)
    }

    /// Brushes `brushes` of one set dragged together and let go `over` that, in set `onto`: moved or
    /// copied where [`crate::brush_drop_place`] puts them. Where the brushes at `kept` (those whose
    /// sample strokes an app holds, by place) are now: every one of them that is a brush, and each
    /// copy made of one (see [`BrushPlaceChange`]), so that the app moves its pictures with their
    /// brushes and draws none again. None if nothing moved or was copied (one of them, or the set,
    /// gone among the reasons).
    pub fn drop_brushes_by_id(
        &self,
        brushes: Vec<u64>,
        over: BrushDropOver,
        onto: u64,
        kept: Vec<BrushPlace>,
    ) -> Option<Vec<BrushPlaceChange>> {
        let mut st = self.shared.lock();
        let (from, places) = st.brush_places(&brushes)?;
        let set = u32::try_from(st.set_place(onto)?).ok()?;
        // (the set where it is now, whatever its place was as the app drew it)
        let over = match over {
            BrushDropOver::OnSet { .. } => BrushDropOver::OnSet { set },
            BrushDropOver::OnBrush { index, lower, .. } => BrushDropOver::OnBrush { set, index, lower },
            BrushDropOver::InList { count, .. } => BrushDropOver::InList { set, count },
        };
        st.drop_brushes_over(from, places, over, kept)
    }

    /// A new plain round brush at the top of set `set`, chosen for the current tool: its number, or
    /// none if the set is gone.
    pub fn new_brush_by_id(&self, set: u64) -> Option<u64> {
        let mut st = self.shared.lock();
        let at = st.set_place(set)?;
        st.new_brush(at).then(|| st.brush_id((at, 0)))
    }

    /// Names a set, trimmed and at most 256 characters. False if it is gone or the name is blank.
    pub fn rename_brush_set_by_id(&self, set: u64, name: String) -> bool {
        self.on_set(set, |st, at| st.rename_brush_set(at, &name))
    }

    /// Gives a set one of the set icons.
    pub fn set_brush_set_icon_by_id(&self, set: u64, icon: u32) -> bool {
        self.on_set(set, |st, at| st.set_brush_set_icon(at, icon))
    }

    /// A copy of a set (its brushes as they are) just above it; the copy's place.
    pub fn duplicate_brush_set_by_id(&self, set: u64) -> Option<u32> {
        let mut st = self.shared.lock();
        let at = st.set_place(set)?;
        st.duplicate_brush_set(at).then(|| u32::try_from(at).ok()).flatten()
    }

    /// Removes a set and its brushes; the last one too, leaving the library with none.
    pub fn delete_brush_set_by_id(&self, set: u64) -> bool {
        self.on_set(set, State::delete_brush_set)
    }

    /// Moves a set to place `to` (counted without it there), its brushes with it; a tool that used
    /// one of them keeps it.
    pub fn move_brush_set_by_id(&self, set: u64, to: u32) -> bool {
        self.on_set(set, |st, at| st.move_brush_set(at, to as usize))
    }

    /// A brush as a brush file.
    pub fn brush_as_file_by_id(&self, brush: u64) -> Option<Vec<u8>> {
        self.write_brush_into(Vec::new(), brush)?.ok()
    }

    /// A brush written as a brush file at `path` (whole, or not at all).
    pub fn write_brush_file_by_id(&self, brush: u64, path: String) -> Result<(), MobileError> {
        crate::brush_files::write_file(&path, |out| {
            self.write_brush_into(out, brush).unwrap_or_else(|| Err(std::io::ErrorKind::NotFound.into()))
        })
    }
}

/// The same by place, as the core's own tests ask.
#[cfg(test)]
impl CanvasSession {
    pub(crate) fn brush_set_choice(&self, set: u32) -> Option<BrushInfo> {
        self.brush_set_choice_by_id(self.set_id(set))
    }

    pub(crate) fn pin_recent_brush(&self, set: u32, index: u32, pinned: bool) -> bool {
        self.shared.lock().pin_recent_brush((set as usize, index as usize), pinned)
    }

    pub(crate) fn clear_recent_brush(&self, set: u32, index: u32) -> bool {
        self.shared.lock().clear_recent_brush((set as usize, index as usize))
    }

    pub(crate) fn quick_brush_key(&self, set: u32, index: u32) -> u64 {
        self.shared.lock().quick_brush_key((set as usize, index as usize))
    }

    pub(crate) fn duplicate_brush(&self, set: u32, index: u32) -> Option<u32> {
        self.shared.lock().duplicate_brush((set as usize, index as usize)).then_some(index)
    }

    pub(crate) fn rename_brush(&self, set: u32, index: u32, name: String) -> bool {
        self.shared.lock().rename_brush((set as usize, index as usize), &name)
    }

    pub(crate) fn reset_brush(&self, set: u32, index: u32) -> bool {
        self.shared.lock().reset_brush((set as usize, index as usize))
    }

    pub(crate) fn delete_brush(&self, set: u32, index: u32) -> bool {
        self.shared.lock().delete_brush((set as usize, index as usize))
    }

    pub(crate) fn combine_brushes(&self, set: u32, first: u32, second: u32) -> bool {
        self.shared.lock().combine_brushes(set as usize, first as usize, second as usize)
    }

    pub(crate) fn combine_refusal(&self, set: u32, first: u32, second: u32) -> Option<String> {
        self.shared.lock().combine_refusal(set as usize, first as usize, second as usize)
    }

    pub(crate) fn uncombine_brush(&self, set: u32, index: u32) -> bool {
        self.shared.lock().uncombine_brush((set as usize, index as usize))
    }

    /// Dual brush `index` of `set` swaps its two brushes: the second leads (its own settings, and
    /// the colour) and the first follows. False if it isn't a dual brush.
    pub(crate) fn swap_dual_brush(&self, set: u32, index: u32) -> bool {
        let mut st = self.shared.lock();
        let Some(brush) = st.library.get_mut(set as usize).and_then(|e| e.brushes.get_mut(index as usize)) else {
            return false;
        };
        let Some(mut second) = brush.secondary.take() else { return false };
        std::mem::swap(brush, &mut *second);
        brush.secondary = Some(second);
        true
    }

    pub(crate) fn move_brush(&self, set: u32, index: u32, to_set: u32, to_index: u32) -> bool {
        self.move_brushes(set, vec![index], to_set, to_index)
    }

    pub(crate) fn move_brushes(&self, set: u32, indices: Vec<u32>, to_set: u32, to_index: u32) -> bool {
        let indices = indices.iter().map(|&i| i as usize).collect();
        self.shared.lock().move_brushes(set as usize, indices, to_set as usize, to_index as usize).is_some()
    }

    pub(crate) fn copy_brushes(&self, set: u32, indices: Vec<u32>, to_set: u32, to_index: u32) -> bool {
        let indices = indices.iter().map(|&i| i as usize).collect();
        self.shared.lock().copy_brushes(set as usize, indices, to_set as usize, to_index as usize).is_some()
    }

    pub(crate) fn drop_brushes(&self, set: u32, indices: Vec<u32>, to_set: u32, to_index: u32) -> bool {
        let indices = indices.iter().map(|&i| i as usize).collect();
        self.shared.lock().drop_brushes(set as usize, indices, to_set as usize, to_index as usize).is_some()
    }

    pub(crate) fn drop_brushes_over(&self, set: u32, indices: Vec<u32>, over: BrushDropOver) -> bool {
        self.drop_brushes_over_keeping(set, indices, over, Vec::new()).is_some()
    }

    pub(crate) fn drop_brushes_over_keeping(
        &self,
        set: u32,
        indices: Vec<u32>,
        over: BrushDropOver,
        kept: Vec<BrushPlace>,
    ) -> Option<Vec<BrushPlaceChange>> {
        let indices = indices.iter().map(|&i| i as usize).collect();
        self.shared.lock().drop_brushes_over(set as usize, indices, over, kept)
    }

    pub(crate) fn new_brush(&self, set: u32) -> Option<u32> {
        self.shared.lock().new_brush(set as usize).then_some(0)
    }

    pub(crate) fn rename_brush_set(&self, set: u32, name: String) -> bool {
        self.shared.lock().rename_brush_set(set as usize, &name)
    }

    pub(crate) fn duplicate_brush_set(&self, set: u32) -> Option<u32> {
        self.duplicate_brush_set_by_id(self.set_id(set))
    }

    pub(crate) fn delete_brush_set(&self, set: u32) -> bool {
        self.shared.lock().delete_brush_set(set as usize)
    }

    pub(crate) fn move_brush_set(&self, set: u32, to: u32) -> bool {
        self.shared.lock().move_brush_set(set as usize, to as usize)
    }

    pub(crate) fn brush_as_file(&self, set: u32, index: u32) -> Option<Vec<u8>> {
        self.brush_as_file_by_id(self.shared.lock().brush_id((set as usize, index as usize)))
    }

    pub(crate) fn write_brush_file(&self, set: u32, index: u32, path: String) -> Result<(), MobileError> {
        self.write_brush_file_by_id(self.shared.lock().brush_id((set as usize, index as usize)), path)
    }

    pub(crate) fn brush_set_as_file(&self, set: u32) -> Option<Vec<u8>> {
        self.brush_set_as_file_by_id(self.set_id(set))
    }

    pub(crate) fn open_brush_library(&self, index: u32) -> bool {
        self.open_brush_library_by_id(self.library_id(index))
    }

    pub(crate) fn rename_brush_library(&self, index: u32, name: String) -> bool {
        self.rename_brush_library_by_id(self.library_id(index), name)
    }

    pub(crate) fn duplicate_brush_library(&self, index: u32) -> Option<u32> {
        self.duplicate_brush_library_by_id(self.library_id(index))
    }

    pub(crate) fn delete_brush_library(&self, index: u32) -> bool {
        self.delete_brush_library_by_id(self.library_id(index))
    }

    fn set_id(&self, set: u32) -> u64 {
        self.shared.lock().library.get(set as usize).map_or(0, |set| set.id)
    }

    fn library_id(&self, index: u32) -> u64 {
        self.brush_libraries().get(index as usize).map_or(0, |library| library.id)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use super::*;

    /// A library of three sets of four brushes, every name its own ("B 1.2").
    fn library() -> Arc<CanvasSession> {
        let s = CanvasSession::new(64, 64);
        while s.delete_brush_set(0) {}
        for set in (0..3).rev() {
            s.new_brush_set();
            assert!(s.rename_brush_set(0, format!("Set {set}")));
            for index in (0..4).rev() {
                assert_eq!(s.new_brush(0), Some(0));
                assert!(s.rename_brush(0, 0, format!("B {set}.{index}")));
            }
        }
        s
    }

    /// Every brush's name by its number, a combined one's second not among them.
    fn named(s: &CanvasSession) -> BTreeMap<u64, String> {
        let brushes = s.brush_library().into_iter().flat_map(|set| set.brushes);
        brushes.map(|b| (b.id, b.name)).collect()
    }

    fn sets(s: &CanvasSession) -> Vec<(u64, String)> {
        s.brush_library().into_iter().map(|set| (set.id, set.name)).collect()
    }

    /// What can land in the library while a brush's menu or question is open.
    fn meanwhile() -> Vec<(&'static str, fn(&CanvasSession))> {
        vec![
            ("nothing", |_| ()),
            ("a set joins at the top", |s| _ = s.new_brush_set()),
            ("a brush joins its set", |s| _ = s.new_brush(1)),
            ("the one above is deleted", |s| assert!(s.delete_brush(1, 0))),
            ("the one above is copied", |s| _ = s.duplicate_brush(1, 0)),
            ("it is copied itself", |s| _ = s.duplicate_brush(1, 1)),
            ("the set above is deleted", |s| assert!(s.delete_brush_set(0))),
            ("its set is copied", |s| _ = s.duplicate_brush_set(1)),
            ("its set is moved", |s| assert!(s.move_brush_set(1, 2))),
            ("it is moved", |s| assert!(s.move_brush(1, 1, 2, 3))),
            ("one is dragged past it", |s| assert!(s.move_brush(1, 3, 1, 0))),
        ]
    }

    /// Whatever lands between a brush's menu opening and what is picked in it, the brush changed is
    /// the one the menu was opened on, and no other; asked again, a delete takes nothing.
    #[test]
    fn what_is_asked_of_a_brush_reaches_it_wherever_it_has_gone() {
        for (what, change) in meanwhile() {
            let s = library();
            let id = s.brush_library()[1].brushes[1].id;
            change(&s);
            let before = named(&s);
            assert_eq!(before.get(&id).map(String::as_str), Some("B 1.1"), "{what}");
            assert!(s.rename_brush_by_id(id, "Mine".into()), "{what}");
            let mut renamed = before.clone();
            renamed.insert(id, "Mine".into());
            assert_eq!(named(&s), renamed, "{what}: renamed");
            assert!(s.select_brush_by_id(id) && s.current_brush().id == id, "{what}: chosen");
            assert!(s.duplicate_brush_by_id(id), "{what}: copied");
            let copied = named(&s);
            assert_eq!(copied.len(), before.len() + 1, "{what}: a copy has a number of its own");
            assert!(copied.iter().any(|(at, name)| !before.contains_key(at) && name == "Mine 2"), "{what}: {copied:?}");
            assert!(s.delete_brush_by_id(id), "{what}: deleted");
            let left = named(&s);
            assert!(!left.contains_key(&id) && left.len() == copied.len() - 1, "{what}: {left:?}");
            // asked again (a delete tapped twice, the first waiting for a save): gone, nothing changed
            assert!(!s.delete_brush_by_id(id) && !s.rename_brush_by_id(id, "Other".into()), "{what}: gone");
            assert!(!s.select_brush_by_id(id) && !s.reset_brush_by_id(id) && !s.duplicate_brush_by_id(id), "{what}");
            assert!(!s.pin_recent_brush_by_id(id, true) && s.quick_brush_key_by_id(id) == 0, "{what}: gone");
            assert!(s.brush_as_file_by_id(id).is_none(), "{what}: gone");
            assert_eq!(named(&s), left, "{what}: nothing changed");
        }
    }

    /// The same of a set: its rename, icon, new brush, copy and delete are its own.
    #[test]
    fn what_is_asked_of_a_set_reaches_it_wherever_it_has_gone() {
        for (what, change) in meanwhile() {
            let s = library();
            let id = s.brush_library()[1].id;
            change(&s);
            let before = sets(&s);
            let at = before.iter().position(|set| *set == (id, "Set 1".to_owned())).expect(what);
            assert!(s.rename_brush_set_by_id(id, "Mine".into()), "{what}");
            assert!(s.set_brush_set_icon_by_id(id, 7), "{what}");
            let made = s.new_brush_by_id(id).expect(what);
            let now = s.brush_library();
            assert_eq!((now[at].name.as_str(), now[at].icon, now[at].brushes[0].id), ("Mine", 7, made), "{what}");
            assert_eq!(now.iter().filter(|set| set.name == "Mine" || set.icon == 7).count(), 1, "{what}");
            assert_eq!(s.brush_set_choice_by_id(id).map(|b| b.id), Some(made), "{what}");
            // the copy goes in its place, with numbers of its own, its brushes too
            assert_eq!(s.duplicate_brush_set_by_id(id), Some(at as u32), "{what}");
            let now = s.brush_library();
            assert!(now[at].id != id && now[at + 1].id == id, "{what}");
            assert_eq!(named(&s).len(), now.iter().map(|set| set.brushes.len()).sum::<usize>(), "{what}");
            assert!(s.move_brush_set_by_id(id, 0) && s.brush_library()[0].id == id, "{what}");
            assert!(s.delete_brush_set_by_id(id), "{what}");
            let left = sets(&s);
            assert!(left.len() == before.len() && left.iter().all(|set| set.0 != id), "{what}: {left:?}");
            assert!(!s.delete_brush_set_by_id(id) && !s.rename_brush_set_by_id(id, "Other".into()), "{what}: gone");
            assert!(!s.move_brush_set_by_id(id, 0) && s.new_brush_by_id(id).is_none(), "{what}: gone");
            assert_eq!(sets(&s), left, "{what}: nothing changed");
        }
    }

    /// Brushes let go on a set land in that one though a set joined above as they were dragged, and
    /// one of them gone leaves the others where they are. Combining is of the two picked.
    #[test]
    fn a_drop_and_a_combine_are_of_the_brushes_and_the_set_seen() {
        let s = library();
        let seen = s.brush_library();
        let (dragged, onto) = (vec![seen[0].brushes[1].id, seen[0].brushes[2].id], seen[2].id);
        s.new_brush_set();
        let over = BrushDropOver::OnSet { set: 2 };
        assert!(s.drop_brushes_by_id(dragged.clone(), over, onto, Vec::new()).is_some());
        let names = |set: usize| s.brush_library()[set].brushes.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(3), ["B 0.1", "B 0.2", "B 2.0", "B 2.1", "B 2.2", "B 2.3"]);
        assert_eq!(names(2), ["B 1.0", "B 1.1", "B 1.2", "B 1.3"]);
        // the two to combine, one above them deleted meanwhile
        let (first, second) = (seen[1].brushes[1].id, seen[1].brushes[2].id);
        assert!(s.delete_brush_by_id(seen[1].brushes[0].id));
        assert_eq!(s.combine_refusal_by_id(first, second), None);
        assert!(s.combine_brushes_by_id(first, second));
        assert_eq!(names(2), ["B 1.1", "B 1.3"]);
        assert!(s.uncombine_brush_by_id(first));
        assert_eq!(names(2), ["B 1.1", "B 1.2", "B 1.3"]);
        assert!(!s.combine_brushes_by_id(first, second), "the second it became is a brush of its own");
        // one of two dragged deleted: neither lands
        assert!(s.delete_brush_by_id(dragged[0]));
        assert!(s.drop_brushes_by_id(dragged, over, onto, Vec::new()).is_none());
        assert!(s.drop_brushes_by_id(Vec::new(), over, onto, Vec::new()).is_none());
    }

    /// Numbers are each one brush's however the library is changed: no two share one, and one gone
    /// never comes back as another's.
    #[test]
    fn no_two_brushes_share_a_number_whatever_is_done() {
        let s = library();
        let mut names: BTreeMap<u64, String> = BTreeMap::new();
        let mut gone: BTreeSet<u64> = BTreeSet::new();
        let mut at = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = |n: u32| {
            at = at.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            ((at >> 33) as u32) % n.max(1)
        };
        for step in 0..400 {
            let count = s.brush_library().len() as u32;
            let (set, to) = (next(count), next(count));
            let brushes = s.brush_library()[set as usize].brushes.len() as u32;
            let (i, j) = (next(brushes), next(brushes));
            match next(11) {
                0 => _ = s.duplicate_brush(set, i),
                1 => _ = s.delete_brush(set, i),
                2 => _ = s.move_brush(set, i, to, j),
                3 => _ = s.drop_brushes(set, vec![i, j], to, 0),
                4 => _ = s.combine_brushes(set, i, j),
                5 => _ = s.uncombine_brush(set, i),
                6 => _ = s.new_brush(set),
                7 if count < 8 => _ = s.duplicate_brush_set(set),
                8 if count > 2 => _ = s.delete_brush_set(set),
                9 => _ = s.move_brush_set(set, to),
                10 => _ = s.restore_shipped_brushes(),
                _ => _ = s.new_brush_set(),
            }
            if step % 100 == 99 {
                // a big library to go through makes the rest slow
                while s.brush_library().len() > 6 {
                    s.delete_brush_set(6);
                }
            }
            let held: Vec<_> = s.brush_library().into_iter().flat_map(|set| set.brushes).collect();
            let now = named(&s);
            assert_eq!(now.len(), held.len(), "step {step}");
            assert!(!now.contains_key(&0) && now.keys().all(|id| !gone.contains(id)), "step {step}");
            for (id, name) in &names {
                match now.get(id) {
                    Some(same) => assert_eq!(same, name, "step {step}"),
                    None => _ = gone.insert(*id),
                }
            }
            names = now;
        }
    }

    /// The studio left open as another library comes into use has no brush any more: its edits and
    /// its Cancel reach none of that library's, whichever is in its place there.
    #[test]
    fn the_studio_changes_no_brush_of_another_library() {
        let dir = std::env::temp_dir().join(format!("pc-numbers-studio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = CanvasSession::new(64, 64);
        s.open_brushes(dir.to_string_lossy().into_owned());
        let copy = s.duplicate_brush_library(0).unwrap();
        assert!(s.select_brush(0, 1));
        s.studio_begin();
        assert!(s.studio_name_reaches("Edited"), "open on its brush");
        assert!(s.open_brush_library(copy));
        let before = named(&s);
        assert!(!s.studio_name_reaches("Edited too"));
        s.studio_end(false);
        assert_eq!(named(&s), before);
        // and back in its own, the brush there is as the studio left it
        assert!(s.open_brush_library(0));
        assert_eq!(s.brush_library()[0].brushes[1].name, "Edited");
        let _ = std::fs::remove_dir_all(&dir);
    }

    impl CanvasSession {
        /// Whether a name given in the studio reaches a brush of the library.
        fn studio_name_reaches(&self, name: &str) -> bool {
            self.set_studio_name(name.to_owned());
            named(self).values().any(|n| n == name)
        }
    }

    /// A library's delete, asked as one is copied above it, takes the one asked about; asked again it
    /// takes none, one made since among them (which doesn't get its number).
    #[test]
    fn a_librarys_number_is_never_anothers() {
        let dir = std::env::temp_dir().join(format!("pc-numbers-libraries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = CanvasSession::new(64, 64);
        s.open_brushes(dir.to_string_lossy().into_owned());
        for name in ["One", "Two"] {
            let at = s.new_brush_library().unwrap();
            assert!(s.rename_brush_library(at, name.into()));
        }
        let names = || s.brush_libraries().into_iter().skip(1).map(|l| l.name).collect::<Vec<_>>();
        let two = s.brush_libraries()[2].id;
        assert!(s.duplicate_brush_library(1).is_some());
        assert_eq!(names(), ["One", "One 2", "Two"]);
        assert!(s.rename_brush_library_by_id(two, "Second".into()));
        assert!(s.open_brush_library_by_id(two) && s.brush_libraries()[3].current);
        assert!(s.delete_brush_library_by_id(two));
        assert_eq!(names(), ["One", "One 2"]);
        let made = s.new_brush_library().unwrap();
        assert!(s.brush_libraries().iter().all(|l| l.id != two), "made since, it has a number of its own");
        assert!(!s.delete_brush_library_by_id(two) && !s.rename_brush_library_by_id(two, "Gone".into()));
        assert!(!s.open_brush_library_by_id(two) && s.duplicate_brush_library_by_id(two).is_none());
        assert_eq!(s.brush_libraries().len() as u32, made + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ids that would share a number (an index changed by hand) aren't taken for libraries: a delete of one
    /// would take the other's files.
    #[test]
    fn two_libraries_never_share_a_number() {
        let dir = std::env::temp_dir().join(format!("pc-numbers-ids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = || {
            let s = CanvasSession::new(64, 64);
            s.open_brushes(dir.to_string_lossy().into_owned());
            s
        };
        assert!(open().new_brush_library().is_some());
        let index = dir.join("libraries.json");
        let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        let list = kept["libraries"].as_array_mut().unwrap();
        let entry = list.iter().find(|e| e["id"] == "lib-1").unwrap().clone();
        for id in ["lib-01", "lib-0", "lib-+1", "lib-"] {
            let mut entry = entry.clone();
            entry["id"] = id.into();
            list.push(entry);
        }
        std::fs::write(&index, kept.to_string()).unwrap();
        assert_eq!(open().brush_libraries().iter().map(|l| l.id).collect::<Vec<_>>(), [1, 2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A set written as a file while another joins above it holds its own brushes, not those of the
    /// set now in its place; one of its brushes deleted meanwhile, no file is made.
    #[test]
    fn a_set_written_as_the_library_changes_holds_its_own_brushes() {
        let write = |change: fn(&CanvasSession)| {
            let s = library();
            let id = s.brush_library()[1].id;
            let (name, brushes) = s.set_name_and_brushes(id).unwrap();
            let changed = std::cell::Cell::new(false);
            struct Out<'a>(Vec<u8>, &'a dyn Fn());
            impl std::io::Write for Out<'_> {
                fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                    self.1();
                    self.0.extend_from_slice(bytes);
                    Ok(bytes.len())
                }
                fn flush(&mut self) -> std::io::Result<()> {
                    Ok(())
                }
            }
            // the change lands once, as the first brush's bytes are written
            let land = || {
                if !changed.replace(true) {
                    change(&s);
                }
            };
            let written = s.write_set_into(Out(Vec::new(), &land), &brushes, &name, 1, &Default::default());
            assert!(changed.get());
            written.map(|out| out.0)
        };
        let file = write(|s| _ = s.new_brush_set()).unwrap();
        let (name, brushes) = procraft_engine::brushfile::read_set(&file).unwrap();
        assert_eq!(name, "Set 1");
        assert_eq!(brushes.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["B 1.0", "B 1.1", "B 1.2", "B 1.3"]);
        assert!(write(|s| assert!(s.delete_brush(1, 3))).is_err());
    }

    /// With 2,000 brushes, listing the library and changing one of them stay as quick as they were
    /// by place (numbers printed; the bounds many times what they take, for a loaded PC).
    #[test]
    fn two_thousand_brushes_are_listed_and_changed_quickly() {
        let s = CanvasSession::new(64, 64);
        while s.brush_library().iter().map(|set| set.brushes.len()).sum::<usize>() < 2000 {
            s.duplicate_brush_set(0);
        }
        let timed = |f: &dyn Fn()| {
            let mut took: Vec<f64> = (0..21)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            took.sort_by(f64::total_cmp);
            took[10]
        };
        let last = s.brush_library().last().and_then(|set| set.brushes.last().cloned()).unwrap();
        let listed = timed(&|| assert!(!s.brush_library().is_empty()));
        let by_place = timed(&|| {
            assert!(s.pin_recent_brush(last.set, last.index, true) && s.clear_recent_brush(last.set, last.index))
        });
        let by_number =
            timed(&|| assert!(s.pin_recent_brush_by_id(last.id, true) && s.clear_recent_brush_by_id(last.id)));
        eprintln!(
            "2000 BRUSHES listed {listed:.0} us, pinned and cleared by place {by_place:.2} us, by number {by_number:.2} us"
        );
        assert!(listed < 50_000.0 && by_number < 2_000.0, "{listed} / {by_number}");
    }
}
