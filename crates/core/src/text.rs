//! Text layers: text added and edited where it sits. The app lays the text out and draws it into
//! the layer's pixels; the layer keeps the text so it can be edited again, until it is rasterized.
//! An edit is one undo step, back to the text and the pixels as it began. Inside an edit, each
//! drag of a side of its box (its width) is a step of its own while the edit lasts.

use procraft_engine::document::{Document, LayerId, LayerText, TextAlign, TextRun};
use procraft_engine::geom::{Affine, IRect, Vec2};

use crate::text_runs::{self, TextStyleChange, Typing};
use crate::{CanvasSession, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TextAlignment {
    Left,
    Center,
    Right,
    Justify,
}

/// A text layer's text and how it looks.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextInfo {
    pub text: String,
    /// The typeface's family and style names.
    pub font: String,
    pub style: String,
    /// Letter height, canvas pixels.
    pub size: f32,
    /// Fractions of the size, -1..1.
    pub kerning: f32,
    pub tracking: f32,
    pub leading: f32,
    pub baseline: f32,
    pub opacity: f32,
    pub align: TextAlignment,
    pub underline: bool,
    pub outline: bool,
    pub vertical: bool,
    pub all_caps: bool,
    /// sRGB 0..1.
    pub r: f32,
    pub g: f32,
    pub b: f32,
    /// The box's top left corner, canvas pixels, and the width it wraps at (0: no wrapping).
    pub x: f32,
    pub y: f32,
    pub width: f32,
    /// The look of each stretch of the text in turn, covering it all, when it isn't one look
    /// throughout (the look above is then the first's); none when it is. The alignment, the
    /// leading, upper case and running down are the whole text's.
    pub runs: Vec<TextRunInfo>,
}

/// A stretch of text in a look of its own (see [`TextInfo::runs`]): how many characters it covers
/// (as the core counts them) and its look.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextRunInfo {
    pub len: u32,
    pub font: String,
    pub style: String,
    pub size: f32,
    pub kerning: f32,
    pub tracking: f32,
    pub baseline: f32,
    pub opacity: f32,
    pub underline: bool,
    pub outline: bool,
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl From<&TextRun> for TextRunInfo {
    fn from(r: &TextRun) -> Self {
        TextRunInfo {
            len: r.len,
            font: r.font.clone(),
            style: r.style.clone(),
            size: r.size,
            kerning: r.kerning,
            tracking: r.tracking,
            baseline: r.baseline,
            opacity: r.opacity,
            underline: r.underline,
            outline: r.outline,
            r: r.color[0],
            g: r.color[1],
            b: r.color[2],
        }
    }
}

impl From<TextRunInfo> for TextRun {
    fn from(r: TextRunInfo) -> Self {
        TextRun {
            len: r.len,
            font: r.font,
            style: r.style,
            size: r.size,
            kerning: r.kerning,
            tracking: r.tracking,
            baseline: r.baseline,
            opacity: r.opacity,
            underline: r.underline,
            outline: r.outline,
            color: [r.r, r.g, r.b],
        }
    }
}

impl TextInfo {
    /// Each stretch of the text in its look, in order, covering it all (one when it keeps none).
    pub(crate) fn each_run(&self) -> Vec<TextRun> {
        LayerText::from(self.clone()).runs()
    }
}

impl From<&LayerText> for TextInfo {
    fn from(t: &LayerText) -> Self {
        TextInfo {
            text: t.text.clone(),
            font: t.font.clone(),
            style: t.style.clone(),
            size: t.size,
            kerning: t.kerning,
            tracking: t.tracking,
            leading: t.leading,
            baseline: t.baseline,
            opacity: t.opacity,
            align: match t.align {
                TextAlign::Left => TextAlignment::Left,
                TextAlign::Center => TextAlignment::Center,
                TextAlign::Right => TextAlignment::Right,
                TextAlign::Justify => TextAlignment::Justify,
            },
            underline: t.underline,
            outline: t.outline,
            vertical: t.vertical,
            all_caps: t.all_caps,
            r: t.color[0],
            g: t.color[1],
            b: t.color[2],
            x: t.origin[0],
            y: t.origin[1],
            width: t.width,
            runs: t.runs.iter().map(TextRunInfo::from).collect(),
        }
    }
}

impl From<TextInfo> for LayerText {
    fn from(t: TextInfo) -> Self {
        LayerText {
            text: t.text,
            font: t.font,
            style: t.style,
            size: t.size,
            kerning: t.kerning,
            tracking: t.tracking,
            leading: t.leading,
            baseline: t.baseline,
            opacity: t.opacity,
            align: match t.align {
                TextAlignment::Left => TextAlign::Left,
                TextAlignment::Center => TextAlign::Center,
                TextAlignment::Right => TextAlign::Right,
                TextAlignment::Justify => TextAlign::Justify,
            },
            underline: t.underline,
            outline: t.outline,
            vertical: t.vertical,
            all_caps: t.all_caps,
            color: [t.r, t.g, t.b],
            origin: [t.x, t.y],
            width: t.width,
            runs: t.runs.into_iter().map(TextRun::from).collect(),
            // (where a transform has the text is its layer's: kept by those changing it)
            transform: procraft_engine::document::TEXT_UNMOVED,
        }
    }
}

/// How many finished text edits are remembered for undo and redo to edit again, and how many
/// width changes inside an edit.
const TEXT_STEPS_KEPT: usize = 256;

/// A side of the text box, whose dot is dragged to change its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TextSide {
    Left,
    Right,
}

/// What a drag takes of the letters chosen: the handle at their start (on its line's top) or at
/// their end (on its line's foot), or with none chosen the caret's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TextHandle {
    Start,
    End,
    Caret,
}

/// What a press takes of the text being edited: a handle of the letters chosen (or the caret), a
/// side's dot, the text itself, or nothing of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TextPress {
    Handle { handle: TextHandle },
    Side { side: TextSide },
    Text,
    Outside,
}

/// The name of a change to the box's width, undone inside the edit.
const WIDTH_STEP: &str = "Transform";
/// The narrowest a side's drag makes the box: a letter or so (the text's size).
const NARROWEST: f32 = 1.0;

/// Text being edited: its layer, the document as the edit began, the changes to its box's width
/// made since (to undo and redo one at a time while it lasts; the edit's one step takes them all
/// once it ends), a side being dragged, and what is typed (where, in which look).
pub(crate) struct TextEdit {
    layer: LayerId,
    pub(crate) before: Document,
    steps: Vec<WidthStep>,
    undone: Vec<WidthStep>,
    side: Option<SideDrag>,
    handle: Option<HandleDrag>,
    typing: Typing,
}

impl TextEdit {
    /// Whether a width change can be undone (`undo`) or redone inside the edit.
    pub(crate) fn has_step(&self, undo: bool) -> bool {
        !if undo { &self.steps } else { &self.undone }.is_empty()
    }
}

/// A change to the box's width: its left (canvas pixels) and its width (0: as wide as the text),
/// before and after.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WidthStep {
    before: (f32, f32),
    after: (f32, f32),
}

/// A side being dragged: which, the canvas point the drag began at, and the box then: its left,
/// its width as laid out and as kept (0: as wide as the text).
#[derive(Clone, Copy, Debug)]
struct SideDrag {
    side: TextSide,
    from: Vec2,
    x: f32,
    laid: f32,
    kept: f32,
}

/// A handle being dragged: which, how far from the point pressed to the middle of the line it
/// stands on (the text's own space: the letters are found from there, not under the finger), and
/// the end of the letters chosen that stays.
#[derive(Clone, Copy, Debug)]
struct HandleDrag {
    handle: TextHandle,
    off: Vec2,
    fixed: usize,
}

/// The caret's line at place `index` of `info`: its top and foot, in the text's own space.
fn caret_line(info: &TextInfo, index: usize) -> Option<(Vec2, Vec2)> {
    let [x, top, foot] = <[f32; 3]>::try_from(crate::text_draw::text_caret(info.clone(), index as u32)).ok()?;
    Some((Vec2::new(x, top), Vec2::new(x, foot)))
}

/// How far `p` is from the line between `a` and `b`.
fn off_line(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (along, to) = (b - a, p - a);
    let long = along.x * along.x + along.y * along.y;
    let t = if long > 0.0 { ((to.x * along.x + to.y * along.y) / long).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(Vec2::new(a.x + along.x * t, a.y + along.y * t))
}

/// How the text being edited's own space lies on the window: where a transform has it, then
/// through the view.
fn text_on_window(st: &State, layer: LayerId) -> Affine {
    text_matrix(st, layer).then(st.view.map_or(Affine::IDENTITY, |v| v.to_screen()))
}

/// Window pixel (`x`, `y`) on the canvas, through the view (as [`CanvasSession::view_matrix`]
/// gives it).
fn on_canvas(st: &State, x: f32, y: f32) -> Option<Vec2> {
    let m = st.view.map_or(Affine::IDENTITY, |v| v.to_screen());
    m.inverse().map(|m| m.apply(Vec2::new(x, y))).filter(|p| p.is_finite())
}

/// How text layer `layer`'s own space (where its box and letters are laid out) lies on the
/// canvas: as a transform left it, still text; the identity for text never turned or scaled, or
/// another layer.
pub(crate) fn text_matrix(st: &State, layer: LayerId) -> Affine {
    st.doc.layer(layer).and_then(|l| l.text.as_ref()).map_or(Affine::IDENTITY, LayerText::matrix)
}

/// Canvas point `p` in text layer `layer`'s own space.
fn into_text(st: &State, layer: LayerId, p: Vec2) -> Option<Vec2> {
    text_matrix(st, layer).inverse().map(|m| m.apply(p)).filter(|p| p.is_finite())
}

/// Window pixel (`x`, `y`) in the own space of the text being edited (through the view, then back
/// through where a transform has the text).
fn on_text(st: &State, x: f32, y: f32) -> Option<Vec2> {
    let layer = st.text_edit.as_ref()?.layer;
    into_text(st, layer, on_canvas(st, x, y)?)
}

/// The text layer a touch on a text layer that lifted at window pixel (`x`, `y`) edits: the
/// current layer, when its text's box holds the point; else the top layer shown whose text's box
/// holds it; none when no text is there.
pub(crate) fn text_under(st: &State, x: f32, y: f32) -> Option<LayerId> {
    let at = on_canvas(st, x, y)?;
    let holds = |id: LayerId| {
        let Some(text) = st.doc.layer(id).and_then(|l| l.text.as_ref()) else { return false };
        let Ok([left, top, width, height]) = <[f32; 4]>::try_from(crate::text_draw::text_box(TextInfo::from(text)))
        else {
            return false;
        };
        // in the text's own space: its box turned and scaled with it
        let Some(p) = into_text(st, id, at) else { return false };
        p.x >= left && p.x <= left + width && p.y >= top && p.y <= top + height
    };
    let current = st.doc.current();
    if holds(current) {
        return Some(current);
    }
    st.doc.layers().iter().rev().map(|l| l.id).find(|id| *id != current && st.doc.in_picture(*id) && holds(*id))
}

/// The text being edited, and its layer.
fn edited(st: &State) -> Option<(LayerId, TextInfo)> {
    let layer = st.text_edit.as_ref()?.layer;
    st.doc.layer(layer)?.text.as_ref().map(|t| (layer, TextInfo::from(t)))
}

/// Ends a side's drag: what it changed becomes a step inside the edit.
fn end_side(st: &mut State) {
    let Some(edit) = st.text_edit.as_mut() else { return };
    let Some(drag) = edit.side.take() else { return };
    let Some(now) = st.doc.layer(edit.layer).and_then(|l| l.text.as_ref()) else { return };
    if now.origin[0] != drag.x || now.width != drag.kept {
        edit.steps.push(WidthStep { before: (drag.x, drag.kept), after: (now.origin[0], now.width) });
        let over = edit.steps.len().saturating_sub(TEXT_STEPS_KEPT);
        edit.steps.drain(..over);
        edit.undone.clear();
    }
}

/// New text as it looks on screen whatever the zoom (as measured): letters this many points
/// tall, its box this many points wide, centred across the window this far down it.
const NEW_TEXT_POINTS: f32 = 64.0;
const NEW_TEXT_BOX_POINTS: f32 = 488.448;
const NEW_TEXT_DOWN: f32 = 0.25;

#[uniffi::export]
impl CanvasSession {
    /// `base` (its words and look) placed as new text in a window `width` × `height` pixels,
    /// `density` pixels a point: its letters and box sized so they look the same at any zoom,
    /// the box centred across the window, its middle a quarter of the way down, kept on the
    /// canvas. A view still settling is taken where it is going.
    pub fn new_text_placed(&self, base: TextInfo, width: f32, height: f32, density: f32) -> TextInfo {
        let m = {
            let st = self.shared.lock();
            st.view_motion.as_ref().map(|m| m.to).or(st.view).map_or(Affine::IDENTITY, |v| v.to_screen())
        };
        let [a, b, c, d, e, f] = [m.a, m.b, m.c, m.d, m.e, m.f];
        // canvas pixels a window point, at the view's zoom (turned or not)
        let shown = a.hypot(b).max(1e-6);
        let per_point = density.max(0.1) / shown;
        // the window point the box is centred on, on the canvas
        let det = a * d - b * c;
        let (x, y) = (width / 2.0 - e, height * NEW_TEXT_DOWN - f);
        let (cx, cy) = if det.abs() < 1e-9 { (0.0, 0.0) } else { ((d * x - c * y) / det, (a * y - b * x) / det) };
        let size = NEW_TEXT_POINTS * per_point;
        let box_width = NEW_TEXT_BOX_POINTS * per_point;
        let mut info = TextInfo { size, width: box_width, x: cx - box_width / 2.0, y: 0.0, ..base };
        // in the last text's typeface, style, alignment and direction
        if let Some(style) = self.shared.lock().doc.text_style.clone() {
            let mut look: LayerText = info.into();
            (look.font, look.style, look.align, look.vertical) = (style.font, style.style, style.align, style.vertical);
            info = TextInfo::from(&look);
        }
        let tall = crate::text_draw::text_box(info.clone()).get(3).copied().unwrap_or(size);
        let canvas_height = self.shared.lock().doc.height() as f32;
        info.y = (cy - tall / 2.0).clamp(0.0, (canvas_height - tall).max(0.0));
        info
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Starts editing text: a new text layer above the current one with `info` (`id` none), or
    /// text layer `id`. Returns the layer being edited, or none if `id` isn't a text layer.
    pub fn text_begin(&self, id: Option<u64>, info: TextInfo) -> Option<u64> {
        self.text_end(true);
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle_but_beside();
        let before = st.doc.clone();
        let layer = match id {
            Some(id) => {
                let id = LayerId(id);
                st.doc.layer(id).filter(|l| l.text.is_some() && !st.doc.is_locked(id))?;
                st.doc.set_current(id);
                id
            }
            None if st.doc.has_room(1) => st.doc.add_text_layer(info.into()),
            None => return None,
        };
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.hold_layer(layer);
        }
        // all of it chosen as it begins; what is typed takes the colour chosen now
        let count = st.doc.layer(layer).and_then(|l| l.text.as_ref()).map_or(0, |t| t.text.chars().count());
        let typing = Typing { chosen: (0, count), picked: None, colour: Some(st.color) };
        st.text_edit =
            Some(TextEdit { layer, before, steps: Vec::new(), undone: Vec::new(), side: None, handle: None, typing });
        // a new layer is clear: its first drawing needn't wipe the rest of it
        st.text_drawn = id.is_none().then_some(IRect::EMPTY);
        st.revision += 1;
        self.shared.frame(st);
        Some(layer.0)
    }

    /// Changes the text being edited (one undo step when the edit ends): its words, box and the
    /// whole text's look as `info` has them. Its words changed, the characters kept keep their
    /// looks and those typed take the look where they went (see [`CanvasSession::text_select`]);
    /// otherwise its runs are `info`'s (none: its look above throughout). The text as it now
    /// stands; none when no text is being edited.
    pub fn set_text(&self, info: TextInfo) -> Option<TextInfo> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let edit = st.text_edit.as_mut()?;
        let layer = edit.layer;
        let mut before = st.doc.layer(layer)?.text.clone()?;
        let mut now = LayerText::from(info);
        // where a transform has it stays
        now.transform = before.transform;
        if now.text != before.text {
            // text of one look given another with its words: what it had takes that look too
            if before.runs.is_empty() && now.runs.is_empty() {
                before.set_look(&now.run(0));
            }
            now.set_runs(text_runs::edited(&before, &now.text, &edit.typing));
            // what was picked at the caret has been typed
            edit.typing.picked = None;
        } else {
            let runs = now.runs();
            now.set_runs(runs);
        }
        if st.doc.set_text(layer, now) {
            st.revision += 1;
        }
        edited(st).map(|(_, now)| now)
    }

    /// The characters chosen in the text being edited (`start`..`end`, as the core counts them;
    /// the same for a caret): what is typed next goes there, in the look there. Told after each
    /// change of the text, not before: a change is found against where they were.
    pub fn text_select(&self, start: u32, end: u32) {
        if let Some(edit) = self.shared.lock().text_edit.as_mut() {
            edit.typing.choose(start as usize, end as usize);
        }
    }

    /// The letters chosen by `taps` quick taps at canvas point (`x`, `y`) on the text being
    /// edited (turned and scaled with it, where a transform has it): one puts the caret at the
    /// place nearest it, two choose the word there (the letters between spaces), three all of it.
    /// They are what is chosen from then on (as [`CanvasSession::text_select`] tells): first and
    /// last, as the core counts. None when no text is being edited, or for vertical text.
    pub fn text_tap(&self, x: f32, y: f32, taps: u32) -> Option<Vec<u32>> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let layer = st.text_edit.as_ref()?.layer;
        let p = into_text(st, layer, Vec2::new(x, y))?;
        let edit = st.text_edit.as_mut()?;
        let info = TextInfo::from(st.doc.layer(edit.layer)?.text.as_ref()?);
        let at = crate::text_draw::index_at(&info, p.x, p.y)?;
        let (start, end) = match taps {
            0 | 1 => (at, at),
            2 => crate::text_draw::word_at(&info.text, at),
            _ => (0, info.text.chars().count()),
        };
        edit.typing.choose(start, end);
        Some(vec![start as u32, end as u32])
    }

    /// Changes the look of characters `start`..`end` of the text being edited (as the core counts
    /// them) by `change`; with none chosen (`start` == `end`), the look of what is typed there next
    /// (and the whole text's, while it has no characters). The text as it now stands; none when no
    /// text is being edited.
    pub fn text_restyle(&self, start: u32, end: u32, change: TextStyleChange) -> Option<TextInfo> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let edit = st.text_edit.as_mut()?;
        let layer = edit.layer;
        let mut text = st.doc.layer(layer)?.text.clone()?;
        let count = text.text.chars().count();
        let (start, end) = ((start.min(end) as usize).min(count), (start.max(end) as usize).min(count));
        if start < end {
            text.set_runs(text_runs::restyled(&text.runs(), start, end, &change));
        } else {
            let mut look = match &edit.typing.picked {
                Some(picked) if edit.typing.chosen == (start, start) => picked.clone(),
                _ => text_runs::look_at(&text, start, start),
            };
            change.apply(&mut look);
            // kept as text keeps a look, its numbers in range: the style sheet shows it
            let look = look.sanitized();
            if count == 0 {
                text.set_look(&look);
            }
            edit.typing.chosen = (start, start);
            edit.typing.picked = Some(look);
        }
        if st.doc.set_text(layer, text) {
            st.revision += 1;
        }
        edited(st).map(|(_, now)| now)
    }

    /// The look the style sheet shows for characters `start`..`end` of the text being edited (as
    /// the core counts them): the first one's, underline and outline on only when every one has
    /// them; with none chosen, the look typed there next. Its length is how many are chosen; none
    /// when no text is being edited.
    pub fn text_look(&self, start: u32, end: u32) -> Option<TextRunInfo> {
        let st = self.shared.lock();
        let edit = st.text_edit.as_ref()?;
        let text = st.doc.layer(edit.layer)?.text.as_ref()?;
        let (start, end) = (start.min(end) as usize, start.max(end) as usize);
        let look = match &edit.typing.picked {
            Some(picked) if start == end && edit.typing.chosen == (start, start) => picked.clone(),
            _ => text_runs::look_at(text, start, end),
        };
        Some(TextRunInfo::from(&look))
    }

    /// Draws the text being edited into its layer, here (a caller may run it off its main
    /// thread): only where it was drawn last and where it now reaches (the whole layer the first
    /// time an edit of a text layer already there draws), nothing handed across. A drawing finished after the text changed
    /// again is dropped (the next one draws it). False when no text is being edited.
    pub fn draw_text_into_layer(&self) -> bool {
        self.text_draw_start().is_some_and(|job| self.text_draw_put(job.draw()))
    }

    /// The text being edited, drawn into its layer: premultiplied RGBA8, the canvas's size.
    pub fn put_text_pixels(&self, rgba: Vec<u8>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(layer) = st.text_edit.as_ref().map(|e| e.layer) else { return false };
        let Some(canvas) = st.canvas.as_mut() else { return false };
        canvas.put_layer(layer, rgba);
        self.shared.frame(st);
        true
    }

    /// Ends editing text: `keep` makes the edit one undo step; otherwise the layer goes back to
    /// how it was (a new one goes away). New text left empty goes away too, and an edit that
    /// changed nothing makes no step.
    pub fn text_end(&self, keep: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // the width changes made inside it are all part of its one step
        let Some(TextEdit { layer, before, .. }) = st.text_edit.take() else { return };
        let new = before.layer(layer).is_none();
        let empty = st.doc.layer(layer).and_then(|l| l.text.as_ref()).is_none_or(|t| t.text.trim().is_empty());
        let unchanged = !new && before.layer(layer).map(|l| &l.text) == st.doc.layer(layer).map(|l| &l.text);
        let keep = keep && !(new && empty) && !unchanged;
        if let Some(canvas) = st.canvas.as_mut() {
            if keep {
                canvas.name_next_step(crate::message!("Text editing"));
            }
            canvas.release_layer(keep, keep.then(|| before.clone()));
        }
        if !keep {
            let edited = std::mem::replace(&mut st.doc, before);
            st.doc.keep_ids_from(&edited);
        }
        if keep {
            // new text starts with this look
            st.doc.text_style = st.doc.layer(layer).and_then(|l| l.text.as_ref()).map(LayerText::look);
            // the step made, so undo and redo of it can go back to editing this text
            st.flush();
            if let Some(step) = st.canvas.as_deref().and_then(|c| Some((c.id(), c.undo_step()?))) {
                st.text_steps.push((step, layer));
                let over = st.text_steps.len().saturating_sub(TEXT_STEPS_KEPT);
                st.text_steps.drain(..over);
            }
        }
        st.revision += 1;
        self.shared.frame(st);
    }

    /// The text layer undo would take back to editing first: the next step undone is a finished
    /// text edit, its layer still text. None while text is being edited.
    pub fn text_undo_layer(&self) -> Option<u64> {
        let st = self.shared.lock();
        if st.text_edit.is_some() || st.editor_open() {
            return None;
        }
        let canvas = st.canvas.as_ref()?;
        let step = (canvas.id(), canvas.undo_step()?);
        let layer = st.text_steps.iter().rev().find(|(s, _)| *s == step)?.1;
        st.doc.layer(layer).filter(|l| l.text.is_some() && !st.doc.is_locked(layer)).map(|_| layer.0)
    }

    /// The text layer the next redo brings back, when that step is a finished text edit: after
    /// the redo it is edited again.
    pub fn text_redo_layer(&self) -> Option<u64> {
        let st = self.shared.lock();
        if st.editor_open() {
            return None;
        }
        let canvas = st.canvas.as_ref()?;
        let step = (canvas.id(), canvas.redo_step()?);
        st.text_steps.iter().rev().find(|(s, _)| *s == step).map(|(_, l)| l.0)
    }

    /// The text layer being edited, if any.
    pub fn editing_text(&self) -> Option<u64> {
        self.shared.lock().text_edit.as_ref().map(|e| e.layer.0)
    }

    /// The side of the text box being edited whose dot is within `reach` window pixels of window
    /// pixel (`x`, `y`), the nearer if both are; none when no text is being edited.
    pub fn text_side_at(&self, x: f32, y: f32, reach: f32) -> Option<TextSide> {
        self.text_side_off(x, y).filter(|(_, d)| *d <= reach).map(|(side, _)| side)
    }

    /// What of the letters chosen in the text being edited a press at window pixel (`x`, `y`)
    /// takes, before the box itself: the nearer of their two handles within `reach` window pixels
    /// (whatever the zoom; their dots' middles stand `dot` beyond their lines' ends), or with none
    /// chosen the caret, by its line. None when a side's dot within `side_reach` is nearer (see
    /// [`CanvasSession::text_side_at`]), when no text is being edited, or for vertical text, which
    /// shows neither. The caret takes at most a quarter of the box either way, so that small text
    /// can still be moved by the rest of it.
    pub fn text_handle_at(&self, x: f32, y: f32, reach: f32, side_reach: f32, dot: f32) -> Option<TextHandle> {
        let side = self.text_side_off(x, y).map(|(_, d)| d).filter(|d| *d <= side_reach);
        let st = self.shared.lock();
        let (layer, info) = edited(&st)?;
        let m = text_on_window(&st, layer);
        let at = Vec2::new(x, y);
        let count = info.text.chars().count();
        let (start, end) = st.text_edit.as_ref()?.typing.chosen;
        let (start, end) = (start.min(count), end.min(count));
        let line = |i: usize| caret_line(&info, i).map(|(top, foot)| (m.apply(top), m.apply(foot)));
        if start == end {
            let (top, foot) = line(start)?;
            let wide = crate::text_draw::text_box(info.clone()).get(2).copied()? * m.a.hypot(m.b);
            let off = off_line(at, top, foot);
            // on a side's dot (the caret's line runs through it at a line's end) the side is meant
            return (off <= reach.min(wide / 4.0) && side.is_none_or(|d| off + side_reach / 2.0 < d))
                .then_some(TextHandle::Caret);
        }
        // a dot stands past its line's end, on along the line
        let past = |from: Vec2, to: Vec2| {
            let long = from.distance(to);
            if long > 0.0 { to + (to - from) * (dot / long) } else { to }
        };
        let ((start_top, start_foot), (end_top, end_foot)) = (line(start)?, line(end)?);
        let (to_start, to_end) = (at.distance(past(start_foot, start_top)), at.distance(past(end_top, end_foot)));
        let (handle, off) = if to_start < to_end { (TextHandle::Start, to_start) } else { (TextHandle::End, to_end) };
        (off <= reach && side.is_none_or(|d| off <= d)).then_some(handle)
    }

    /// What a press at window pixel (`x`, `y`) takes of the text being edited: a handle or the caret
    /// (see [`CanvasSession::text_handle_at`], whose `reach`, `side_reach` and `dot` these are), else
    /// a side's dot (see [`CanvasSession::text_side_at`]), else the text, anywhere in the smallest
    /// upright rectangle round its box on the window. Outside when no text is being edited.
    pub fn text_press_at(&self, x: f32, y: f32, reach: f32, side_reach: f32, dot: f32) -> TextPress {
        if let Some(handle) = self.text_handle_at(x, y, reach, side_reach, dot) {
            return TextPress::Handle { handle };
        }
        if let Some(side) = self.text_side_at(x, y, side_reach) {
            return TextPress::Side { side };
        }
        let st = self.shared.lock();
        let Some((layer, info)) = edited(&st) else { return TextPress::Outside };
        let m = text_on_window(&st, layer);
        let Ok([left, top, w, h]) = <[f32; 4]>::try_from(crate::text_draw::text_box(info)) else {
            return TextPress::Outside;
        };
        let corners =
            [(left, top), (left + w, top), (left, top + h), (left + w, top + h)].map(|(x, y)| m.apply(Vec2::new(x, y)));
        let within =
            |at: f32, of: fn(&Vec2) -> f32| corners.iter().any(|c| of(c) <= at) && corners.iter().any(|c| of(c) >= at);
        if within(x, |c| c.x) && within(y, |c| c.y) { TextPress::Text } else { TextPress::Outside }
    }

    /// Starts dragging `handle` of the letters chosen from window pixel (`x`, `y`): it moves as
    /// far as the drag does, wherever on it the press was. False when no text is being edited, or
    /// for vertical text.
    pub fn text_handle_begin(&self, handle: TextHandle, x: f32, y: f32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        end_side(st);
        let (Some(from), Some((_, info))) = (on_text(st, x, y), edited(st)) else { return false };
        let Some(edit) = st.text_edit.as_mut() else { return false };
        let count = info.text.chars().count();
        let (start, end) = (edit.typing.chosen.0.min(count), edit.typing.chosen.1.min(count));
        let (moved, fixed) = if handle == TextHandle::Start { (start, end) } else { (end, start) };
        let Some((top, foot)) = caret_line(&info, moved) else { return false };
        let off = Vec2::new((top.x + foot.x) / 2.0 - from.x, (top.y + foot.y) / 2.0 - from.y);
        edit.handle = Some(HandleDrag { handle, off, fixed });
        true
    }

    /// The handle being dragged follows the drag to window pixel (`x`, `y`): the letters now
    /// chosen, first and last, as the core counts (the caret: the same twice). At least one letter
    /// stays chosen: a handle stops beside the other. They are what is chosen from then on (as
    /// [`CanvasSession::text_select`] tells). None when no handle is being dragged.
    pub fn text_handle_drag(&self, x: f32, y: f32) -> Option<Vec<u32>> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let HandleDrag { handle, off, fixed } = st.text_edit.as_ref()?.handle?;
        let p = on_text(st, x, y)?;
        let (_, info) = edited(st)?;
        let at = crate::text_draw::index_at(&info, p.x + off.x, p.y + off.y)?;
        let (start, end) = match handle {
            TextHandle::Caret => (at, at),
            TextHandle::Start => (at.min(crate::text_draw::letter_before(&info.text, fixed)), fixed),
            TextHandle::End => (fixed, at.max(crate::text_draw::letter_after(&info.text, fixed))),
        };
        st.text_edit.as_mut()?.typing.choose(start, end);
        Some(vec![start as u32, end as u32])
    }

    /// Keeps the text being edited in sight between window pixels `top` and `bottom` down (under
    /// the bar above, over the keyboard or the sheet below): where its box goes below `bottom` the
    /// canvas moves up until it doesn't, or, for a box taller than the room, until the line the
    /// letters chosen end on is over it. Never down, and never further than that. Whether the view
    /// moved.
    pub fn text_keep_in_sight(&self, top: f32, bottom: f32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some((layer, info)) = edited(st) else { return false };
        let m = text_on_window(st, layer);
        let Ok([x, y, w, h]) = <[f32; 4]>::try_from(crate::text_draw::text_box(info.clone())) else { return false };
        // how high and low on the window these points lie
        let span = |points: &[Vec2]| {
            points.iter().map(|p| m.apply(*p).y).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)))
        };
        let (box_top, box_foot) = span(&[(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(x, y)| Vec2::new(x, y)));
        let room = bottom - top;
        let last = st.text_edit.as_ref().map_or(0, |e| e.typing.chosen.1);
        let foot = match caret_line(&info, last) {
            Some((a, b)) if box_foot - box_top > room => span(&[a, b]).1,
            _ => box_foot,
        };
        let up = foot - bottom;
        if !up.is_finite() || room <= 0.0 || up < 0.5 {
            return false;
        }
        let Some(view) = st.view.as_mut() else { return false };
        view.gesture(Vec2::new(0.0, 0.0), Vec2::new(0.0, -up), 1.0, 0.0);
        st.view_motion = None;
        self.shared.frame(st);
        true
    }

    /// Starts dragging `side` of the text box being edited from window pixel (`x`, `y`): the side
    /// follows the drag along the box (whichever way the canvas is turned or flipped), the other
    /// staying put. False when no text is being edited.
    pub fn text_side_begin(&self, side: TextSide, x: f32, y: f32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        end_side(st);
        let (Some(from), Some((_, info))) = (on_text(st, x, y), edited(st)) else { return false };
        let laid = crate::text_draw::text_box(info.clone()).get(2).copied().unwrap_or(info.width);
        let Some(edit) = st.text_edit.as_mut() else { return false };
        edit.side = Some(SideDrag { side, from, x: info.x, laid, kept: info.width });
        true
    }

    /// The side being dragged follows the drag to window pixel (`x`, `y`): the text wraps to the
    /// box's new width, which is never narrower than a letter or so (nor than the box began).
    /// The text as it now stands, or none when no side is being dragged.
    pub fn text_side_drag(&self, x: f32, y: f32) -> Option<TextInfo> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let drag = st.text_edit.as_ref()?.side?;
        let to = on_text(st, x, y)?;
        let (layer, mut info) = edited(st)?;
        // along the box's own axis: across the text's own space, the box upright in it
        let moved = (to.x - drag.from.x).clamp(-1.0e6, 1.0e6);
        let narrowest = (info.size * NARROWEST).min(drag.laid).max(1.0);
        let (left, right) = (drag.x, drag.x + drag.laid);
        match drag.side {
            TextSide::Right => (info.x, info.width) = (left, (right + moved - left).max(narrowest)),
            TextSide::Left => {
                let x = (left + moved).min(right - narrowest);
                (info.x, info.width) = (x, right - x);
            }
        }
        let mut now = LayerText::from(info);
        // where a transform has it stays
        let m = text_matrix(st, layer);
        now.transform = [m.a, m.b, m.c, m.d, m.e, m.f];
        if st.doc.set_text(layer, now) {
            st.revision += 1;
        }
        edited(st).map(|(_, now)| now)
    }

    /// Ends a side's drag: the change to the width is one undo step while the edit lasts.
    pub fn text_side_end(&self) {
        end_side(&mut self.shared.lock());
    }

    /// Inside editing text, undoes the last change to its box's width, the text still edited:
    /// the step's name; none if there is none (undo then ends the edit and takes it all back).
    pub fn text_box_undo(&self) -> Option<String> {
        self.text_box_step(true)
    }

    /// Inside editing text, redoes the last change to its box's width undone: the step's name;
    /// none if there is none.
    pub fn text_box_redo(&self) -> Option<String> {
        self.text_box_step(false)
    }

    /// A text layer's text, or none for another layer.
    pub fn layer_text(&self, id: u64) -> Option<TextInfo> {
        let st = self.shared.lock();
        st.doc.layer(LayerId(id))?.text.as_ref().map(TextInfo::from)
    }

    /// How text layer `id`'s own space lies on the canvas, as six numbers `[a, b, c, d, e, f]`
    /// (as [`CanvasSession::view_matrix`] has them): a point (x, y) of its box, its caret and its
    /// letters chosen (as [`crate::text_box`], [`crate::text_caret`] and [`crate::draw_chosen_text`]
    /// give them) is at canvas pixel (a·x + c·y + e, b·x + d·y + f). The identity until a transform
    /// turns or scales it (it stays text), and for another layer.
    pub fn text_matrix(&self, id: u64) -> Vec<f32> {
        let m = text_matrix(&self.shared.lock(), LayerId(id));
        vec![m.a, m.b, m.c, m.d, m.e, m.f]
    }

    /// Makes text layer `id` an ordinary layer, its pixels kept, as one undo step.
    pub fn rasterize_layer(&self, id: u64) -> bool {
        // (a plugin's layer has no items after: laid as they draw it first)
        let Ok(()) = self.shared.lay_beside_with(|| Ok::<_, std::convert::Infallible>(self.shared.lock()));
        self.change(crate::message!("rasterize"), |d| d.rasterize(LayerId(id)).then_some(())).is_some()
    }
}

impl CanvasSession {
    /// The colour chosen while text is edited: what is typed from now on takes it, and the
    /// characters chosen (when any are) change to it, as text with none yet does. Whether the
    /// text changed (to draw again).
    pub(crate) fn text_colour_chosen(&self, colour: [f32; 3]) -> bool {
        let (start, end, empty) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(edit) = st.text_edit.as_mut() else { return false };
            edit.typing.colour = Some(colour);
            let (start, end) = edit.typing.chosen;
            let empty = st.doc.layer(edit.layer).and_then(|l| l.text.as_ref()).is_none_or(|t| t.text.is_empty());
            (start, end, empty)
        };
        if start == end && !empty {
            return false;
        }
        let [r, g, b] = colour;
        self.text_restyle(start as u32, end as u32, TextStyleChange::Colour { r, g, b }).is_some()
    }

    /// The side of the text box being edited whose dot is nearer window pixel (`x`, `y`), and how
    /// far that is (window pixels); none when no text is being edited.
    fn text_side_off(&self, x: f32, y: f32) -> Option<(TextSide, f32)> {
        let st = self.shared.lock();
        let (layer, info) = edited(&st)?;
        let m = text_on_window(&st, layer);
        let [left, top, width, height] = <[f32; 4]>::try_from(crate::text_draw::text_box(info)).ok()?;
        let at = Vec2::new(x, y);
        [(TextSide::Left, left), (TextSide::Right, left + width)]
            .into_iter()
            .map(|(side, sx)| (side, m.apply(Vec2::new(sx, top + height / 2.0)).distance(at)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// A width change inside the edit undone (`undo`) or redone: the side it moved goes back (or
    /// again) by as much, wherever the text has since been moved.
    fn text_box_step(&self, undo: bool) -> Option<String> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        end_side(st);
        let edit = st.text_edit.as_mut()?;
        let step = if undo { edit.steps.pop() } else { edit.undone.pop() }?;
        let (was, now) = if undo { (step.after, step.before) } else { (step.before, step.after) };
        if let Some(mut text) = st.doc.layer(edit.layer).and_then(|l| l.text.clone()) {
            text.origin[0] += now.0 - was.0;
            text.width = now.1;
            st.doc.set_text(edit.layer, text);
        }
        if undo { &mut edit.undone } else { &mut edit.steps }.push(step);
        st.revision += 1;
        self.shared.frame(st);
        Some(WIDTH_STEP.to_owned())
    }
}

/// The text being edited, to be drawn into its layer within `region` of the canvas (as
/// [`CanvasSession::text_draw_start`] finds it): drawn on any thread, then put in.
pub struct TextDraw {
    layer: LayerId,
    info: TextInfo,
    /// Where a transform has the text on the canvas.
    matrix: Affine,
    region: IRect,
}

/// A [`TextDraw`] drawn: the region's pixels, and where in it the text landed.
pub struct TextDrawn {
    job: TextDraw,
    pixels: Vec<u8>,
    painted: Option<IRect>,
}

impl TextDraw {
    /// The letters drawn over transparency within the region (the slow part).
    pub fn draw(self) -> TextDrawn {
        let region = self.region;
        let pixels = if region.is_empty() {
            Vec::new()
        } else {
            crate::text_draw::draw_text_within(&self.info, self.matrix, region)
        };
        let painted = crate::layer_ops::painted_rect(&pixels, region.width())
            .map(|r| IRect::new(r.x0 + region.x0, r.y0 + region.y0, r.x1 + region.x0, r.y1 + region.y0));
        TextDrawn { job: self, pixels, painted }
    }
}

impl CanvasSession {
    /// The text being edited and the part of its layer a drawing of it takes: where it was drawn
    /// last and where it now reaches (all of it the first time on a layer already there); none
    /// when no text is edited.
    pub fn text_draw_start(&self) -> Option<TextDraw> {
        let st = self.shared.lock();
        let (layer, info) = edited(&st)?;
        let matrix = text_matrix(&st, layer);
        let full = IRect::from_size(st.doc.width(), st.doc.height());
        let reach = crate::text_draw::text_reach_on_canvas(&info, matrix);
        let region = st.text_drawn.map_or(full, |d| d.union(reach)).intersect(full);
        Some(TextDraw { layer, info, matrix, region })
    }

    /// Puts a drawing into its layer, unless the text changed since it began (a newer one follows)
    /// or isn't edited any more.
    pub fn text_draw_put(&self, drawn: TextDrawn) -> bool {
        let TextDrawn { job, pixels, painted } = drawn;
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let now = st.doc.layer(job.layer).and_then(|l| l.text.as_ref()).map(TextInfo::from);
        if st.text_edit.as_ref().map(|e| e.layer) != Some(job.layer) || now.as_ref() != Some(&job.info) {
            return false;
        }
        let region = job.region;
        if !region.is_empty()
            && let Some(canvas) = st.canvas.as_mut()
        {
            let (x, y) = (region.x0.max(0) as u32, region.y0.max(0) as u32);
            canvas.put_layer_region(job.layer, x, y, region.width(), region.height(), pixels);
        }
        st.text_drawn = Some(painted.unwrap_or(IRect::EMPTY));
        self.shared.frame(st);
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use procraft_engine::geom::{Affine, IRect, Vec2};
    use procraft_engine::view::View;
    use procraft_gpu::Gpu;

    use procraft_engine::document::{LayerText, TextRun};

    use super::{TextAlignment, TextInfo, TextPress, TextSide};
    use crate::CanvasSession;
    use crate::TextStyleChange;
    use crate::{TextHandle, TransformHandle};

    /// A session on a headless GPU, its canvas shown through `view`; none without a GPU.
    fn session(view: Affine) -> Option<std::sync::Arc<CanvasSession>> {
        let gpu = Gpu::headless().map_err(|e| eprintln!("skipped: {e}")).ok()?;
        let s = CanvasSession::new(400, 400);
        {
            let mut st = s.shared.lock();
            st.window_size = (400, 400);
            st.view = Some(View::from_affine(view));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        Some(s)
    }

    pub(crate) fn text(words: &str) -> TextInfo {
        TextInfo {
            text: words.to_owned(),
            font: "inter".to_owned(),
            style: "Regular".to_owned(),
            size: 20.0,
            kerning: 0.0,
            tracking: 0.0,
            leading: 0.0,
            baseline: 0.0,
            opacity: 1.0,
            align: TextAlignment::Left,
            underline: false,
            outline: false,
            vertical: false,
            all_caps: false,
            r: 0.0,
            g: 0.0,
            b: 0.0,
            x: 100.0,
            y: 50.0,
            width: 200.0,
            runs: Vec::new(),
        }
    }

    /// The box being edited: its left, width and height.
    fn shape(s: &CanvasSession) -> (f32, f32, f32) {
        let info = s.layer_text(s.editing_text().unwrap()).unwrap();
        let b = crate::text_box(info.clone());
        (info.x, info.width, b[3])
    }

    #[test]
    fn a_side_dragged_sets_the_width_each_drag_a_step_inside_the_edit() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        // shown twice as large and turned half round: canvas (x, y) at window (600 - 2x, 400 - 2y)
        let view = Affine { a: -2.0, b: 0.0, c: 0.0, d: -2.0, e: 600.0, f: 400.0 };
        let Some(s) = session(view) else { return };
        let id = s.text_begin(None, text("Hello there")).unwrap();
        let (_, _, tall) = shape(&s);
        // the dots, mid-side: the right one shows on the window's left
        let mid = 400.0 - 2.0 * (50.0 + tall / 2.0);
        let (left_dot, right_dot) = ((600.0 - 2.0 * 100.0, mid), (600.0 - 2.0 * 300.0, mid));
        assert_eq!(s.text_side_at(left_dot.0, left_dot.1 + 5.0, 20.0), Some(TextSide::Left));
        assert_eq!(s.text_side_at(right_dot.0 - 10.0, right_dot.1, 20.0), Some(TextSide::Right));
        assert_eq!(s.text_side_at(300.0, mid, 20.0), None);
        assert_eq!(s.text_side_at(left_dot.0, left_dot.1 + 40.0, 20.0), None);

        // the right side dragged 60 window pixels to the window's right: 30 canvas pixels in
        assert!(s.text_side_begin(TextSide::Right, right_dot.0, right_dot.1));
        let now = s.text_side_drag(right_dot.0 + 60.0, right_dot.1 + 30.0).unwrap();
        assert_eq!((now.x, now.width), (100.0, 170.0));
        s.text_side_end();
        assert_eq!((shape(&s).0, shape(&s).1), (100.0, 170.0));
        // the left side, from where it shows: the right side stays where it is
        assert!(s.text_side_begin(TextSide::Left, left_dot.0, left_dot.1));
        let now = s.text_side_drag(left_dot.0 - 40.0, left_dot.1).unwrap();
        assert_eq!((now.x, now.width), (120.0, 150.0));
        // never narrower than a letter or so, nor past the other side
        let now = s.text_side_drag(left_dot.0 - 2000.0, left_dot.1).unwrap();
        assert_eq!((now.x, now.width), (250.0, 20.0));
        let now = s.text_side_drag(left_dot.0 + 300.0, left_dot.1).unwrap();
        assert_eq!((now.x, now.width), (-50.0, 320.0));
        s.text_side_drag(left_dot.0 - 2000.0, left_dot.1).unwrap();
        s.text_side_end();
        // narrow, the words wrap (a word broken by letters) and the box grows down
        let (x, width, tall_now) = shape(&s);
        assert_eq!((x, width), (250.0, 20.0));
        assert!(tall_now > 3.0 * tall, "{tall_now} for a line {tall}");
        assert!(s.info().can_undo);

        // undo inside the edit takes one drag back at a time, still editing
        assert_eq!(s.undo().as_deref(), Some("Transform"));
        assert_eq!(s.editing_text(), Some(id));
        assert_eq!(shape(&s), (100.0, 170.0, tall));
        assert!(s.info().can_redo);
        assert_eq!(s.redo().as_deref(), Some("Transform"));
        assert_eq!((shape(&s).0, shape(&s).1), (250.0, 20.0));
        assert_eq!(s.undo().as_deref(), Some("Transform"));
        // moved since, a drag undone moves its side back by as much
        let moved = TextInfo { x: 110.0, ..s.layer_text(id).unwrap() };
        assert!(s.set_text(moved).is_some());
        assert_eq!(s.text_box_undo().as_deref(), Some("Transform"));
        assert_eq!((shape(&s).0, shape(&s).1), (110.0, 200.0));
        assert_eq!(s.text_box_undo(), None);
        // a new drag drops what could be redone
        assert!(s.text_side_begin(TextSide::Right, 0.0, 0.0));
        s.text_side_drag(-20.0, 0.0).unwrap();
        s.text_side_end();
        assert_eq!(shape(&s).1, 210.0);
        assert!(!s.info().can_redo);
        // a press that doesn't move makes no step
        assert!(s.text_side_begin(TextSide::Left, 0.0, 0.0));
        s.text_side_end();
        assert_eq!(s.text_box_undo().as_deref(), Some("Transform"));
        assert_eq!(s.text_box_undo(), None);

        // ending the edit makes it one step; its width changes go with it
        assert!(s.text_side_begin(TextSide::Right, 0.0, 0.0));
        s.text_side_drag(-100.0, 0.0).unwrap();
        s.text_side_end();
        s.text_end(true);
        assert_eq!(s.text_box_undo(), None);
        assert_eq!(s.layer_text(id).map(|t| (t.x, t.width)), Some((110.0, 250.0)));
        assert_eq!(s.text_undo_layer(), Some(id));
        assert_eq!(s.undo().as_deref(), Some("Text editing"));
        assert!(s.layer_text(id).is_none());
        // no side to drag with nothing edited
        assert!(!s.text_side_begin(TextSide::Left, 0.0, 0.0));
        assert_eq!(s.text_side_drag(10.0, 0.0), None);
        assert_eq!(s.text_side_at(0.0, 0.0, 1.0e6), None);
    }

    /// Where the handles of characters `a`..`b` of `info` stand on the window through `m`: the
    /// first's line's top, the last's line's foot.
    fn dots(info: &TextInfo, m: Affine, a: u32, b: u32) -> (Vec2, Vec2) {
        let (first, last) = (crate::text_caret(info.clone(), a), crate::text_caret(info.clone(), b));
        (m.apply(Vec2::new(first[0], first[1])), m.apply(Vec2::new(last[0], last[2])))
    }

    #[test]
    fn a_handle_of_the_letters_chosen_is_taken_before_the_box_at_any_zoom() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let (sin, cos) = 0.6f32.sin_cos();
        let turned = |z: f32| Affine { a: z * cos, b: z * sin, c: -z * sin, d: z * cos, e: 300.0, f: 20.0 };
        let plain = |z: f32| Affine { a: z, b: 0.0, c: 0.0, d: z, e: 0.0, f: 0.0 };
        for view in [plain(1.0), plain(0.4), plain(6.0), turned(3.0), turned(0.5)] {
            let Some(s) = session(view) else { return };
            let id = s.text_begin(None, TextInfo { size: 40.0, width: 0.0, ..text("some words here") }).unwrap();
            let info = s.layer_text(id).unwrap();
            // a word, and a letter alone
            for (a, b) in [(5, 10), (6, 7)] {
                s.text_select(a, b);
                let (first, last) = dots(&info, view, a, b);
                // the finger off the dot, by less than its reach: outwards, where nothing else is
                let out = (last - first) * (1.0 / last.distance(first));
                assert_eq!(s.text_handle_at(first.x, first.y, 22.0, 20.0, 0.0), Some(TextHandle::Start), "{view:?}");
                assert_eq!(s.text_handle_at(last.x, last.y, 22.0, 20.0, 0.0), Some(TextHandle::End), "{view:?}");
                let near = last + out * 21.0;
                assert_eq!(s.text_handle_at(near.x, near.y, 22.0, 20.0, 0.0), Some(TextHandle::End), "{view:?}");
                // further than a finger's reach on the window, whatever the zoom: not taken
                let far = last + out * 23.0;
                assert_eq!(s.text_handle_at(far.x, far.y, 22.0, 20.0, 0.0), None, "{view:?}");
            }
            // vertical text shows no handles
            s.set_text(TextInfo { vertical: true, ..info.clone() }).unwrap();
            let (first, _) = dots(&info, view, 6, 7);
            assert_eq!(s.text_handle_at(first.x, first.y, 22.0, 20.0, 0.0), None);
            s.text_end(true);
            assert_eq!(s.text_handle_at(first.x, first.y, 22.0, 20.0, 0.0), None);
        }
    }

    #[test]
    fn a_handle_dragged_moves_its_end_as_far_as_the_finger_and_stops_at_the_other() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let view = Affine { a: 0.0, b: 2.0, c: -2.0, d: 0.0, e: 700.0, f: 10.0 };
        let Some(s) = session(view) else { return };
        let id = s.text_begin(None, TextInfo { size: 30.0, width: 0.0, ..text("one two\nthree e\u{301}") }).unwrap();
        let info = s.layer_text(id).unwrap();
        s.text_select(4, 7);
        let ((_, last), off) = (dots(&info, view, 4, 7), Vec2::new(9.0, -12.0));
        // pressed beside the dot: the press alone changes nothing
        let press = last + off;
        assert!(s.text_handle_begin(TextHandle::End, press.x, press.y));
        assert_eq!(s.text_handle_drag(press.x, press.y), Some(vec![4, 7]));
        // to each place after the start, on the next line too: the same way off the dot
        for i in [5, 6, 10, 13] {
            let to = dots(&info, view, 4, i).1 + off;
            assert_eq!(s.text_handle_drag(to.x, to.y), Some(vec![4, i]), "{i}");
        }
        // past the start it keeps a letter; the box hasn't moved
        let to = dots(&info, view, 4, 0).1 + off;
        assert_eq!(s.text_handle_drag(to.x, to.y), Some(vec![4, 5]));
        assert_eq!(s.layer_text(id).unwrap(), info);
        // what is chosen is what a look picked changes
        assert_eq!(s.text_look(4, 5).map(|l| l.len), Some(1));
        // the start, past the end: a whole letter kept, one made of two characters too
        s.text_select(8, 16);
        let first = dots(&info, view, 8, 16).0;
        assert!(s.text_handle_begin(TextHandle::Start, first.x, first.y));
        assert_eq!(s.text_handle_drag(first.x, first.y + 4000.0), Some(vec![14, 16]));
        // the caret goes where it is dragged
        s.text_select(2, 2);
        let caret = dots(&info, view, 2, 2).0;
        assert!(s.text_handle_begin(TextHandle::Caret, caret.x, caret.y));
        let to = dots(&info, view, 6, 6).0;
        assert_eq!(s.text_handle_drag(to.x, to.y), Some(vec![6, 6]));
        s.text_end(true);
        assert!(!s.text_handle_begin(TextHandle::Caret, 0.0, 0.0));
        assert_eq!(s.text_handle_drag(0.0, 0.0), None);
    }

    #[test]
    fn a_handle_a_sides_dot_and_the_box_each_keep_their_own_place() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = s.text_begin(None, TextInfo { size: 40.0, width: 0.0, ..text("some words here") }).unwrap();
        let info = s.layer_text(id).unwrap();
        let [x, y, w, h] = crate::text_box(info.clone())[..] else { panic!() };
        let at = |s: &CanvasSession, x: f32, y: f32| s.text_handle_at(x, y, 22.0, 20.0, 0.0);
        // all of it chosen: the left side's dot is right under the start's
        assert_eq!(at(&s, x, y + 2.0), Some(TextHandle::Start));
        // between them, in reach of both, the nearer is taken
        let between = y + h / 2.0 - 8.0;
        assert!(between - y < 22.0, "the start's in reach there too: {h}");
        assert_eq!(at(&s, x, between), None, "the side's");
        assert_eq!(at(&s, x, y + 8.0), Some(TextHandle::Start));
        assert_eq!(s.text_side_at(x, y + h / 2.0 - 2.0, 20.0), Some(TextSide::Left));
        assert_eq!(at(&s, x + w / 2.0, y + h / 2.0), None, "the box's");
        // the caret by its line; elsewhere the box
        s.text_select(5, 5);
        let caret = crate::text_caret(info.clone(), 5);
        assert_eq!(at(&s, caret[0] + 10.0, caret[1] + 5.0), Some(TextHandle::Caret));
        assert_eq!(at(&s, caret[0] + 40.0, caret[1] + 5.0), None);
        // at the text's end the side's dot wins on the dot
        s.text_select(15, 15);
        assert_eq!(at(&s, x + w, y + h / 2.0), None);
        // small text with the caret in it still moves by the rest of it
        let small = s.set_text(TextInfo { size: 8.0, ..info }).unwrap();
        s.text_select(2, 2);
        let (caret, w) = (crate::text_caret(small.clone(), 2), crate::text_box(small)[2]);
        assert!(w < 88.0);
        assert_eq!(at(&s, caret[0], caret[1]), Some(TextHandle::Caret));
        assert_eq!(at(&s, caret[0] + w / 4.0 + 1.0, caret[1]), None);
        s.text_end(true);
    }

    #[test]
    fn a_press_takes_a_handle_a_side_the_text_or_nothing_of_it() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        // shown half as large and turned a quarter: canvas (x, y) at window (300 - y / 2, x / 2)
        let view = Affine { a: 0.0, b: 0.5, c: -0.5, d: 0.0, e: 300.0, f: 0.0 };
        let Some(s) = session(view) else { return };
        let press = |p: Vec2| s.text_press_at(p.x, p.y, 22.0, 20.0, 0.0);
        assert_eq!(press(Vec2::new(200.0, 100.0)), TextPress::Outside, "none edited");
        let id = s.text_begin(None, TextInfo { size: 60.0, width: 0.0, ..text("some words here") }).unwrap();
        s.text_select(5, 10);
        let info = s.layer_text(id).unwrap();
        let [x, y, w, h] = crate::text_box(info.clone())[..] else { panic!() };
        let (first, last) = dots(&info, view, 5, 10);
        let on = |x: f32, y: f32| view.apply(Vec2::new(x, y));
        assert_eq!(press(first), TextPress::Handle { handle: TextHandle::Start });
        assert_eq!(press(last), TextPress::Handle { handle: TextHandle::End });
        assert_eq!(press(on(x, y + h / 2.0)), TextPress::Side { side: TextSide::Left });
        assert_eq!(press(on(x + w, y + h / 2.0)), TextPress::Side { side: TextSide::Right });
        assert_eq!(press(on(x + 60.0, y + h - 4.0)), TextPress::Text);
        assert_eq!(press(on(x + 60.0, y + h + 60.0)), TextPress::Outside);
        s.text_end(true);
    }

    /// A handle's drag, and what an app draws after each move (the box, a caret at each end), lay
    /// the text out once for all of it, not four times and more for each move.
    #[test]
    fn a_handles_drag_lays_the_text_out_no_more_than_once() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let words = "many words that wrap on lines ".repeat(20);
        let id = s.text_begin(None, TextInfo { size: 12.0, width: 280.0, ..text(&words) }).unwrap();
        s.text_select(5, 10);
        let last = dots(&s.layer_text(id).unwrap(), Affine::IDENTITY, 5, 10).1;
        assert!(s.text_handle_begin(TextHandle::End, last.x, last.y));
        let moves = 30;
        let laid = crate::text_draw::layouts_in(|| {
            for i in 0..moves {
                let chosen = s.text_handle_drag(last.x + i as f32 * 3.0, last.y + i as f32).unwrap();
                let info = s.layer_text(id).unwrap();
                crate::text_box(info.clone());
                chosen.iter().for_each(|at| assert_eq!(crate::text_caret(info.clone(), *at).len(), 3));
            }
        });
        assert!(laid <= 1, "{laid} layouts for {moves} moves");
        s.text_end(true);
    }

    #[test]
    fn text_under_the_keyboard_is_brought_over_it() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        assert!(!s.text_keep_in_sight(0.0, 100.0));
        let id = s.text_begin(None, TextInfo { y: 300.0, ..text("low") }).unwrap();
        let b = crate::text_box(s.layer_text(id).unwrap());
        // in sight already: nothing moves
        assert!(!s.text_keep_in_sight(40.0, 390.0));
        assert!(s.text_keep_in_sight(40.0, 200.0));
        let m = s.view_matrix();
        assert!((m[5] + b[1] + b[3] - 200.0).abs() < 0.01 && m[4] == 0.0 && m[0] == 1.0, "{m:?}");
        assert!(!s.text_keep_in_sight(40.0, 200.0), "once is enough");
        // taller than the room: the line the letters chosen end on
        let tall = s
            .set_text(TextInfo { text: "a\nb\nc\nd\ne\nf\ng\nh\ni\nj".to_owned(), ..s.layer_text(id).unwrap() })
            .unwrap();
        s.text_select(8, 8);
        let foot = crate::text_caret(tall, 8)[2];
        assert!(s.text_keep_in_sight(150.0, 200.0));
        assert!((s.view_matrix()[5] + foot - 200.0).abs() < 0.01);
        s.text_end(true);
    }

    #[test]
    fn a_box_as_wide_as_its_text_takes_the_width_it_is_dragged_to() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let natural = TextInfo { width: 0.0, ..text("Hello") };
        let laid = crate::text_box(natural.clone())[2];
        let id = s.text_begin(None, natural).unwrap();
        assert!(s.text_side_begin(TextSide::Left, 100.0, 60.0));
        let now = s.text_side_drag(90.0, 60.0).unwrap();
        assert_eq!((now.x, now.width), (90.0, laid + 10.0));
        s.text_side_end();
        // undone, as wide as its text again
        assert_eq!(s.undo().as_deref(), Some("Transform"));
        assert_eq!(s.layer_text(id).map(|t| (t.x, t.width)), Some((100.0, 0.0)));
        // vertical, the box is as wide as its letters and its sides change that too
        let tall = TextInfo { vertical: true, ..s.layer_text(id).unwrap() };
        assert!(s.set_text(tall).is_some());
        let column = crate::text_box(s.layer_text(id).unwrap())[2];
        assert!(s.text_side_begin(TextSide::Right, 0.0, 0.0));
        let now = s.text_side_drag(40.0, 0.0).unwrap();
        assert_eq!(now.width, column + 40.0);
        s.text_end(true);
    }

    /// An undo while editing, as the apps make it (the edit kept, then undone): a finished text an
    /// undo took back to editing, nothing changed, goes past its own step, not into editing again
    /// and again; a change made since goes alone, the text staying. Both come back with redo.
    #[test]
    fn an_undo_while_editing_keeps_the_edit_and_undoes_its_step() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let before = s.layers().len();
        let id = s.text_begin(None, text("Hello")).unwrap();
        s.text_end(true);
        assert_eq!(s.layers().len(), before + 1);
        // the first undo edits the text again
        assert_eq!(s.text_undo_layer(), Some(id));
        assert_eq!(s.text_begin(Some(id), s.layer_text(id).unwrap()), Some(id));
        // the next, nothing changed: the edit makes no step and the text's own step goes
        s.text_end(true);
        assert_eq!(s.undo().as_deref(), Some("Text editing"));
        assert!(s.layer_text(id).is_none());
        assert_eq!(s.layers().len(), before);
        assert_eq!(s.text_undo_layer(), None);
        // redone, the text is back
        assert_eq!(s.text_redo_layer(), Some(id));
        s.redo();
        assert_eq!(s.layer_text(id).unwrap().text, "Hello");
        // edited again and changed: the change goes alone, the text stays and isn't edited
        assert_eq!(s.text_begin(Some(id), s.layer_text(id).unwrap()), Some(id));
        assert!(s.set_text(TextInfo { text: "Changed".to_owned(), ..s.layer_text(id).unwrap() }).is_some());
        s.text_end(true);
        assert_eq!(s.undo().as_deref(), Some("Text editing"));
        assert_eq!(s.layer_text(id).unwrap().text, "Hello");
        assert_eq!(s.editing_text(), None);
        s.redo();
        assert_eq!(s.layer_text(id).unwrap().text, "Changed");
    }

    /// Each run's length and family.
    fn fonts(t: &TextInfo) -> Vec<(u32, String)> {
        t.each_run().into_iter().map(|r| (r.len, r.font)).collect()
    }

    #[test]
    fn a_look_picked_with_letters_chosen_is_theirs_alone_and_what_is_typed_takes_the_look_there() {
        let s = CanvasSession::new(400, 400);
        let id = s.text_begin(None, text("ab rd")).unwrap();
        // "rd" chosen (a double-tap chooses a word): another typeface for it alone
        s.text_select(3, 5);
        let now = s.text_restyle(3, 5, TextStyleChange::Font { family: "serif".to_owned() }).unwrap();
        assert_eq!(now.font, "inter");
        assert_eq!(fonts(&now), [(3, "inter".to_owned()), (2, "serif".to_owned())]);
        assert_eq!(s.layer_text(id), Some(now.clone()));
        // the style sheet shows the letters chosen's look, and with a caret the look typed there
        assert_eq!(s.text_look(3, 5).map(|l| (l.font, l.len)), Some(("serif".to_owned(), 2)));
        assert_eq!(s.text_look(0, 2).map(|l| l.font).as_deref(), Some("inter"));
        assert_eq!(s.text_look(5, 5).map(|l| l.font).as_deref(), Some("serif"));
        // underline shows on only while every letter chosen has it
        s.text_restyle(4, 5, TextStyleChange::Underline { on: true });
        assert!(s.text_look(4, 5).is_some_and(|l| l.underline));
        assert!(s.text_look(3, 5).is_some_and(|l| !l.underline));
        s.text_restyle(3, 5, TextStyleChange::Underline { on: false });

        // with only a caret, a look picked is what is typed there next
        s.text_select(1, 1);
        s.text_restyle(1, 1, TextStyleChange::Size { size: 40.0 });
        assert_eq!(s.text_look(1, 1).map(|l| l.size), Some(40.0));
        assert_eq!(s.layer_text(id).map(|t| t.each_run().len()), Some(2), "the text itself unchanged");
        let typed = s.set_text(TextInfo { text: "axb rd".to_owned(), ..now }).unwrap();
        s.text_select(2, 2);
        let sizes: Vec<(u32, f32)> = typed.each_run().into_iter().map(|r| (r.len, r.size)).collect();
        assert_eq!(sizes, [(1, 20.0), (1, 40.0), (2, 20.0), (2, 20.0)]);
        // typing on, after it: its look
        let typed = s.set_text(TextInfo { text: "axyb rd".to_owned(), ..typed }).unwrap();
        s.text_select(3, 3);
        assert_eq!(typed.each_run().get(1).map(|r| (r.len, r.size)), Some((2, 40.0)));

        // a colour chosen: the letters chosen take it, and so does what is typed from then on
        s.text_select(0, 1);
        s.set_color(1.0, 0.0, 0.0);
        let red = s.layer_text(id).unwrap();
        assert_eq!(red.each_run().first().map(|r| (r.len, r.color)), Some((1, [1.0, 0.0, 0.0])));
        assert_eq!(red.each_run().get(1).map(|r| r.color), Some([0.0, 0.0, 0.0]));
        s.text_select(7, 7);
        let more = s.set_text(TextInfo { text: "axyb rdz".to_owned(), ..red }).unwrap();
        let last = more.each_run().last().cloned().unwrap();
        assert_eq!((last.len, last.font.as_str(), last.color), (1, "serif", [1.0, 0.0, 0.0]));

        // all of it chosen and given one look: one look throughout, kept as no runs
        s.text_select(0, 8);
        for change in [
            TextStyleChange::Font { family: "inter".to_owned() },
            TextStyleChange::Size { size: 20.0 },
            TextStyleChange::Colour { r: 0.0, g: 0.0, b: 0.0 },
        ] {
            s.text_restyle(0, 8, change);
        }
        let one = s.layer_text(id).unwrap();
        assert!(one.runs.is_empty() && one.font == "inter" && one.size == 20.0, "{one:?}");
        s.text_end(true);
    }

    #[test]
    fn a_text_kept_before_it_could_have_runs_reads_as_one_look() {
        let old = r#"{"text":"Hello","font":"serif","style":"Bold","size":30.0,"color":[1.0,0.0,0.0]}"#;
        let kept: LayerText = serde_json::from_str(old).unwrap();
        let runs = kept.runs();
        assert!(kept.runs.is_empty());
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs.first().map(|r| (r.len, r.font.as_str(), r.size, r.color)),
            Some((5, "serif", 30.0, [1.0, 0.0, 0.0]))
        );
        // and runs kept with it come back as they were
        let mut two = kept.clone();
        let base = kept.run(0);
        two.set_runs(vec![TextRun { len: 2, ..base.clone() }, TextRun { len: 3, size: 12.0, ..base }]);
        let back: LayerText = serde_json::from_str(&serde_json::to_string(&two).unwrap()).unwrap();
        assert_eq!(back.runs().iter().map(|r| (r.len, r.size)).collect::<Vec<_>>(), [(2, 30.0), (3, 12.0)]);
        // runs that don't cover the text are let go, its look above kept
        let wrong: LayerText =
            serde_json::from_str(r#"{"text":"Hi","size":30.0,"runs":[{"len":5,"size":9.0}]}"#).unwrap();
        assert_eq!(wrong.sanitized().runs().first().map(|r| (r.len, r.size)), Some((2, 30.0)));
    }

    #[test]
    fn an_edit_with_runs_goes_back_whole_on_undo() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = s.text_begin(None, text("Hello there")).unwrap();
        s.text_end(true);
        s.text_begin(Some(id), s.layer_text(id).unwrap()).unwrap();
        s.text_select(6, 11);
        s.text_restyle(6, 11, TextStyleChange::Size { size: 40.0 });
        s.draw_text_into_layer();
        s.text_end(true);
        assert_eq!(s.layer_text(id).map(|t| t.each_run().len()), Some(2));
        assert_eq!(s.undo().as_deref(), Some("Text editing"));
        assert_eq!(s.layer_text(id).map(|t| (t.runs.len(), t.size)), Some((0, 20.0)));
        assert_eq!(s.redo().as_deref(), Some("Text editing"));
        assert_eq!(s.layer_text(id).map(|t| t.each_run().len()), Some(2));
    }

    /// A style change, and how it reads on a run (to see it took).
    type Change = (TextStyleChange, fn(&TextRun) -> bool);

    /// Each style change the sheet makes.
    fn changes() -> Vec<Change> {
        vec![
            (TextStyleChange::Font { family: "serif".to_owned() }, |r| r.font == "serif"),
            (TextStyleChange::Style { name: "Bold".to_owned() }, |r| r.style == "Bold"),
            (TextStyleChange::Size { size: 40.0 }, |r| r.size == 40.0),
            (TextStyleChange::Kerning { value: 0.5 }, |r| r.kerning == 0.5),
            (TextStyleChange::Tracking { value: -0.25 }, |r| r.tracking == -0.25),
            (TextStyleChange::Baseline { value: 0.3 }, |r| r.baseline == 0.3),
            (TextStyleChange::Opacity { value: 0.4 }, |r| r.opacity == 0.4),
            (TextStyleChange::Underline { on: true }, |r| r.underline),
            (TextStyleChange::Outline { on: true }, |r| r.outline),
        ]
    }

    #[test]
    fn a_style_picked_with_a_caret_is_typed_next_with_some_letters_theirs_and_with_all_the_whole_text() {
        for (change, took) in changes() {
            let s = CanvasSession::new(400, 400);
            let id = s.text_begin(None, text("ab rd")).unwrap();
            let before = s.layer_text(id).unwrap();
            // only the caret (after "ab"): the text as it was; what is typed there next takes it
            s.text_select(2, 2);
            let now = s.text_restyle(2, 2, change.clone()).unwrap();
            assert_eq!(now, before, "{change:?}");
            let look = s.text_look(2, 2).unwrap();
            assert!(took(&TextRun::from(look)), "{change:?}");
            let typed = s.set_text(TextInfo { text: "abx rd".to_owned(), ..now }).unwrap();
            s.text_select(3, 3);
            let runs = typed.each_run();
            assert_eq!(runs.iter().map(|r| (r.len, took(r))).collect::<Vec<_>>(), [(2, false), (1, true), (3, false)]);
            // some letters ("rd"): theirs alone
            s.text_select(4, 6);
            let some = s.text_restyle(4, 6, change.clone()).unwrap();
            let runs = some.each_run();
            assert_eq!(runs.last().map(|r| (r.len, took(r))), Some((2, true)), "{change:?}");
            assert!(runs.first().is_some_and(|r| !took(r)), "{change:?}");
            // all of them: the whole text, one look throughout
            s.text_select(0, 6);
            let all = s.text_restyle(0, 6, change.clone()).unwrap();
            assert!(all.runs.is_empty() && took(&all.each_run()[0]), "{change:?} {all:?}");
            s.text_end(true);
        }
    }

    #[test]
    fn a_text_opened_again_takes_a_style_picked_straight_away_whole() {
        // as before letters could be chosen: a text opened for editing (and new text before
        // anything is typed) has all of it chosen, so a look picked then is the whole text's
        for (change, took) in changes() {
            let s = CanvasSession::new(400, 400);
            s.text_begin(None, text("Text")).unwrap();
            let new = s.text_restyle(0, 4, change.clone()).unwrap();
            assert!(new.runs.is_empty() && took(&new.each_run()[0]), "{change:?}");
            s.text_end(true);
            let id = s.text_begin(None, text("Hello there")).unwrap();
            s.text_end(true);
            assert!(s.text_begin(Some(id), s.layer_text(id).unwrap()).is_some());
            let whole = s.text_restyle(0, 11, change.clone()).unwrap();
            assert!(whole.runs.is_empty() && took(&whole.each_run()[0]), "{change:?} {whole:?}");
            let look = TextRun::from(s.text_look(0, 11).unwrap());
            assert!(look.len == 11 && took(&look), "{change:?}");
            s.text_end(true);
        }
    }

    #[test]
    fn taps_on_the_text_choose_the_caret_a_word_or_all_of_it() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let s = CanvasSession::new(400, 400);
        let words = TextInfo { width: 0.0, ..text("Hello there\nfriend") };
        let id = s.text_begin(None, words).unwrap();
        let info = s.layer_text(id).unwrap();
        // a canvas point on the caret before character `i`, halfway down its line
        let on = |i: u32| {
            let c = crate::text_caret(info.clone(), i);
            (c[0], (c[1] + c[2]) / 2.0)
        };
        // one tap: the caret at the place nearest, a little either side of it
        for i in [0, 3, 5, 8, 11, 12, 15, 18] {
            let (x, y) = on(i);
            assert_eq!(s.text_tap(x + 1.0, y, 1), Some(vec![i, i]), "{i}");
            assert_eq!(s.text_tap(x - 1.0, y + 3.0, 1), Some(vec![i, i]), "{i}");
        }
        // past a line's end, above or below the text: that line's end, the first line, the last
        let (end, y) = on(11);
        assert_eq!(s.text_tap(end + 80.0, y, 1), Some(vec![11, 11]));
        assert_eq!(s.text_tap(on(2).0, -500.0, 1), Some(vec![2, 2]));
        assert_eq!(s.text_tap(on(14).0, 900.0, 1), Some(vec![14, 14]));
        // two: the word there (in "there", after "Hello" and on its last letter); three: all
        let (x, y) = on(8);
        assert_eq!(s.text_tap(x, y, 2), Some(vec![6, 11]));
        assert_eq!(s.text_tap(on(5).0 - 1.0, on(5).1, 2), Some(vec![0, 5]));
        assert_eq!(s.text_tap(on(17).0, on(17).1, 2), Some(vec![12, 18]));
        assert_eq!(s.text_tap(x, y, 3), Some(vec![0, 18]));
        // the word chosen is what a look picked changes
        let [start, end] = s.text_tap(x, y, 2).unwrap()[..] else { panic!() };
        let now = s.text_restyle(start, end, TextStyleChange::Size { size: 30.0 }).unwrap();
        let sizes: Vec<(u32, f32)> = now.each_run().iter().map(|r| (r.len, r.size)).collect();
        assert_eq!(sizes, [(6, 20.0), (5, 30.0), (7, 20.0)]);
        // capitals: a letter that shows as two is still one place
        let caps = TextInfo { all_caps: true, ..text("straße x") };
        assert!(s.set_text(caps).is_some());
        let caps = s.layer_text(id).unwrap();
        let after = crate::text_caret(caps.clone(), 6);
        assert_eq!(s.text_tap(after[0] + 1.0, (after[1] + after[2]) / 2.0, 1), Some(vec![6, 6]));
        // vertical text shows no caret, so taps choose nothing
        assert!(s.set_text(TextInfo { vertical: true, ..caps }).is_some());
        assert_eq!(s.text_tap(110.0, 60.0, 1), None);
        s.text_end(true);
        assert_eq!(s.text_tap(110.0, 60.0, 1), None);
    }

    /// Text layer `id`'s pixels, all the canvas's work done first.
    fn layer_pixels(s: &CanvasSession, id: u64) -> Vec<u8> {
        let mut st = s.shared.lock();
        st.flush();
        let gpu = st.gpu.clone().unwrap();
        st.canvas.as_ref().unwrap().read_layer(&gpu, procraft_engine::document::LayerId(id)).unwrap()
    }

    /// `text` on a layer of its own, drawn and kept.
    fn text_layer(s: &CanvasSession, words: &str) -> u64 {
        let id = s.text_begin(None, TextInfo { size: 40.0, y: 150.0, width: 0.0, ..text(words) }).unwrap();
        assert!(s.draw_text_into_layer());
        s.text_end(true);
        id
    }

    fn matrix(m: &[f32]) -> Affine {
        Affine { a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5] }
    }

    /// The most two pictures differ by in a channel.
    fn most_apart(a: &[u8], b: &[u8]) -> u8 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
    }

    /// "Hello" on a layer of its own, turned a twelfth of a turn and made twice as big by a
    /// transform: its layer, its map, and its pixels as the first drawing left them.
    fn turned_hello(s: &CanvasSession) -> (u64, Affine, Vec<u8>) {
        let id = text_layer(s, "Hello");
        let first = layer_pixels(s, id);
        // the transform takes it (it once had to be rasterized first: discord)
        let b = s.transform_begin().expect("a text layer transforms as it is");
        s.transform_set_angle(30.0).unwrap();
        s.transform_set_size(b.width * 2.0, b.height * 2.0).unwrap();
        assert_eq!(s.transform_end(true), None, "nothing rasterized to tell");
        (id, matrix(&s.text_matrix(id)), first)
    }

    #[test]
    fn text_a_transform_scales_and_turns_stays_text_drawn_sharp_where_it_went() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let (id, m, first) = turned_hello(&s);
        // still text, carried by a map twice as big and turned a twelfth of a turn
        let info = s.layer_text(id).expect("still text");
        assert!((m.a.hypot(m.b) - 2.0).abs() < 0.01, "{m:?}");
        assert!((m.b.atan2(m.a).to_degrees() - 30.0).abs() < 0.1, "{m:?}");
        // its letters drawn again where it went, as sharp as text drawn there (not its first
        // drawing enlarged)
        let sharp = crate::text_draw::draw_text_within(&info, m, IRect::from_size(400, 400));
        let now = layer_pixels(&s, id);
        assert!(most_apart(&now, &sharp) <= 1, "redrawn from its text");
        assert!(now.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 2000, "its letters show");
        // undone, as it was (no map); redone, turned again
        assert!(s.undo().is_some());
        assert_eq!(s.text_matrix(id), vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!(layer_pixels(&s, id), first);
        assert!(s.redo().is_some());
        assert_eq!(matrix(&s.text_matrix(id)), m);
        assert!(most_apart(&layer_pixels(&s, id), &sharp) <= 1);
    }

    #[test]
    fn text_a_transform_moves_before_any_font_is_read_keeps_its_letters() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Hello");
        let covered = |px: &[u8]| px.as_chunks::<4>().0.iter().map(|p| u64::from(p[3])).sum::<u64>();
        let first = layer_pixels(&s, id);
        assert!(covered(&first) > 0);
        // the app started again, its text's fonts not given yet
        crate::text_draw::NONE_READ.set(true);
        s.transform_begin().unwrap();
        s.transform_set_angle(90.0).unwrap();
        s.transform_end(true);
        crate::text_draw::NONE_READ.set(false);
        let now = layer_pixels(&s, id);
        assert!(now != first, "turned");
        let (was, is) = (covered(&first), covered(&now));
        assert!(is.abs_diff(was) * 20 < was, "its letters as the transform left them: {was}, {is}");
        assert!(s.layer_text(id).is_some(), "still text");
        assert!((matrix(&s.text_matrix(id)).b.abs() - 1.0).abs() < 0.01);
        assert!(s.undo().is_some());
        assert_eq!(layer_pixels(&s, id), first);
    }

    #[test]
    fn text_in_a_font_not_on_this_device_keeps_its_letters_as_a_transform_moves_it() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Hello");
        let covered = |px: &[u8]| px.as_chunks::<4>().0.iter().map(|p| u64::from(p[3])).sum::<u64>();
        let first = covered(&layer_pixels(&s, id));
        // as opened from another device: set in a font imported there, and drawn here it would come
        // out otherwise (here far bigger, whatever typeface stands in for it)
        {
            let mut st = s.shared.lock();
            let layer = procraft_engine::document::LayerId(id);
            let mut t = st.doc.layer(layer).unwrap().text.clone().unwrap();
            t.font = "file:/data/fonts/A Font Not Here 91.ttf".to_owned();
            t.size = 120.0;
            assert!(st.doc.set_text(layer, t));
        }
        let b = s.transform_begin().unwrap();
        let (cx, cy) = ((b.corners[0] + b.corners[4]) / 2.0, (b.corners[1] + b.corners[5]) / 2.0);
        s.transform_grab(TransformHandle::Move, cx, cy);
        s.transform_drag(cx + 30.0, cy + 12.0).unwrap();
        s.transform_release().unwrap();
        assert_eq!(s.transform_end(true), None);
        let now = covered(&layer_pixels(&s, id));
        assert!(now.abs_diff(first) * 20 < first, "its letters as they were drawn: {first}, {now}");
        // still text, where it went
        let t = s.layer_text(id).expect("still text");
        // (a generic font is drawn in what each device has: such text is drawn again, sharp, as ever)
        for font in ["inter", "casual", ""] {
            assert!(crate::text_draw::has_fonts_of(&TextInfo { font: font.to_owned(), ..t.clone() }), "{font:?}");
        }
        assert!(!crate::text_draw::has_fonts_of(&t));
        assert!((t.x - 130.0).abs() < 1e-3 && (t.y - 162.0).abs() < 1e-3, "{} {}", t.x, t.y);
    }

    #[test]
    fn text_a_transform_turned_is_edited_where_it_is() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let (id, m, _) = turned_hello(&s);
        // Edit Text after: its words change where it is, turned and scaled with it
        assert_eq!(s.text_begin(Some(id), s.layer_text(id).unwrap()), Some(id));
        let more = s.set_text(TextInfo { text: "Hello there".to_owned(), ..s.layer_text(id).unwrap() }).unwrap();
        assert_eq!(matrix(&s.text_matrix(id)), m, "its map stays as its words change");
        assert!(s.draw_text_into_layer());
        // a tap beside a letter (on the canvas, turned with it) puts the caret there
        for i in [3, 7, 11] {
            let caret = crate::text_caret(more.clone(), i);
            let at = m.apply(Vec2::new(caret[0] + 1.0, (caret[1] + caret[2]) / 2.0));
            assert_eq!(s.text_tap(at.x, at.y, 1), Some(vec![i, i]), "{i}");
        }
        let caret = crate::text_caret(more.clone(), 11);
        // its box's right side is where its map takes it (the view shows the canvas as it is)
        let side = crate::text_box(more.clone());
        let right = m.apply(Vec2::new(side[0] + side[2], side[1] + side[3] / 2.0));
        assert_eq!(s.text_side_at(right.x, right.y, 4.0), Some(TextSide::Right));
        s.text_end(true);
        assert_eq!(matrix(&s.text_matrix(id)), m, "its map stays");
        let edited = crate::text_draw::draw_text_within(&s.layer_text(id).unwrap(), m, IRect::from_size(400, 400));
        assert!(most_apart(&layer_pixels(&s, id), &edited) <= 1, "drawn where it is");
        // a touch on its last letter when not editing finds this text, turned as it is (and none
        // where it would be unturned)
        let on = m.apply(Vec2::new(caret[0] - 4.0, (caret[1] + caret[2]) / 2.0));
        let st = s.shared.lock();
        assert_eq!(super::text_under(&st, on.x, on.y).map(|l| l.0), Some(id));
        assert_eq!(super::text_under(&st, caret[0] - 4.0, (caret[1] + caret[2]) / 2.0), None);
    }

    #[test]
    fn text_a_transform_only_moves_keeps_its_place_as_its_origin() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Moved");
        let b = s.transform_begin().unwrap();
        let (cx, cy) = ((b.corners[0] + b.corners[4]) / 2.0, (b.corners[1] + b.corners[5]) / 2.0);
        s.transform_grab(TransformHandle::Move, cx, cy);
        s.transform_drag(cx + 30.0, cy + 12.0).unwrap();
        s.transform_release().unwrap();
        assert_eq!(s.transform_end(true), None);
        let t = s.layer_text(id).expect("still text");
        assert!((t.x - 130.0).abs() < 1e-3 && (t.y - 162.0).abs() < 1e-3, "{} {}", t.x, t.y);
        assert_eq!(s.text_matrix(id), vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let drawn = crate::text_draw::draw_text_within(&t, Affine::IDENTITY, IRect::from_size(400, 400));
        assert!(most_apart(&layer_pixels(&s, id), &drawn) <= 1);
    }

    #[test]
    fn a_text_edited_after_the_canvas_is_flipped_or_cropped_stays_where_it_shows() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Hello");
        // the columns its letters show in, first and last
        let shown = |s: &CanvasSession, across: usize| {
            let px = layer_pixels(s, id);
            let painted = px.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 40).map(|(i, _)| i % across);
            painted.fold((usize::MAX, 0), |(a, b), x| (a.min(x), b.max(x)))
        };
        // Edit Text, a letter more, and kept
        let edit = |s: &CanvasSession, words: &str| {
            assert_eq!(s.text_begin(Some(id), s.layer_text(id).unwrap()), Some(id));
            assert!(s.set_text(TextInfo { text: words.to_owned(), ..s.layer_text(id).unwrap() }).is_some());
            assert!(s.draw_text_into_layer());
            s.text_end(true);
        };
        let first = shown(&s, 400);
        assert!(first.0 < 120, "{first:?}");
        s.flip_canvas(true);
        let flipped = shown(&s, 400);
        assert!(flipped.1 > 280, "{flipped:?}");
        edit(&s, "Hellol");
        let after = shown(&s, 400);
        assert!(after.1.abs_diff(flipped.1) <= 1, "it begins where it did: {flipped:?}, {after:?}");
        // the edit and the flip undone: as it was, and where it was
        s.undo();
        s.undo();
        assert_eq!(s.text_matrix(id), vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!(shown(&s, 400), first);
        // 60 off the left
        assert!(s.crop_canvas(60.0, 0.0, 340.0, 400.0, 0.0, false, 0, 0));
        assert_eq!(shown(&s, 340).0, first.0 - 60);
        edit(&s, "Hellol");
        assert!(shown(&s, 340).0.abs_diff(first.0 - 60) <= 1, "{:?}", shown(&s, 340));
    }

    #[test]
    fn undo_after_a_crop_does_not_take_another_step_for_a_text_edit() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Hello");
        let last = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.flush();
            st.canvas.as_ref().unwrap().undo_step()
        };
        assert_eq!(s.text_undo_layer(), Some(id));
        let edited = last(&s).unwrap();
        // the cropped canvas counts its steps from the first: one numbered as the text's was
        assert!(s.crop_canvas(0.0, 0.0, 300.0, 300.0, 0.0, false, 0, 0));
        assert_eq!(last(&s), None);
        for _ in 0..edited {
            assert_ne!(s.add_layer(), 0);
        }
        assert_eq!(last(&s), Some(edited));
        assert_eq!(s.text_undo_layer(), None);
        // the layers and the crop undone, the text's own step is the next again
        for _ in 0..=edited {
            s.undo();
        }
        assert_eq!(last(&s), Some(edited));
        assert_eq!(s.text_undo_layer(), Some(id));
    }

    #[test]
    fn text_a_transform_distorts_or_cuts_is_rasterized_and_said_once() {
        crate::add_text_font(include_bytes!("../../../android/app/src/main/assets/fonts/Inter-Regular.ttf").to_vec());
        let Some(s) = session(Affine::IDENTITY) else { return };
        let id = text_layer(&s, "Bent");
        // a corner pulled in Distort: no one map holds it
        let b = s.transform_begin().unwrap();
        s.transform_set_kind(crate::TransformKind::Distort);
        s.transform_grab(TransformHandle::Corner { index: 2 }, b.corners[4], b.corners[5]);
        s.transform_drag(b.corners[4] + 40.0, b.corners[5] + 25.0).unwrap();
        s.transform_release().unwrap();
        assert_eq!(s.transform_end(true).as_deref(), Some("Text Layers Rasterized"));
        assert!(s.layer_text(id).is_none(), "rasterized as it shows");
        assert_eq!(s.take_failure(), None, "told once");
        // undone, text again
        assert!(s.undo().is_some());
        assert!(s.layer_text(id).is_some());
        // Distort only moving it keeps it text
        s.transform_begin().unwrap();
        s.transform_set_kind(crate::TransformKind::Distort);
        s.transform_apply(crate::TransformAction::Rotate45).unwrap();
        assert_eq!(s.transform_end(true), None);
        assert!(s.layer_text(id).is_some(), "turned in Distort, still text");
        // a selection cutting part of it out: rasterized
        s.transform_set_kind(crate::TransformKind::Freeform);
        s.select_shape(false, 0.0, 0.0, 400.0, 170.0, crate::SelectionJoin::Add);
        let b = s.transform_begin().unwrap();
        s.transform_grab(TransformHandle::Move, b.corners[0] + 2.0, b.corners[1] + 2.0);
        s.transform_drag(b.corners[0] + 22.0, b.corners[1] + 2.0).unwrap();
        s.transform_release().unwrap();
        assert_eq!(s.transform_end(true).as_deref(), Some("Text Layers Rasterized"));
        assert!(s.layer_text(id).is_none());
    }
}
