//! Pictures laid in the canvas's own space, over the art and anywhere around it: where each lies,
//! how it shows, and how they are moved, scaled, turned and cropped by hand. They are no layers:
//! nothing of them is in the artwork's picture. Their placement is in the document (so undo, a
//! crop and a flip of the canvas carry it), their pixels in files of their own.

use crate::geom::{Affine, Vec2};

/// The most pictures an artwork has.
pub const MOST_PICTURES: usize = 64;

/// The least a picture can be made by hand, canvas pixels along its shorter side.
const LEAST_SIDE: f32 = 1.0;

/// The least of a picture a crop leaves each way, a share of it.
const LEAST_CROP: f32 = 0.01;

/// A box this many degrees from a right angle snaps onto it as it is turned.
const SNAP_DEGREES: f32 = 3.0;

/// The furthest a picture can lie from the canvas's corner, canvas pixels.
const FURTHEST: f32 = 1.0e6;

/// One of an artwork's pictures.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BoardPicture {
    /// Its own in the artwork, never another's (the layers' and pictures' ids are one count).
    pub id: u64,
    /// The file of its pixels, named by what is in it.
    pub file: u64,
    /// Its width and height, its own pixels as it came (its file may hold it smaller).
    pub size: [f32; 2],
    /// Its own pixels to canvas pixels: `[a, b, c, d, e, f]`, as [`Affine`].
    pub place: [f32; 6],
    /// How much it shows, 0..1.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    pub opacity: f32,
    /// How much of its colour it keeps, 0 (its greys) to 1.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    pub saturation: f32,
    /// The part of it that shows: left, top, width and height, shares of it. The rest is kept.
    #[serde(default = "uncropped", skip_serializing_if = "is_uncropped")]
    pub crop: [f32; 4],
    /// Whether scaling it by hand keeps its shape.
    #[serde(default = "yes")]
    pub keep_shape: bool,
}

fn whole() -> f32 {
    1.0
}

fn is_whole(v: &f32) -> bool {
    *v == 1.0
}

/// The crop that leaves a picture whole.
pub const UNCROPPED: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn uncropped() -> [f32; 4] {
    UNCROPPED
}

fn is_uncropped(c: &[f32; 4]) -> bool {
    *c == UNCROPPED
}

fn yes() -> bool {
    true
}

/// `m` as [`BoardPicture::place`] keeps it.
pub fn place_of(m: Affine) -> [f32; 6] {
    [m.a, m.b, m.c, m.d, m.e, m.f]
}

/// The map [`BoardPicture::place`] keeps.
pub fn map_of([a, b, c, d, e, f]: [f32; 6]) -> Affine {
    Affine { a, b, c, d, e, f }
}

/// Whether `m` places a picture: numbers, not squashed flat, and not out of all reach.
pub fn places(m: Affine) -> bool {
    m.is_finite()
        && m.determinant().abs() > 1e-9
        && m.e.abs() <= FURTHEST
        && m.f.abs() <= FURTHEST
        && [m.a, m.b, m.c, m.d].iter().all(|v| v.abs() <= FURTHEST)
}

/// `crop` kept within the picture, something of it left; whole if it is no crop at all.
pub fn kept_crop(crop: [f32; 4]) -> [f32; 4] {
    if !crop.iter().all(|v| v.is_finite()) {
        return UNCROPPED;
    }
    let [x, y, w, h] = crop;
    let side = |at: f32, len: f32| {
        let at = at.clamp(0.0, 1.0 - LEAST_CROP);
        // (at the far edge what is left rounds to just under the least)
        (at, len.clamp(LEAST_CROP, ((((1.0 - at).max(LEAST_CROP)).max(LEAST_CROP)).max(LEAST_CROP)).max(LEAST_CROP)))
    };
    let ((x, w), (y, h)) = (side(x, w), side(y, h));
    [x, y, w, h]
}

impl BoardPicture {
    /// A picture `size` pixels, its pixels in `file`, placed by `place`, as it came.
    pub fn new(id: u64, file: u64, size: [f32; 2], place: Affine) -> BoardPicture {
        BoardPicture {
            id,
            file,
            size,
            place: place_of(place),
            opacity: 1.0,
            saturation: 1.0,
            crop: UNCROPPED,
            keep_shape: true,
        }
    }

    pub fn map(&self) -> Affine {
        map_of(self.place)
    }

    /// The unit square onto the part of it that shows, canvas pixels: (0, 0) its top left.
    pub fn frame(&self) -> Affine {
        let [w, h] = self.size;
        let [x, y, cw, ch] = self.crop;
        Affine { a: cw * w, b: 0.0, c: 0.0, d: ch * h, e: x * w, f: y * h }.then(self.map())
    }

    /// Whether canvas point `p` is on the part of it that shows.
    pub fn holds(&self, p: Vec2) -> bool {
        self.frame()
            .inverse()
            .map(|m| m.apply(p))
            .is_some_and(|u| (0.0..=1.0).contains(&u.x) && (0.0..=1.0).contains(&u.y))
    }

    /// As a file kept it, put right; none if it can't be a picture.
    pub fn repaired(mut self) -> Option<BoardPicture> {
        let sized = self.size.iter().all(|v| v.is_finite() && *v >= 1.0 && *v <= FURTHEST);
        if !sized || !places(self.map()) {
            return None;
        }
        let share = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        self.opacity = share(self.opacity);
        self.saturation = share(self.saturation);
        self.crop = kept_crop(self.crop);
        Some(self)
    }
}

/// The pictures a file lists, as many as can be read: one that can't is left out, never the
/// artwork with it.
pub(crate) fn readable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<BoardPicture>, D::Error> {
    let listed: serde_json::Value = serde::Deserialize::deserialize(d)?;
    let serde_json::Value::Array(listed) = listed else { return Ok(Vec::new()) };
    Ok(listed.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// `board` put right: each picture one that can be, its id its own, no more than an artwork has.
pub(crate) fn repaired(board: Vec<BoardPicture>) -> Vec<BoardPicture> {
    let mut seen = std::collections::HashSet::new();
    board.into_iter().filter_map(BoardPicture::repaired).filter(|p| seen.insert(p.id)).take(MOST_PICTURES).collect()
}

/// Every picture of `board` moved as the canvas's own pixels are by `m`.
pub(crate) fn follow(board: &mut [BoardPicture], m: Affine) {
    for p in board {
        let moved = p.map().then(m);
        if places(moved) {
            p.place = place_of(moved);
        }
    }
}

/// Which picture of `board` (its place in it) shows at canvas point `p`: the one on top.
pub fn top_at(board: &[BoardPicture], p: Vec2) -> Option<usize> {
    board.iter().rposition(|b| b.opacity > 0.0 && b.holds(p))
}

/// The box round the pictures picked: the unit square onto it, canvas pixels. One picture's lies
/// as it does; several share one along the canvas. None with nothing picked.
pub fn box_round(board: &[BoardPicture], picked: &[u64]) -> Option<Affine> {
    let mut held = board.iter().filter(|p| picked.contains(&p.id));
    let first = held.next()?;
    let Some(second) = held.next() else { return Some(first.frame()) };
    let (mut lo, mut hi) = (Vec2::new(f32::INFINITY, f32::INFINITY), Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
    for p in [first, second].into_iter().chain(held) {
        for corner in CORNERS {
            let at = p.frame().apply(corner);
            lo = Vec2::new(lo.x.min(at.x), lo.y.min(at.y));
            hi = Vec2::new(hi.x.max(at.x), hi.y.max(at.y));
        }
    }
    Some(Affine { a: hi.x - lo.x, b: 0.0, c: 0.0, d: hi.y - lo.y, e: lo.x, f: lo.y })
}

/// The unit square's corners in turn.
pub const CORNERS: [Vec2; 4] = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)];

/// The nodes of a box, on its unit square: its corners, then its sides' middles (top, right,
/// bottom, left).
pub const NODES: [Vec2; 8] = [
    CORNERS[0],
    CORNERS[1],
    CORNERS[2],
    CORNERS[3],
    Vec2::new(0.5, 0.0),
    Vec2::new(1.0, 0.5),
    Vec2::new(0.5, 1.0),
    Vec2::new(0.0, 0.5),
];

/// What a drag takes of the pictures picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// All of them.
    Move,
    /// One of [`NODES`], by its place: they are scaled about the node across from it.
    Scale(usize),
    /// The same of the one picture's crop: the sides it is on follow it.
    Crop(usize),
    /// They turn about the box's middle.
    Turn,
}

/// A drag of the pictures picked, from where it took them.
#[derive(Clone, Debug)]
pub struct Drag {
    pub grip: Grip,
    /// Where it came down, canvas pixels.
    from: Vec2,
    /// The box as it was.
    frame: Affine,
    /// The pictures it moves, as they were.
    pub before: Vec<BoardPicture>,
}

impl Drag {
    /// A drag taking `grip` of the pictures `picked` at canvas point `from`; none if there is
    /// nothing to take.
    pub fn begin(board: &[BoardPicture], picked: &[u64], grip: Grip, from: Vec2) -> Option<Drag> {
        let frame = box_round(board, picked)?;
        let before: Vec<BoardPicture> = board.iter().filter(|p| picked.contains(&p.id)).cloned().collect();
        if matches!(grip, Grip::Crop(_)) && before.len() != 1 {
            return None;
        }
        from.is_finite().then_some(Drag { grip, from, frame, before })
    }

    /// The pictures as they are with the drag at canvas point `to`.
    pub fn to(&self, to: Vec2) -> Vec<BoardPicture> {
        if !to.is_finite() {
            return self.before.clone();
        }
        let by = to - self.from;
        let moved = match self.grip {
            Grip::Crop(node) => return self.cropped(node, by),
            Grip::Move => Some(Affine::translate(by)),
            Grip::Scale(node) => self.scaled(node, by),
            Grip::Turn => Some(self.turned(to)),
        };
        let Some(m) = moved else { return self.before.clone() };
        let all = self.before.iter().all(|p| places(p.map().then(m)));
        let mut after = self.before.clone();
        if all {
            follow(&mut after, m);
        }
        after
    }

    /// The map that brings `node` along by `by`, the node across from it staying.
    fn scaled(&self, node: usize, by: Vec2) -> Option<Affine> {
        let u = *NODES.get(node)?;
        let still = Vec2::new(1.0 - u.x, 1.0 - u.y);
        let (at, anchor) = (self.frame.apply(u), self.frame.apply(still));
        // never smaller than a canvas pixel across, nor turned inside out
        let shorter = Vec2::new(self.frame.a, self.frame.b)
            .length()
            .min(Vec2::new(self.frame.c, self.frame.d).length())
            .max(1e-6);
        let least = (LEAST_SIDE / shorter).min(1.0);
        if self.before.iter().any(|p| p.keep_shape) {
            // along the line between the two nodes
            let way = at - anchor;
            let long = way.dot(way);
            if long <= 1e-9 {
                return None;
            }
            let s = ((at + by - anchor).dot(way) / long).max(least);
            return Some(Affine { a: s, d: s, e: anchor.x * (1.0 - s), f: anchor.y * (1.0 - s), ..Affine::IDENTITY });
        }
        // each way by how far the node went along it, on the box's own square
        let to_unit = self.frame.inverse()?;
        let went = to_unit.apply(at + by);
        let along = |u: f32, still: f32, went: f32| {
            if (u - still).abs() < 0.5 { 1.0 } else { ((went - still) / (u - still)).max(least) }
        };
        let (sx, sy) = (along(u.x, still.x, went.x), along(u.y, still.y, went.y));
        let about = Affine { a: sx, d: sy, e: still.x * (1.0 - sx), f: still.y * (1.0 - sy), ..Affine::IDENTITY };
        Some(to_unit.then(about).then(self.frame))
    }

    /// The turn about the box's middle that brings where the drag took it to `to`: onto a right
    /// angle where one picture comes near it, or several have turned near one.
    fn turned(&self, to: Vec2) -> Affine {
        let middle = self.frame.apply(Vec2::new(0.5, 0.5));
        let angle = |p: Vec2| (p.y - middle.y).atan2(p.x - middle.x);
        let mut turn = angle(to) - angle(self.from);
        let already = if let [one] = self.before.as_slice() { one.place[1].atan2(one.place[0]) } else { 0.0 };
        let quarter = std::f32::consts::FRAC_PI_2;
        let near = ((already + turn) / quarter).round() * quarter;
        if (already + turn - near).abs() <= SNAP_DEGREES.to_radians() {
            turn = near - already;
        }
        Affine::translate(Vec2::ZERO - middle).then(Affine::rotate(turn)).then(Affine::translate(middle))
    }

    /// The one picture with the sides of its crop `node` is on moved by `by`.
    fn cropped(&self, node: usize, by: Vec2) -> Vec<BoardPicture> {
        let mut after = self.before.clone();
        let (Some(p), Some(u)) = (after.first_mut(), NODES.get(node)) else { return after };
        let Some(to_own) = p.map().inverse() else { return after };
        // the drag in shares of the picture
        let went = Affine { e: 0.0, f: 0.0, ..to_own }.apply(by);
        let [w, h] = p.size;
        let (dx, dy) = (went.x / w, went.y / h);
        let [x, y, cw, ch] = p.crop;
        let side = |u: f32, at: f32, len: f32, by: f32| {
            let end = at + len;
            if u == 0.0 {
                let at = (at + by).clamp(0.0, (end - LEAST_CROP).max(0.0));
                (at, end - at)
            } else if u == 1.0 {
                let end = (end + by).clamp((at + LEAST_CROP).min(1.0), 1.0);
                (at, end - at)
            } else {
                (at, len)
            }
        };
        let ((x, cw), (y, ch)) = (side(u.x, x, cw, dx), side(u.y, y, ch, dy));
        p.crop = kept_crop([x, y, cw, ch]);
        after
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(id: u64, size: [f32; 2], place: Affine) -> BoardPicture {
        BoardPicture::new(id, id, size, place)
    }

    fn near(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 0.02
    }

    fn at(x: f32, y: f32) -> Affine {
        Affine::translate(Vec2::new(x, y))
    }

    #[test]
    fn the_picture_on_top_is_taken_by_the_part_of_it_that_shows() {
        let mut board = vec![picture(1, [100.0, 50.0], at(-200.0, 0.0)), picture(2, [100.0, 50.0], at(-150.0, 10.0))];
        // outside the canvas's edges; both there: the one on top
        assert_eq!(top_at(&board, Vec2::new(-190.0, 5.0)), Some(0));
        assert_eq!(top_at(&board, Vec2::new(-120.0, 30.0)), Some(1));
        assert_eq!(top_at(&board, Vec2::new(0.0, 0.0)), None);
        // cropped to its right half, its left half is no longer there to take
        board[1].crop = [0.5, 0.0, 0.5, 1.0];
        assert_eq!(top_at(&board, Vec2::new(-120.0, 30.0)), Some(0));
        assert_eq!(top_at(&board, Vec2::new(-80.0, 30.0)), Some(1));
        // one that doesn't show isn't taken
        board[1].opacity = 0.0;
        assert_eq!(top_at(&board, Vec2::new(-80.0, 30.0)), None);
        // turned a quarter about its corner, it lies to the left of it
        let turned = vec![picture(1, [100.0, 50.0], Affine::rotate(std::f32::consts::FRAC_PI_2))];
        assert_eq!(top_at(&turned, Vec2::new(-25.0, 50.0)), Some(0));
        assert_eq!(top_at(&turned, Vec2::new(25.0, 25.0)), None);
    }

    #[test]
    fn a_drag_moves_what_is_picked_and_nothing_else() {
        let board = vec![picture(1, [10.0, 10.0], at(0.0, 0.0)), picture(2, [10.0, 10.0], at(50.0, 0.0))];
        let drag = Drag::begin(&board, &[2], Grip::Move, Vec2::new(55.0, 5.0)).unwrap();
        let after = drag.to(Vec2::new(45.0, 25.0));
        assert_eq!(after.len(), 1);
        assert_eq!((after[0].id, after[0].place), (2, [1.0, 0.0, 0.0, 1.0, 40.0, 20.0]));
        assert!(Drag::begin(&board, &[], Grip::Move, Vec2::ZERO).is_none());
        // never so far that it can't be found again
        assert_eq!(drag.to(Vec2::new(1e9, 0.0)), drag.before);
        assert_eq!(drag.to(Vec2::new(f32::NAN, 0.0)), drag.before);
    }

    #[test]
    fn a_corner_scales_about_the_corner_across_keeping_the_shape_or_not() {
        let mut board = vec![picture(1, [100.0, 50.0], Affine::rotate(0.6).then(at(30.0, 40.0)))];
        let frame = board[0].frame();
        let (corner, across) = (frame.apply(Vec2::new(1.0, 1.0)), frame.apply(Vec2::ZERO));
        // twice as far from the corner across: twice the size, that corner where it was
        let to = across + (corner - across) * 2.0;
        let after = &Drag::begin(&board, &[1], Grip::Scale(2), corner).unwrap().to(to)[0];
        assert!(near(after.frame().apply(Vec2::new(1.0, 1.0)), to), "{after:?}");
        assert!(near(after.frame().apply(Vec2::ZERO), across));
        assert!((after.map().scale_factor() - 2.0).abs() < 1e-3);
        // pushed past the corner across it is as small as can be, never inside out
        let small = &Drag::begin(&board, &[1], Grip::Scale(2), corner).unwrap().to(across - (corner - across))[0];
        assert!(small.map().determinant() > 0.0 && places(small.map()), "{small:?}");
        // not keeping its shape: each side follows on its own
        board[0].keep_shape = false;
        let to = frame.apply(Vec2::new(3.0, 1.0));
        let wide = &Drag::begin(&board, &[1], Grip::Scale(2), corner).unwrap().to(to)[0];
        assert!(near(wide.frame().apply(Vec2::new(1.0, 1.0)), to), "{wide:?}");
        assert!(near(wide.frame().apply(Vec2::new(0.0, 1.0)), frame.apply(Vec2::new(0.0, 1.0))));
        // a side's middle moves that side alone
        let right = frame.apply(Vec2::new(1.0, 0.5));
        let to = frame.apply(Vec2::new(2.0, 0.9));
        let wide = &Drag::begin(&board, &[1], Grip::Scale(5), right).unwrap().to(to)[0];
        assert!(near(wide.frame().apply(Vec2::new(1.0, 0.5)), frame.apply(Vec2::new(2.0, 0.5))), "{wide:?}");
        assert!(near(wide.frame().apply(Vec2::new(0.0, 0.0)), across));
    }

    #[test]
    fn several_scale_and_turn_together_about_their_box() {
        let board = vec![picture(1, [10.0, 10.0], at(0.0, 0.0)), picture(2, [10.0, 20.0], at(30.0, 20.0))];
        let frame = box_round(&board, &[1, 2]).unwrap();
        assert_eq!(frame, Affine { a: 40.0, b: 0.0, c: 0.0, d: 40.0, e: 0.0, f: 0.0 });
        let after =
            Drag::begin(&board, &[1, 2], Grip::Scale(2), Vec2::new(40.0, 40.0)).unwrap().to(Vec2::new(80.0, 80.0));
        assert_eq!(after[1].place, [2.0, 0.0, 0.0, 2.0, 60.0, 40.0]);
        // turned by hand to 91 degrees: onto the right angle
        let drag = Drag::begin(&board, &[1, 2], Grip::Turn, Vec2::new(40.0, 20.0)).unwrap();
        let a = 91f32.to_radians();
        let after = drag.to(Vec2::new(20.0 + 20.0 * a.cos(), 20.0 + 20.0 * a.sin()));
        assert!(near(after[0].map().apply(Vec2::ZERO), Vec2::new(40.0, 0.0)), "{after:?}");
        // to 45, it is as it was turned
        let a = 45f32.to_radians();
        let after = drag.to(Vec2::new(20.0 + 20.0 * a.cos(), 20.0 + 20.0 * a.sin()));
        assert!((after[0].map().rotation() - a).abs() < 1e-4);
    }

    #[test]
    fn a_crop_is_dragged_in_the_picture_s_own_directions_and_keeps_something() {
        let board = vec![picture(1, [100.0, 50.0], Affine::rotate(std::f32::consts::FRAC_PI_2))];
        // its right side (which lies down the canvas, turned so) brought back by a quarter
        let drag = Drag::begin(&board, &[1], Grip::Crop(5), Vec2::new(-25.0, 100.0)).unwrap();
        let after = &drag.to(Vec2::new(-25.0, 75.0))[0];
        assert!((after.crop[2] - 0.75).abs() < 1e-4 && after.crop[0] == 0.0 && after.crop[3] == 1.0, "{after:?}");
        assert_eq!(after.place, board[0].place);
        // past the other side: a sliver stays; past the picture's end: all of it
        let sliver = &drag.to(Vec2::new(-25.0, -500.0))[0];
        assert!(sliver.crop[2] >= LEAST_CROP && sliver.repaired_crop());
        assert_eq!(drag.to(Vec2::new(-25.0, 500.0))[0].crop, UNCROPPED);
        // its top left corner moves two sides
        let drag = Drag::begin(&board, &[1], Grip::Crop(0), Vec2::ZERO).unwrap();
        let after = &drag.to(Vec2::new(-10.0, 20.0))[0];
        let want = [0.2, 0.2, 0.8, 0.8];
        assert!(after.crop.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4), "{after:?}");
        // either side dragged to the far edge or past it leaves the least there
        let one = vec![picture(1, [100.0, 200.0], at(0.0, 0.0))];
        for by in [Vec2::new(500.0, 500.0), Vec2::new(-500.0, -500.0), Vec2::new(99.0, 198.0)] {
            for grip in 0..8 {
                let [x, y, w, h] = Drag::begin(&one, &[1], Grip::Crop(grip), Vec2::ZERO).unwrap().to(by)[0].crop;
                assert!(w >= LEAST_CROP && h >= LEAST_CROP, "{grip} {by:?}: {w} {h}");
                assert!(x + w <= 1.0 + 1e-6 && y + h <= 1.0 + 1e-6, "{grip} {by:?}: {x} {y} {w} {h}");
            }
        }
        assert_eq!(kept_crop([0.99, 0.99, 0.5, 0.0]), [0.99, 0.99, LEAST_CROP, LEAST_CROP]);
        // a crop is one picture's
        let two = vec![board[0].clone(), picture(2, [1.0, 1.0], at(0.0, 0.0))];
        assert!(Drag::begin(&two, &[1, 2], Grip::Crop(0), Vec2::ZERO).is_none());
    }

    impl BoardPicture {
        fn repaired_crop(&self) -> bool {
            kept_crop(self.crop) == self.crop
        }
    }

    #[test]
    fn what_a_file_lists_is_read_as_far_as_it_can_be() {
        let listed = r#"{"board":[
            {"id":4,"file":9,"size":[10,20],"place":[1,0,0,1,5,6]},
            {"id":"five"}, 7,
            {"id":6,"file":9,"size":[10,20],"place":[0,0,0,0,5,6]},
            {"id":4,"file":9,"size":[10,20],"place":[1,0,0,1,5,6]},
            {"id":8,"file":9,"size":[10,20],"place":[1,0,0,1,5,6],"opacity":7,"crop":[0.9,0.0,0.5,1.0]}
        ]}"#;
        #[derive(serde::Deserialize)]
        struct File {
            #[serde(deserialize_with = "readable")]
            board: Vec<BoardPicture>,
        }
        let file: File = serde_json::from_str(listed).unwrap();
        assert_eq!(file.board.len(), 4);
        let board = repaired(file.board);
        assert_eq!(board.iter().map(|p| p.id).collect::<Vec<_>>(), [4, 8]);
        assert_eq!((board[0].opacity, board[0].saturation, board[0].keep_shape), (1.0, 1.0, true));
        assert_eq!(board[1].opacity, 1.0);
        assert!((board[1].crop[2] - 0.1).abs() < 1e-6, "{board:?}");
        // something else where the list should be: none
        let file: File = serde_json::from_str(r#"{"board":"no"}"#).unwrap();
        assert!(file.board.is_empty());
    }
}
