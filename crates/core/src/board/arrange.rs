//! Arranging the pictures by hand: a mode a plugin turns on (`pictures.arrange`) and the app carries
//! out, the same in every interface. In place of painting, a tap picks the picture on top there, a
//! drag moves what is picked, the nodes of the box round it scale it (or crop it), the one on a stalk
//! turns it, and a drag where nothing lies moves the canvas. Two fingers move, zoom and turn the
//! canvas as ever. The box is drawn by the GPU with the pictures; the plugin is told what is picked
//! and what changed. While it is off the touches never look at the pictures.

use std::sync::Arc;

use procraft_engine::board::{self, BoardPicture, Drag, Grip, NODES};
use procraft_engine::document::Document;
use procraft_engine::geom::{Affine, Vec2};
use procraft_gpu::BoardMark;

use crate::plugin_host::HostShared;
use crate::{CanvasSession, State};

/// How near a node a touch takes it, points; and how far it goes before it is a drag.
const NODE_GRAB: f32 = 22.0;
const DRAG_SLOP: f32 = 6.0;
/// How far out of the box the turning node stands, points.
const STALK: f32 = 30.0;

/// The accent the box and its nodes are drawn in, and their rim (sRGB, how much they cover).
const ACCENT: [f32; 4] = [0.0, 0.463, 0.992, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The pictures being arranged by hand: for which plugin, and how.
pub(crate) struct Arranging {
    plugin: Arc<HostShared>,
    /// The nodes crop the one picture picked rather than scale it.
    pub(super) crop: bool,
    /// A tap adds a picture to those picked, or takes it away.
    several: bool,
    press: Option<Press>,
    /// What the plugin was last told: the pictures, and those picked.
    told: (Vec<BoardPicture>, Vec<u64>),
    /// The person picked or moved some while a plugin's step was open: told once it ends.
    by_hand: bool,
}

impl Arranging {
    /// The same, no touch on it.
    pub(super) fn let_go(mut self) -> Arranging {
        self.press = None;
        self
    }
}

/// A touch arranging them.
struct Press {
    /// Where it came down, window pixels and on the canvas.
    from: (f32, f32),
    at: Vec2,
    /// The node it took, or what is under it (none: nothing).
    grip: Option<Grip>,
    under: Option<u64>,
    /// The drag once it is one, and the document as it was before.
    drag: Option<(Drag, Box<Document>)>,
    /// It moves the canvas, where nothing lay under it.
    pans: bool,
}

/// What a touch arranging the pictures asks of the touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arranged {
    Nothing,
    /// The canvas is to move with it.
    Pans,
}

/// The nodes of the box `frame` on the window and what each takes: its corners and the middles of
/// its sides (those only where the box is big enough to tell them apart), and unless they crop the
/// one it turns by, on a stalk out of its top.
fn nodes_of(frame: Affine, to_screen: Affine, scale: f32, crop: bool) -> Vec<(Grip, Vec2)> {
    let at = |u: Vec2| to_screen.apply(frame.apply(u));
    let [tl, tr, _, bl] = board::CORNERS.map(at);
    let (across, down) = (tl.distance(tr), tl.distance(bl));
    let room = 2.5 * NODE_GRAB * scale;
    let mut nodes = Vec::with_capacity(NODES.len() + 1);
    for (i, u) in NODES.into_iter().enumerate() {
        let shows = match i {
            0..=3 => true,
            4 | 6 => across >= room,
            _ => down >= room,
        };
        if shows {
            nodes.push((if crop { Grip::Crop(i) } else { Grip::Scale(i) }, at(u)));
        }
    }
    if !crop {
        let (top, middle) = (at(Vec2::new(0.5, 0.0)), at(Vec2::new(0.5, 0.5)));
        let up = (top - middle).normalized_or(Vec2::new(0.0, -1.0));
        nodes.push((Grip::Turn, top + up * (STALK * scale)));
    }
    nodes
}

impl State {
    /// Whether pictures can be laid on what is open: a flat canvas of the app's own.
    pub(super) fn lays_pictures(&self) -> bool {
        self.scene.is_none() && self.sphere.is_none() && self.plugin_artwork.is_none()
    }

    /// Whether the touches arrange the pictures: turned on, its plugin still running, and no
    /// other work of the canvas's own taking them.
    pub(crate) fn arranges(&self) -> bool {
        self.board.arranging.as_ref().is_some_and(|a| !a.plugin.stopping())
            && self.board.on
            && self.lays_pictures()
            && self.settled()
    }

    /// The box round the pictures picked and its nodes, window pixels.
    pub(super) fn board_marks(&self) -> Vec<BoardMark> {
        let (Some(arranging), Some(view)) = (self.board.arranging.as_ref(), self.view) else { return Vec::new() };
        let picked = &self.board.picked;
        let Some(frame) = board::box_round(&self.doc.board, picked) else { return Vec::new() };
        let (to_screen, s) = (view.to_screen(), self.interface_scale());
        let point = |p: Vec2| [p.x, p.y];
        let line = |a: Vec2, b: Vec2, half: f32| BoardMark {
            from: point(a),
            to: point(b),
            half: half * s,
            rim: 0.0,
            colour: ACCENT,
            rim_colour: ACCENT,
        };
        let outline = |frame: Affine, half: f32| {
            let [a, b, c, d] = board::CORNERS.map(|u| to_screen.apply(frame.apply(u)));
            [line(a, b, half), line(b, c, half), line(c, d, half), line(d, a, half)]
        };
        let mut marks = Vec::new();
        // several: each has a thin line of its own inside the box
        if picked.len() > 1 {
            for p in self.doc.board.iter().filter(|p| picked.contains(&p.id)) {
                marks.extend(outline(p.frame(), 0.4));
            }
        }
        marks.extend(outline(frame, 0.75));
        let crop = arranging.crop && picked.len() == 1;
        let nodes = nodes_of(frame, to_screen, s, crop);
        if let Some((_, turn)) = nodes.iter().find(|(grip, _)| *grip == Grip::Turn) {
            marks.push(line(to_screen.apply(frame.apply(Vec2::new(0.5, 0.0))), *turn, 0.75));
        }
        // (a crop's nodes the other way about, to tell the two apart)
        let (colour, rim_colour) = if crop { (WHITE, ACCENT) } else { (ACCENT, WHITE) };
        let node =
            |at: Vec2| BoardMark { from: point(at), to: point(at), half: 6.5 * s, rim: 1.5 * s, colour, rim_colour };
        marks.extend(nodes.into_iter().map(|(_, at)| node(at)));
        marks
    }

    /// The plugin arranging the pictures told what is picked, and whether they changed, if either
    /// did since it was last told. Never of what a plugin did itself.
    pub(crate) fn tell_board(&mut self) {
        let Some(arranging) = self.board.arranging.as_mut() else { return };
        if arranging.plugin.stopping() {
            self.board.arranging = None;
            self.needs_frame = true;
            return;
        }
        // (a drag tells as it lifts)
        if self.plugin_stepping > 0 || arranging.press.as_ref().is_some_and(|p| p.drag.is_some()) {
            return;
        }
        let changed = arranging.told.0 != self.doc.board;
        if changed {
            self.board.picked.retain(|id| self.doc.board.iter().any(|p| p.id == *id));
        }
        if changed || arranging.told.1 != self.board.picked {
            arranging.told = (self.doc.board.clone(), self.board.picked.clone());
            arranging.plugin.post(serde_json::json!({
                "type": "pictures", "selected": self.board.picked, "arranging": true, "changed": changed,
            }));
        }
    }

    /// The pictures and those picked as they are now taken as told (see [`State::tell_board`]).
    pub(crate) fn told_board(&mut self) {
        let Some(arranging) = self.board.arranging.as_mut() else { return };
        // (what was done by hand meanwhile is told, with the frame asked for next)
        if std::mem::take(&mut arranging.by_hand) {
            return;
        }
        self.board.picked.retain(|id| self.doc.board.iter().any(|p| p.id == *id));
        arranging.told = (self.doc.board.clone(), self.board.picked.clone());
    }

    /// The drag under way called off, what it moved as it was.
    pub(super) fn let_go_of_drag(&mut self) {
        let press = self.board.arranging.as_mut().and_then(|a| a.press.take());
        if let Some((_, before)) = press.and_then(|p| p.drag) {
            self.doc.board = before.board;
        }
    }

    /// Arranging ended by the app (a brush chosen): its plugin told.
    pub(crate) fn end_arranging(&mut self) {
        self.let_go_of_drag();
        let Some(arranging) = self.board.arranging.take() else { return };
        self.needs_frame = true;
        if !arranging.plugin.stopping() {
            arranging.plugin.post(serde_json::json!({
                "type": "pictures", "selected": self.board.picked, "arranging": false, "changed": false,
            }));
        }
    }
}

impl CanvasSession {
    /// The touches arrange the pictures for `plugin` from now on, its nodes cropping with `crop`
    /// and a tap adding to those picked with `several`; none: they paint again. False where there is
    /// no canvas to arrange them on.
    pub(crate) fn board_arrange(&self, plugin: Option<Arc<HostShared>>, crop: bool, several: bool) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if !st.lays_pictures() {
            return false;
        }
        st.let_go_of_drag();
        st.board.arranging = plugin.map(|plugin| {
            let told = (st.doc.board.clone(), st.board.picked.clone());
            Arranging { plugin, crop, several, press: None, told, by_hand: false }
        });
        self.shared.frame(st);
        true
    }

    /// A touch comes down at window point `at` while the pictures are arranged: it takes a node of
    /// the box, or what is under it.
    pub(crate) fn arrange_press(&self, at: (f32, f32)) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(view) = st.view else { return };
        let (p, to_screen, s) = (Vec2::new(at.0, at.1), view.to_screen(), st.interface_scale());
        let Some(on_canvas) = view.screen_to_canvas(p) else { return };
        let frame = board::box_round(&st.doc.board, &st.board.picked);
        let one = st.board.picked.len() == 1;
        let Some(arranging) = st.board.arranging.as_mut() else { return };
        // the nearest node within reach: a small box leaves room to take it by its middle
        let grip = frame.and_then(|frame| {
            let [tl, tr, _, bl] = board::CORNERS.map(|u| to_screen.apply(frame.apply(u)));
            let small = tl.distance(tr).min(tl.distance(bl));
            let reach = (small / 3.0).clamp(10.0 * s, NODE_GRAB * s);
            nodes_of(frame, to_screen, s, arranging.crop && one)
                .into_iter()
                .map(|(grip, node)| (grip, node.distance(p)))
                .filter(|(_, d)| *d <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(grip, _)| grip)
        });
        let under = board::top_at(&st.doc.board, on_canvas).and_then(|i| st.doc.board.get(i)).map(|p| p.id);
        arranging.press = Some(Press { from: at, at: on_canvas, grip, under, drag: None, pans: false });
    }

    /// That touch moves to `at`: what it took is dragged, once it has gone far enough to be a drag.
    /// `several`: what it takes joins those picked.
    pub(crate) fn arrange_drag(&self, at: (f32, f32), several: bool) -> Arranged {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let s = st.interface_scale();
        let to = st.view.and_then(|v| v.screen_to_canvas(Vec2::new(at.0, at.1)));
        let (Some(to), Some(arranging)) = (to, st.board.arranging.as_mut()) else { return Arranged::Nothing };
        let several = several || arranging.several;
        let Some(press) = arranging.press.as_mut() else { return Arranged::Nothing };
        if press.pans {
            return Arranged::Pans;
        }
        if press.drag.is_none() {
            if (at.0 - press.from.0).hypot(at.1 - press.from.1) < DRAG_SLOP * s {
                return Arranged::Nothing;
            }
            // what is picked moves wherever it is taken, under another picture or not
            let picked = &mut st.board.picked;
            let on_picked = |p: &BoardPicture| picked.contains(&p.id) && p.holds(press.at);
            if press.grip.is_none() && !st.doc.board.iter().any(on_picked) {
                match press.under {
                    Some(id) if several => picked.push(id),
                    Some(id) => *picked = vec![id],
                    None => {
                        press.pans = true;
                        return Arranged::Pans;
                    }
                }
            }
            let grip = press.grip.unwrap_or(Grip::Move);
            let Some(drag) = Drag::begin(&st.doc.board, picked, grip, press.at) else { return Arranged::Nothing };
            press.drag = Some((drag, Box::new(st.doc.clone())));
        }
        arranging.by_hand |= st.plugin_stepping > 0;
        if let Some((drag, _)) = &press.drag {
            for moved in drag.to(to) {
                if let Some(p) = st.doc.board.iter_mut().find(|p| p.id == moved.id) {
                    *p = moved;
                }
            }
        }
        self.shared.frame(st);
        Arranged::Nothing
    }

    /// That touch lifts: a drag is kept, as an undo step; a tap picks the picture on top there (with
    /// `several` it joins those picked, or leaves them), or with none there nothing. Called off, all
    /// is as it was.
    pub(crate) fn arrange_release(&self, several: bool, cancelled: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(arranging) = st.board.arranging.as_mut() else { return };
        let several = several || arranging.several;
        let Some(press) = arranging.press.take() else { return };
        arranging.by_hand |= st.plugin_stepping > 0;
        let picked = &mut st.board.picked;
        match (press.drag, press.under) {
            (Some((_, before)), _) if cancelled => st.doc.board = before.board,
            (Some((drag, before)), _) => {
                if st.doc.board != before.board {
                    let crops = matches!(drag.grip, Grip::Crop(_));
                    let name = if crops { crate::message!("crop picture") } else { crate::message!("move pictures") };
                    st.record_board(name, None, *before);
                }
            }
            _ if cancelled || press.pans || press.grip.is_some() => {}
            (None, Some(id)) if several && picked.contains(&id) => picked.retain(|p| *p != id),
            (None, Some(id)) if several => picked.push(id),
            (None, Some(id)) => *picked = vec![id],
            (None, None) if several => {}
            (None, None) => picked.clear(),
        }
        self.shared.frame(st);
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Whether a plugin has the touches arrange the pictures laid round the canvas (the app then
    /// keeps its panel from covering all of the canvas).
    pub fn arranging_pictures(&self) -> bool {
        self.shared.lock().arranges()
    }
}
