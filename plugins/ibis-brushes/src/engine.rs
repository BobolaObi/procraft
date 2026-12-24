//! Drawing a stroke dab by dab, as the app hands over its samples.
//!
//! - Dabs are spaced along the path at the brush's spacing times their thickness (counted as at
//!   most 30 px, or at least 3 px, when the brush's switches say so).
//! - A stroke's ends are timed, not measured in length: from its first sample the start eases from
//!   its start thickness and opacity to the brush's over [`START_RAMP_MS`] times its start duration,
//!   and the end over [`END_RAMP_MS`] times its end duration before the pen lifts (thickness eased
//!   out squared, opacity evenly); past 100 % each grows on towards [`MOST_RAMP_MS`]
//!   at 500 %. A value above 100 % swells the end. So the last part of a stroke is held until the pen
//!   lifts, when its end is known. A tap (the pen lifted where it went down) has no ends to ease: it
//!   lays one dab as thick as the brush is, at the hardest it was pressed.
//! - Pressure sets thickness and opacity (through their curves, smooth through their points, when
//!   switched on: cubic pieces whose handles follow the circle through each point and its neighbours), speed (on the screen, smoothed, its change per second capped) sets thickness,
//!   opacity and blur (a setting above 0 thins a slow stroke and fills out a fast one, below 0
//!   thins a fast one); jitter moves, sizes, fades, turns, blurs
//!   and colours each dab, and moves it along the path (spacing jitter, the step kept); blur goes
//!   evenly from its start to its middle and end over the ramps' times and picks a softer round tip.
//! - With dots, each dab sits on a grid of the thickness times the dot setting. With texture moving,
//!   each dab's texture is moved with it, away from where it lies fixed to the canvas.
//! - With anti-aliasing off, the size is whole pixels (at least one), each dab sits on the pixel
//!   grid (on a pixel's middle at an odd size, between four at an even one, unless the brush has
//!   dots), and its plain tip says it is hard (the dab's threshold word): the pixels it covers more
//!   than half of paint fully and the rest not at all, so its edges step by whole pixels. A blurred
//!   dab stays soft, and no dab is under a pixel across.
//! - Scatter lays particles (density of them a dab, or by the dab's area with an absolute particle
//!   size; their size a share of the thickness) within the dab's round, crowding its middle or its
//!   rim as their deviation says, turned by their angle about it with angle based on centre. Double lays an outline in the current colour, behind the paint the layer held
//!   before the stroke (the dab's behind flag), and its body over it in the brush's own colour; Watercolor lays a mix of its colour and the colour it picked up, carried
//!   along the stroke and diluted by its wetness.

use std::rc::Rc;

use crate::brush::{Brush, PATTERN_TIP, SOFT_TIPS};
use crate::format::{Kind, switch};

/// How long a ramp is at a duration of 100 %, ms: the start reaches 90 % of the way in about 68 ms
/// and the end in about 34 ms, at any speed.
pub const START_RAMP_MS: f32 = 100.0;
pub const END_RAMP_MS: f32 = 50.0;
/// How long a ramp is at a duration of 500 %, ms: past 100 % both grow evenly up to it.
pub const MOST_RAMP_MS: f32 = 500.0;
/// Speed is measured on the screen: canvas pixels times how many dp each spans, which the app tells
/// as a stroke starts ([`seen_at`]). Where it doesn't (an app older than that, or a stroke drawn on
/// no view, a brush's sample) this is the view the captures were drawn in (a 2048 px canvas fit to a
/// 640 dp wide screen): dp a canvas pixel.
pub const VIEW_SCALE: f32 = 0.3125;
/// The screen speed (dp a second) where speed starts to tell, and where it tells fully.
pub const SPEED_FROM: f32 = 500.0;
pub const SPEED_FULL: f32 = 2500.0;
/// The most a point's speed changes from the point before's, dp a second per second.
pub const SPEED_ACCELERATION: f32 = 24_000.0;
/// How strongly a Watercolor dab lays what it carries with no colour mix (the rest is mix).
const WATER_STRENGTH: f32 = 0.3;
/// The widest and narrowest a dab counts for its spacing when the brush's switches say so, px.
pub const SPACING_MOST: f32 = 30.0;
pub const SPACING_LEAST: f32 = 3.0;
/// The least spacing, canvas pixels, of a dab under [`LEAST_STEP_BELOW`] px across with anti-aliasing
/// and MSAA both on; any other dab has none (but [`SAFE_STEP`], so a dab of no size still moves on).
pub const LEAST_STEP: f32 = 0.45;
pub const LEAST_STEP_BELOW: f32 = 48.0;
const SAFE_STEP: f32 = 0.05;
/// How far past the last dab the pen must lift for a dab of its own there, canvas pixels.
const END_DAB_GAP: f32 = 0.5;
/// A stroke whose pen never got further from where it went down than this share of the brush's size
/// (a pixel at least) is a tap.
pub const TAP_REACH: f32 = 0.1;
/// A brush with anti-aliasing off: each pixel its tip covers more than half of paints fully,
/// the rest not at all, and a dab is never under a pixel across (turning anti-aliasing off raises the
/// least thickness to 1 px).
pub const HARD_THRESHOLD: f32 = 0.5;
pub const HARD_LEAST: f32 = 1.0;

/// What a stroke starts with: the colour, the size the slider asks for (canvas pixels), a seed, the
/// canvas's width and height (canvas pixels, 0 if not told) and how many dp of the screen a canvas
/// pixel spans ([`VIEW_SCALE`] if not told).
#[derive(Clone, Copy, Debug)]
pub struct Begin {
    pub colour: [f32; 3],
    pub diameter: f32,
    pub seed: u32,
    pub canvas: [f32; 2],
    pub seen_at: f32,
}

impl Default for Begin {
    fn default() -> Begin {
        Begin { colour: [0.0; 3], diameter: 1.0, seed: 1, canvas: [0.0; 2], seen_at: VIEW_SCALE }
    }
}

/// The dp a canvas pixel spans as the app `told` it; [`VIEW_SCALE`] if it didn't, or told nonsense.
pub fn seen_at(told: Option<f32>) -> f32 {
    told.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(VIEW_SCALE)
}

/// A sample as the app hands it: where, its pressure, and its time since the stroke's first.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub ms: f64,
}

/// A point of the path: where, when (ms), its pressure and speed (dp a second on the screen).
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    y: f32,
    t: f32,
    p: f32,
    v: f32,
}

/// A dab, as the app takes it (see the app's guide): 24 numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    pub diameter: f32,
    pub angle: f32,
    pub ratio: f32,
    pub opacity: f32,
    pub flow: f32,
    pub tip: u32,
    pub flags: u32,
    pub colour: [f32; 3],
    /// With [`MOVES_PAINT`], the share of what it lays that is its colour.
    pub paint_share: f32,
    /// With [`SOLID`], its colour's opacity.
    pub alpha: f32,
    /// How strongly the brush's texture shows in it (0..1).
    pub texture: f32,
    /// How far the texture is moved where it reads it, canvas pixels.
    pub texture_shift: [f32; 2],
    /// A threshold that makes its tip hard (0 none): each pixel it covers past it paints fully,
    /// the rest not at all, as a brush with anti-aliasing off draws.
    pub threshold: f32,
}

pub const OWN_COLOUR: u32 = 4;
pub const MOVES_PAINT: u32 = 16;
pub const PICKS_HERE: u32 = 512;
pub const ASKS: u32 = 16384;
pub const SOLID: u32 = 32768;
/// Laid behind the paint the layer held before the stroke.
pub const BEHIND: u32 = 131072;

/// How far past a dab the app lays its tip's picture each way (canvas pixels).
pub const PAST: f32 = std::f32::consts::FRAC_1_SQRT_2;

impl Dab {
    /// As it is handed to the app: made smaller by what the app lays its tip past it, so that the
    /// tip lies as wide as the dab is, and fainter where it can't be made small enough (a dab under
    /// a pixel and a half), as far as it covers less than what is laid: a pen touching lightly draws
    /// a hairline. One made hard keeps its opacity (its pixels are painted fully or not at all), and
    /// one that only asks for the colours under it its size.
    fn as_laid(&self) -> Dab {
        let half = self.diameter * 0.5;
        let ratio = self.ratio.clamp(0.05, 1.0);
        let across = half * ratio;
        if self.flags & ASKS != 0 || !(half.is_finite() && half > 0.0) {
            return *self;
        }
        // (a hard dab is read off its tip's picture made as small as it is laid: under a pixel
        // across none of that is over the threshold any more, and it painted nothing at all)
        let least = if self.threshold > 0.0 { half.min(0.5) } else { 0.01 };
        let fitted = (half - PAST).max(least);
        let squash = ((across - PAST).max(0.01) / fitted).clamp(0.05, 1.0);
        let laid = (fitted + PAST) * (fitted * squash + PAST);
        let covers = if self.threshold > 0.0 { 1.0 } else { (half * across / laid).min(1.0) };
        Dab { diameter: 2.0 * fitted, ratio: squash, opacity: self.opacity * covers, ..*self }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        self.as_laid().write_plain(out);
    }

    fn write_plain(&self, out: &mut Vec<u8>) {
        let f = |v: f32| v.to_bits();
        let words: [u32; 24] = [
            f(self.x),
            f(self.y),
            f(self.diameter),
            f(self.angle),
            f(self.ratio.clamp(0.05, 1.0)),
            f(self.opacity),
            f(self.flow),
            self.tip,
            self.flags,
            f(self.colour[0]),
            f(self.colour[1]),
            f(self.colour[2]),
            f(self.texture),
            f(self.texture_shift[0]),
            f(self.texture_shift[1]),
            0,
            f(self.threshold),
            // none under the threshold paints
            0,
            f(self.paint_share),
            0,
            0,
            0,
            f(self.alpha),
            0,
        ];
        for w in words {
            out.extend_from_slice(&w.to_le_bytes());
        }
    }
}

/// The colours of the layer under where a stroke starts: a square's left and top (canvas pixels),
/// its side and its pixels (RGBA8, straight).
pub struct Under {
    x0: i32,
    y0: i32,
    side: u32,
    pixels: Vec<u8>,
}

impl Under {
    pub fn read(bytes: &[u8]) -> Option<Under> {
        let word = |i: usize| bytes.get(i * 4..i * 4 + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
        let (x0, y0, side) = (word(0)? as i32, word(1)? as i32, word(2)?);
        let pixels = bytes.get(12..)?.to_vec();
        (pixels.len() as u64 == u64::from(side) * u64::from(side) * 4).then_some(Under { x0, y0, side, pixels })
    }

    /// The mean colour (premultiplied) within `radius` of (x, y).
    fn mean(&self, x: f32, y: f32, radius: f32) -> [f32; 4] {
        let (mut sum, mut n) = ([0.0_f32; 4], 0.0);
        for j in 0..self.side as i32 {
            for i in 0..self.side as i32 {
                let (px, py) = ((self.x0 + i) as f32 + 0.5, (self.y0 + j) as f32 + 0.5);
                if (px - x).powi(2) + (py - y).powi(2) > radius.max(1.0).powi(2) {
                    continue;
                }
                let at = ((j as u32 * self.side + i as u32) * 4) as usize;
                let a = f32::from(self.pixels[at + 3]) / 255.0;
                for (k, s) in sum.iter_mut().enumerate().take(3) {
                    *s += f32::from(self.pixels[at + k]) / 255.0 * a;
                }
                sum[3] += a;
                n += 1.0;
            }
        }
        if n > 0.0 { sum.map(|s| s / n) } else { [0.0; 4] }
    }
}

/// A little random number maker (xorshift), seeded per stroke.
struct Random(u32);

impl Random {
    /// 0..1.
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }
}

/// `u` (0..1 of a ramp) eased out squared; past its end (or a ramp of no length), 1.
fn ease(u: f32) -> f32 {
    if !u.is_finite() || u >= 1.0 { 1.0 } else { 1.0 - (1.0 - u.max(0.0)).powi(2) }
}

/// `u` (0..1 of a ramp) as it is; past its end (or a ramp of no length), 1.
fn linear(u: f32) -> f32 {
    if !u.is_finite() || u >= 1.0 { 1.0 } else { u.max(0.0) }
}

/// How far speed tells at `v` dp a second, 0..1.
pub fn speed_share(v: f32) -> f32 {
    ((v - SPEED_FROM) / (SPEED_FULL - SPEED_FROM)).clamp(0.0, 1.0)
}

/// What a speed setting `k` (-2..2) multiplies by at `v` dp a second: 1 + k times how
/// far speed tells. Below 0 that is [`speed_share`]; above 0 it starts at -1/(k + 1) at rest (so a
/// slow stroke is thinner or fainter) and grows with speed, up to 1. `capped`: speed counts only up
/// to [`SPEED_FULL`] (thickness), else on past it (opacity).
pub fn speed_factor(k: f32, v: f32, capped: bool) -> f32 {
    let raw = if capped { speed_share(v) } else { ((v - SPEED_FROM) / (SPEED_FULL - SPEED_FROM)).max(0.0) };
    let share = if k > 0.0 { raw - 1.0 / (k + 1.0) } else { raw };
    (1.0 + k * share.clamp(-1.0, 1.0)).max(0.0)
}

/// How wide a dab `across` canvas pixels counts for its spacing: at most 30 px with max spacing
/// for 30 px on, at least 3 px with spacing for less than 3 px on.
pub fn spaced_as(across: f32, switches: u32) -> f32 {
    let across = if switches & switch::SPACING_UPPER_LIMIT != 0 { across.min(SPACING_MOST) } else { across };
    if switches & switch::THIN_SPACING != 0 && across < SPACING_LEAST { SPACING_LEAST } else { across }
}

/// The least step from a dab `across` canvas pixels to the next: [`LEAST_STEP`] for a thin one with
/// anti-aliasing and MSAA both on, else none to speak of.
pub fn least_step(switches: u32, across: f32) -> f32 {
    let both = switch::ANTI_ALIASING | switch::MSAA;
    if switches & both == both && across < LEAST_STEP_BELOW { LEAST_STEP } else { SAFE_STEP }
}

/// Where a dab of a brush with dots sits: on a grid `grid` canvas pixels apart (whole pixels, at
/// least one, with anti-aliasing off), at a cell's corner, or its middle when the grid is an odd whole
/// number of pixels.
pub fn on_dots(x: f32, y: f32, grid: f32, hard: bool) -> (f32, f32) {
    let g = if hard { grid.trunc().max(1.0) } else { grid };
    if g.is_nan() || g <= 0.0 {
        return (x, y);
    }
    let middle = if g.fract() == 0.0 && (g as i64) % 2 == 1 { 0.5 } else { 0.0 };
    ((x / g).floor() * g + middle, (y / g).floor() * g + middle)
}

/// How far out from its dab's middle a particle lies, a share of the dab's radius, from two random
/// numbers `r1` and `r2` (0..1): spread evenly over the round at a deviation of 0, crowding the
/// middle as it rises to 1 (even by distance there), pushed out as it falls to -1 (all on the rim).
pub fn particle_reach(deviation: f32, r1: f32, r2: f32) -> f32 {
    let f = 1.0 - deviation.clamp(-1.0, 1.0);
    if f <= 1.0 {
        if r2 <= (1.0 - f) / 2.0 + f * r1 { r1 } else { 1.0 - r1 }
    } else {
        let v = if r2 <= r1 { r1 } else { 1.0 - r1 };
        (f - 1.0) + (2.0 - f) * v
    }
}

/// How many particles a dab `across` canvas pixels lays at `density`: as the setting says (1 to 100),
/// or with an absolute particle size by the dab's area, up to 100 (none for a dab too small).
pub fn particle_count(density: f32, across: f32, absolute: bool) -> usize {
    let n = if absolute {
        (across * across * density / 10_000.0).trunc().min(100.0)
    } else {
        density.round().clamp(1.0, 100.0)
    };
    if n.is_finite() { n.max(0.0) as usize } else { 0 }
}

/// How long a ramp of `duration` (a share, 1 = 100 %) lasts whose 100 % lasts `base` ms: in step up
/// to 100 %, then on evenly to [`MOST_RAMP_MS`] at 500 %.
pub fn ramp_ms(base: f32, duration: f32) -> f32 {
    base * duration.min(1.0) + (MOST_RAMP_MS - base) * (duration - 1.0).max(0.0) / 4.0
}

/// Where a dab of a brush with anti-aliasing off sits, its size `size` whole pixels: on the middle
/// of the pixel under it at an odd size, on the pixel corner nearest it at an even one.
pub fn on_grid(x: f32, y: f32, size: f32) -> (f32, f32) {
    if (size as i64) % 2 == 0 { (x.round(), y.round()) } else { (x.floor() + 0.5, y.floor() + 0.5) }
}

/// How many straight steps a curve's piece between two of its points is drawn in.
const CURVE_STEPS: usize = 10;

type Xy = (f32, f32);

/// A curve's value at `x` (see [`curve_polyline`] and [`polyline_at`]): a stroke draws the lines
/// once and reads them for each dab.
#[cfg(test)]
pub fn curve_at(points: &[Xy], x: f32) -> f32 {
    if points.is_empty() {
        return x;
    }
    polyline_at(&curve_polyline(points), x)
}

/// A curve's value at `x` along the straight steps it is drawn as (`line`, from
/// [`curve_polyline`]): between the steps either side of it, flat past its ends.
pub fn polyline_at(line: &[Xy], x: f32) -> f32 {
    let (Some(&first), Some(&last)) = (line.first(), line.last()) else { return x };
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    let mut before = first;
    for &here in line.iter().skip(1) {
        if x >= before.0 && x <= here.0 && here.0 > before.0 {
            return before.1 + (here.1 - before.1) * (x - before.0) / (here.0 - before.0);
        }
        before = here;
    }
    last.1
}

/// The straight steps a curve through `points` is drawn as, from its first point to its last: cubic
/// pieces through its points, each drawn as [`CURVE_STEPS`] straight steps (read flat past its ends,
/// [`polyline_at`]). At a middle point the pieces' handles lie along the circle through it and its
/// neighbours (see [`middle_handles`]); at an end, a third of the way to the next.
pub fn curve_polyline(points: &[Xy]) -> Vec<Xy> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let third = |p: Xy, q: Xy| (p.0 + (q.0 - p.0) / 3.0, p.1 + (q.1 - p.1) / 3.0);
    let mut handles: Vec<(Xy, Xy)> = points.iter().map(|&p| (p, p)).collect();
    for i in 1..n - 1 {
        handles[i] = middle_handles(points[i - 1], points[i], points[i + 1]);
    }
    handles[0].1 = third(points[0], points[1]);
    handles[n - 1].0 = third(points[n - 1], points[n - 2]);
    let mut line = Vec::with_capacity((n - 1) * CURVE_STEPS + 1);
    line.push(points[0]);
    for i in 0..n - 1 {
        let (p0, c0, c1, p1) = (points[i], handles[i].1, handles[i + 1].0, points[i + 1]);
        for k in 1..=CURVE_STEPS {
            let t = k as f32 / CURVE_STEPS as f32;
            let s = 1.0 - t;
            let (w0, w1, w2, w3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            line.push((w0 * p0.0 + w1 * c0.0 + w2 * c1.0 + w3 * p1.0, w0 * p0.1 + w1 * c0.1 + w2 * c1.1 + w3 * p1.1));
        }
    }
    line
}

/// The handles (towards `a`, towards `b`) at a curve's middle point `p` between `a` and `b`. They lie
/// along the tangent at `p` of the circle through all three, together as long as a circular arc's
/// would be for the angle at `p` (a quarter circle's for any angle under a right angle), shortened by
/// how far the tangent turns from the line `a` to `b`, and shared in the ratio of `p`'s distances to
/// `a` and `b`.
fn middle_handles(a: Xy, p: Xy, b: Xy) -> (Xy, Xy) {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_8, PI};
    let len = |u: Xy| u.0.hypot(u.1);
    let (pa, pb, ab) = ((a.0 - p.0, a.1 - p.1), (b.0 - p.0, b.1 - p.1), (b.0 - a.0, b.1 - a.1));
    let (la, lb, lab) = (len(pa), len(pb), len(ab));
    if lab == 0.0 {
        return (p, p);
    }
    let thirds = ((p.0 + pa.0 / 3.0, p.1 + pa.1 / 3.0), (p.0 + pb.0 / 3.0, p.1 + pb.1 / 3.0));
    if la == 0.0 || lb == 0.0 {
        return thirds;
    }
    let angle = ((pa.0 * pb.0 + pa.1 * pb.1) / (la * lb)).clamp(-1.0, 1.0).acos();
    let sin = angle.sin();
    let total = if angle < FRAC_PI_2 {
        4.0 / 3.0 * FRAC_PI_8.tan() * lab
    } else if sin <= 0.01 {
        lab / 3.0
    } else {
        4.0 / 3.0 * lab * ((PI - angle) / 4.0).tan() / sin
    };
    // the circle's tangent at p: the line through a and b turned inside out about p
    let (ia, ib) = ((pa.0 / (la * la), pa.1 / (la * la)), (pb.0 / (lb * lb), pb.1 / (lb * lb)));
    let t = (ia.0 - ib.0, ia.1 - ib.1);
    let lt = len(t);
    if lt == 0.0 {
        return thirds;
    }
    let t = (t.0 / lt, t.1 / lt);
    let total = total * ((-ab.0 * t.0 - ab.1 * t.1) / lab).abs();
    let (sa, sb) = (total * la / (la + lb), total * lb / (la + lb));
    ((p.0 + t.0 * sa, p.1 + t.1 * sa), (p.0 - t.0 * sb, p.1 - t.1 * sb))
}

/// A colour (sRGB 0..1) with its hue, saturation and brightness jittered by `amount` (hue and
/// saturation 0..1, brightness -1..1), `r` three random numbers: the hue by up to half its amount of a
/// turn either way, the saturation by up to its amount either way, the brightness by up to its amount
/// (lighter above 0, darker below), each in whole units, kept within 0..1.
pub fn jittered(c: [f32; 3], amount: [f32; 3], r: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let mut h = if d <= 0.0 {
        0.0
    } else if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    } / 6.0;
    let mut s = if max > 0.0 { d / max } else { 0.0 };
    let mut v = max;
    h = (h + amount[0] * (r[0] - 0.5)).rem_euclid(1.0);
    s = (s + amount[1] * (2.0 * r[1] - 1.0)).clamp(0.0, 1.0);
    v = (v + amount[2] * r[2]).clamp(0.0, 1.0);
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// The most dabs (particles, outlines and bodies each counting) one call lays: past it, the steps
/// that call takes are widened to fit. A stroke at its least spacing flicked fast enough could
/// otherwise lay so many in one call that the app takes the plugin for stuck and switches it off,
/// and every brush of it then draws as the app reads it; normal drawing lays a few hundred at most.
pub const MOST_DABS_A_CALL: f32 = 2048.0;

/// The brush's settings a stroke reads, read once as it starts: found by their keys for every dab,
/// they took most of each dab's time.
#[derive(Clone, Copy, Debug, Default)]
struct Values {
    /// The switches, A and B.
    a: u32,
    b: u32,
    angle: f32,
    aspect: f32,
    colour_mix: f32,
    dot: f32,
    dragging: f32,
    end_blur: f32,
    end_duration: f32,
    end_opacity: f32,
    end_thickness: f32,
    jitter_angle: f32,
    jitter_blur: f32,
    jitter_brightness: f32,
    jitter_hue: f32,
    jitter_opacity: f32,
    jitter_position: f32,
    jitter_saturation: f32,
    jitter_spacing: f32,
    jitter_thickness: f32,
    middle_blur: f32,
    particle_density: f32,
    particle_deviation: f32,
    particle_size: f32,
    pattern_opacity: f32,
    pressure_blur: f32,
    pressure_opacity: f32,
    pressure_thickness: f32,
    shadow_angle: f32,
    shadow_distance: f32,
    shadow_size: f32,
    spacing: f32,
    speed_blur: f32,
    speed_opacity: f32,
    speed_thickness: f32,
    start_blur: f32,
    start_duration: f32,
    start_opacity: f32,
    start_thickness: f32,
    texture_moving: f32,
    texture_opacity: f32,
    wetness: f32,
}

impl Values {
    fn of(i: &crate::format::Ibis) -> Values {
        Values {
            a: i.switches(),
            b: i.switches_b(),
            angle: i.get("angle"),
            aspect: i.get("aspect"),
            colour_mix: i.get("colour_mix"),
            dot: i.get("dot"),
            dragging: i.get("dragging"),
            end_blur: i.get("end_blur"),
            end_duration: i.get("end_duration"),
            end_opacity: i.get("end_opacity"),
            end_thickness: i.get("end_thickness"),
            jitter_angle: i.get("jitter_angle"),
            jitter_blur: i.get("jitter_blur"),
            jitter_brightness: i.get("jitter_brightness"),
            jitter_hue: i.get("jitter_hue"),
            jitter_opacity: i.get("jitter_opacity"),
            jitter_position: i.get("jitter_position"),
            jitter_saturation: i.get("jitter_saturation"),
            jitter_spacing: i.get("jitter_spacing"),
            jitter_thickness: i.get("jitter_thickness"),
            middle_blur: i.get("middle_blur"),
            particle_density: i.get("particle_density"),
            particle_deviation: i.get("particle_deviation"),
            particle_size: i.get("particle_size"),
            pattern_opacity: i.get("pattern_opacity"),
            pressure_blur: i.get("pressure_blur"),
            pressure_opacity: i.get("pressure_opacity"),
            pressure_thickness: i.get("pressure_thickness"),
            shadow_angle: i.get("shadow_angle"),
            shadow_distance: i.get("shadow_distance"),
            shadow_size: i.get("shadow_size"),
            spacing: i.get("spacing"),
            speed_blur: i.get("speed_blur"),
            speed_opacity: i.get("speed_opacity"),
            speed_thickness: i.get("speed_thickness"),
            start_blur: i.get("start_blur"),
            start_duration: i.get("start_duration"),
            start_opacity: i.get("start_opacity"),
            start_thickness: i.get("start_thickness"),
            texture_moving: i.get("texture_moving"),
            texture_opacity: i.get("texture_opacity"),
            wetness: i.get("wetness"),
        }
    }
}

/// A stroke being drawn.
pub struct Stroke {
    brush: Rc<Brush>,
    /// Its brush's settings, and its pressure curves as the lines they are drawn as.
    v: Values,
    curves: [Option<Vec<Xy>>; 2],
    /// The least step for the dabs of the call being made (see [`MOST_DABS_A_CALL`]).
    floor: f32,
    pub begin: Begin,
    random: Random,
    points: Vec<Point>,
    /// Where the walk along the path stands: its segment, how far along it, how far to the next dab
    /// (none before the first), and the path walked.
    seg: usize,
    along: f32,
    gap: Option<f32>,
    length: f32,
    /// How far along the path the last dab was laid.
    laid_at: f32,
    /// How far along the path the next dab is moved from where its step puts it (spacing jitter).
    shift: f32,
    /// When the pen lifted, ms.
    end_ms: Option<f32>,
    /// Whether a dab was laid past the start's ramp, its whole size; and whether the one laid now is a
    /// tap's, which no ramp thins.
    whole: bool,
    tap: bool,
    /// A Double brush's bodies, held until the outlines after them can't reach them, by the length
    /// of path they wait for.
    held: Vec<(f32, Dab)>,
    /// What a Watercolor brush carries (premultiplied), and whether it has been told any.
    carried: [f32; 4],
    /// The colour jittered once for the stroke.
    stroke_colour: Option<[f32; 3]>,
    pub under: Option<Under>,
    pub out: Vec<Dab>,
}

impl Stroke {
    pub fn new(brush: Rc<Brush>, begin: Begin) -> Stroke {
        let curves = [0, 1].map(|k| brush.ibis.curve(k).map(curve_polyline));
        Stroke {
            v: Values::of(&brush.ibis),
            curves,
            floor: 0.0,
            brush,
            random: Random(begin.seed.max(1)),
            begin,
            points: Vec::new(),
            seg: 0,
            along: 0.0,
            gap: None,
            length: 0.0,
            laid_at: 0.0,
            shift: 0.0,
            end_ms: None,
            whole: false,
            tap: false,
            held: Vec::new(),
            carried: [0.0; 4],
            stroke_colour: None,
            under: None,
            out: Vec::new(),
        }
    }

    /// The screen speed of the segment into point `k` (from 1) and its time, s; none when no time
    /// passed.
    fn segment(&self, k: usize) -> Option<(f32, f32)> {
        let (a, b) = (self.points[k - 1], self.points[k]);
        let dt = (b.t - a.t) / 1000.0;
        (dt > 0.0).then(|| (self.begin.seen_at * ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt() / dt, dt))
    }

    /// Speeds once a point came in: the first point takes its segment's speed; the one before the
    /// newest heads for the mean of the segments either side of it over their mean time, the newest
    /// for its own segment over half its time, each changing from the point before it by at most
    /// [`SPEED_ACCELERATION`].
    fn settle_speed(&mut self) {
        let k = self.points.len() - 1;
        if k == 0 {
            return;
        }
        let Some((into, dt)) = self.segment(k) else {
            self.points[k].v = self.points[k - 1].v;
            return;
        };
        let toward =
            |from: f32, to: f32, dt: f32| from + (to - from).clamp(-SPEED_ACCELERATION * dt, SPEED_ACCELERATION * dt);
        if k == 1 {
            self.points[0].v = into;
        } else if let Some((before, dt0)) = self.segment(k - 1) {
            self.points[k - 1].v = toward(self.points[k - 2].v, (before + into) / 2.0, (dt0 + dt) / 2.0);
        }
        self.points[k].v = toward(self.points[k - 1].v, into, dt / 2.0);
    }

    fn end_ramp(&self) -> f32 {
        ramp_ms(END_RAMP_MS, self.v.end_duration)
    }

    /// The brush's size, canvas pixels: as the slider asks, or whole pixels (at least one) with
    /// anti-aliasing off.
    fn size(&self) -> f32 {
        if self.v.a & switch::ANTI_ALIASING == 0 {
            self.begin.diameter.round().max(HARD_LEAST)
        } else {
            self.begin.diameter
        }
    }

    pub fn add(&mut self, samples: &[Sample]) {
        for s in samples {
            let (x, y, t) = (s.x, s.y, s.ms as f32);
            if !(x.is_finite() && y.is_finite() && t.is_finite()) {
                continue;
            }
            let p = if s.pressure.is_finite() { s.pressure.clamp(0.0, 1.0) } else { 1.0 };
            if self.points.is_empty() {
                // a Watercolor brush starts carrying what lies where it starts
                if let Some(u) = &self.under {
                    self.carried = u.mean(x, y, self.begin.diameter / 2.0);
                }
            }
            self.points.push(Point { x, y, t, p, v: 0.0 });
            self.settle_speed();
        }
        let horizon = self.points.last().map_or(f32::MIN, |q| q.t) - self.end_ramp();
        self.floor = self.least_step_now();
        self.walk(horizon);
    }

    /// The least step this call's dabs may take: none, unless walking the path still ahead at the
    /// brush's steps would lay more than [`MOST_DABS_A_CALL`] dabs (counting each particle, and
    /// a Double or Watercolor brush's two), when the path is shared out among that many.
    fn least_step_now(&self) -> f32 {
        let ahead: f32 =
            self.points.windows(2).skip(self.seg).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum::<f32>()
                - self.along;
        let v = &self.v;
        let each = match self.brush.ibis.kind() {
            Kind::Water | Kind::Double => 2.0,
            _ if v.a & switch::SCATTER != 0 => {
                particle_count(v.particle_density, self.size(), v.a & switch::ABSOLUTE_PARTICLE != 0).max(1) as f32
            }
            _ => 1.0,
        };
        if ahead.is_finite() && ahead > 0.0 { ahead * each / MOST_DABS_A_CALL } else { 0.0 }
    }

    /// The pen lifted: the rest of the stroke, its end known.
    pub fn finish(&mut self) {
        self.end_ms = self.points.last().map(|q| q.t);
        if let Some(q) = self.tapped() {
            if !self.whole {
                self.tap = true;
                self.lay(q, (1.0, 0.0));
            }
            let held = std::mem::take(&mut self.held);
            self.out.extend(held.into_iter().map(|(_, d)| d));
            return;
        }
        self.floor = self.least_step_now();
        self.walk(f32::MAX);
        // where the pen lifted gets a dab of its own: a stroke ends there, at its end's thickness
        let n = self.points.len();
        if n >= 2 && self.gap.is_some() && self.length - self.laid_at > END_DAB_GAP {
            let (a, b) = (self.points[n - 2], self.points[n - 1]);
            let span = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let dir = if span > 0.0 { ((b.x - a.x) / span, (b.y - a.y) / span) } else { (1.0, 0.0) };
            self.laid_at = self.length;
            self.lay(b, dir);
        }
        let held = std::mem::take(&mut self.held);
        self.out.extend(held.into_iter().map(|(_, d)| d));
    }

    /// If the stroke is a tap (see [`TAP_REACH`]), where the pen went down, pressed as hard as it got.
    fn tapped(&self) -> Option<Point> {
        let first = *self.points.first()?;
        let reach = (TAP_REACH * self.size()).max(1.0);
        let stayed = self.points.iter().all(|q| (q.x - first.x).hypot(q.y - first.y) <= reach);
        stayed.then(|| Point { p: self.points.iter().map(|q| q.p).fold(0.0, f32::max), ..first })
    }

    /// The colours under the dabs it asked about (premultiplied, in order): each taken into what a
    /// Watercolor brush carries, as far as it doesn't drag what it had.
    pub fn told(&mut self, told: &[[f32; 4]]) {
        let drag = self.v.dragging.clamp(0.0, 1.0);
        for c in told {
            for (k, v) in self.carried.iter_mut().enumerate() {
                *v = c[k] + (*v - c[k]) * drag;
            }
        }
    }

    /// Lays the dabs along the path as far as time `horizon`.
    fn walk(&mut self, horizon: f32) {
        let Some(&first) = self.points.first() else { return };
        if self.gap.is_none() {
            if first.t > horizon {
                return;
            }
            let thick = self.lay(first, (1.0, 0.0));
            self.gap = Some(self.step(thick));
        }
        while self.seg + 1 < self.points.len() {
            let (a, b) = (self.points[self.seg], self.points[self.seg + 1]);
            let span = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let gap = self.gap.unwrap_or(SAFE_STEP);
            if span - self.along >= gap && span > 0.0 {
                let u = (self.along + gap) / span;
                let here = Point {
                    x: a.x + (b.x - a.x) * u,
                    y: a.y + (b.y - a.y) * u,
                    t: a.t + (b.t - a.t) * u,
                    p: a.p + (b.p - a.p) * u,
                    v: a.v + (b.v - a.v) * u,
                };
                if here.t > horizon {
                    return;
                }
                self.along += gap;
                self.length += gap;
                self.laid_at = self.length;
                let thick = self.lay(here, ((b.x - a.x) / span, (b.y - a.y) / span));
                self.gap = Some(self.step(thick));
            } else {
                self.gap = Some(gap - (span - self.along).max(0.0));
                self.length += (span - self.along).max(0.0);
                self.seg += 1;
                self.along = 0.0;
            }
        }
    }

    /// The thickness and opacity (shares of the brush's) and blur (0..1) at `q`.
    fn dynamics(&self, q: Point) -> (f32, f32, f32) {
        let v = &self.v;
        // how far through the start's ramp, and how far before the end's is over (a tap has neither)
        let (us, ue) = if self.tap {
            (1.0, 1.0)
        } else {
            (q.t / ramp_ms(START_RAMP_MS, v.start_duration), self.end_ms.map_or(1.0, |e| (e - q.t) / self.end_ramp()))
        };
        let (es, ee) = (ease(us), ease(ue));
        let ramp = |start: f32, end: f32, es: f32, ee: f32| (start + (1.0 - start) * es) * (end + (1.0 - end) * ee);
        let mut thick = ramp(v.start_thickness, v.end_thickness, es, ee);
        // opacity eases in and out evenly over the same times
        let (ls, le) = (linear(us), linear(ue));
        let mut opacity = ramp(v.start_opacity, v.end_opacity, ls, le);
        if v.a & switch::CONSTANT_OPACITY != 0 {
            opacity = opacity.min(1.0);
        }
        // pressure, through its curves when they are on
        let by = |k: f32, c: f32| (1.0 + k * (c - 1.0)).max(0.0);
        let [ct, co] = [0, 1].map(|k| self.curves[k].as_deref().map_or(q.p, |c| polyline_at(c, q.p)));
        thick *= by(v.pressure_thickness, ct);
        opacity *= by(v.pressure_opacity, co);
        // speed
        thick *= speed_factor(v.speed_thickness, q.v, true);
        opacity *= speed_factor(v.speed_opacity, q.v, false);
        // blur goes evenly from its start to its middle and on to its end over the same times as
        // opacity; pressure (as it comes, through no curve) and speed take shares of it as of opacity
        let mut blur = v.start_blur + (v.middle_blur - v.start_blur) * ls;
        blur = v.end_blur + (blur - v.end_blur) * le;
        blur *= by(v.pressure_blur, q.p);
        blur *= speed_factor(v.speed_blur, q.v, false);
        (thick, opacity.min(1.0), blur.clamp(0.0, 1.0))
    }

    /// How far to the next dab from one of thickness `thick` (a share of the brush's, as
    /// [`Stroke::lay`] found it), at least this call's least step. Spacing jitter keeps the step but
    /// moves the next dab along the path by up to its share of it, on or back.
    fn step(&mut self, thick: f32) -> f32 {
        let (a, spacing, jitter) = (self.v.a, self.v.spacing, self.v.jitter_spacing);
        let across = self.size() * thick;
        let step = (spaced_as(across, a) * spacing).max(least_step(a, across)).max(self.floor);
        self.shift = jitter * (2.0 * self.random.next() - 1.0) * step;
        step
    }

    /// The dabs at `q`, heading `dir`; the thickness there (a share of the brush's).
    fn lay(&mut self, q: Point, dir: (f32, f32)) -> f32 {
        let brush = Rc::clone(&self.brush);
        let v = self.v;
        let (thick, opacity, blur) = self.dynamics(q);
        self.whole |= q.t >= ramp_ms(START_RAMP_MS, v.start_duration);
        let r = [0; 6].map(|_| self.random.next());
        // blur jitter takes a share off each dab's (drawn only when it jitters, so others keep theirs)
        let jitter_blur = v.jitter_blur;
        let blur = if jitter_blur > 0.0 { blur * (1.0 - jitter_blur * self.random.next()) } else { blur };
        let blur = blur.clamp(0.0, 1.0);
        let across = self.size() * thick;
        let diameter = across * (1.0 - v.jitter_thickness * r[0]);
        let opacity = opacity * (1.0 - v.jitter_opacity * r[1]);
        if diameter < 0.05 || opacity <= 0.0 {
            return thick;
        }
        // anti-aliasing off: hard pixels, never thinner than one
        let hard = v.a & switch::ANTI_ALIASING == 0;
        let diameter = if hard { diameter.max(HARD_LEAST) } else { diameter };
        // where: moved along the path by spacing jitter, jittered within its round, or across the
        // stroke only
        let (mut x, mut y) = (q.x + dir.0 * self.shift, q.y + dir.1 * self.shift);
        let spread = v.jitter_position * diameter;
        if spread > 0.0 {
            if v.b & switch::POSITION_VERTICAL != 0 {
                let across = spread * (2.0 * r[2] - 1.0);
                (x, y) = (x - dir.1 * across, y + dir.0 * across);
            } else {
                let (a, d) = (r[2] * std::f32::consts::TAU, spread * r[3]);
                (x, y) = (x + a.cos() * d, y + a.sin() * d);
            }
        }
        // with dots, on their grid (its cells the thickness times the dot setting); else, hard, on the
        // pixel grid, as the brush's size falls
        let dot = v.dot;
        if dot > 0.0 {
            (x, y) = on_dots(x, y, across * dot, hard);
        } else if hard {
            (x, y) = on_grid(x, y, self.size());
        }
        let mut angle =
            v.angle.to_radians() + if v.a & switch::FOLLOWING_ROTATION != 0 { dir.1.atan2(dir.0) } else { 0.0 };
        let aspect = v.aspect;
        if aspect < 0.0 {
            angle += std::f32::consts::FRAC_PI_2;
        }
        // the turn before its jitter, for particles, which jitter on their own
        let unjittered = angle;
        angle += v.jitter_angle * std::f32::consts::PI * (2.0 * r[4] - 1.0);
        // texture moving: the texture moved with the dab, away from where it lies fixed to the canvas
        // (its middle on the canvas's), as far as the setting says (all the way: pinned to each dab)
        let moving = v.texture_moving;
        let [cw, ch] = self.begin.canvas;
        let texture_shift = if brush.pictures[1].is_some() && moving != 0.0 && cw > 0.0 && ch > 0.0 {
            [-(x - cw / 2.0) * moving, -(y - ch / 2.0) * moving]
        } else {
            [0.0; 2]
        };
        let tip =
            if brush.pictures[0].is_some() { PATTERN_TIP } else { (blur * (SOFT_TIPS - 1) as f32).round() as u32 };
        let dab = Dab {
            x,
            y,
            diameter,
            angle,
            ratio: 1.0 - aspect.abs() * 0.95,
            opacity,
            flow: v.pattern_opacity,
            tip,
            texture: if brush.pictures[1].is_some() { v.texture_opacity.clamp(0.0, 1.0) } else { 0.0 },
            texture_shift,
            // only the hard plain tip (or the pattern's) is made hard: a blurred dab stays soft
            threshold: if hard && (tip == 0 || tip == PATTERN_TIP) { HARD_THRESHOLD } else { 0.0 },
            ..Dab::default()
        };
        match brush.ibis.kind() {
            Kind::Water => self.water(dab),
            Kind::Double => self.double(dab),
            _ if v.a & switch::SCATTER != 0 => self.particles(dab, unjittered),
            _ => {
                let dab = self.coloured(dab);
                self.out.push(dab);
            }
        }
        thick
    }

    /// `dab` in the colour jittered as the brush says (per stroke, or per dab), its own colour; without
    /// jitter, in the colour the stroke began with (so a dab that lays its colour itself, as a
    /// Watercolor dab does, lays that, never black), left for the app to paint with.
    fn coloured(&mut self, mut dab: Dab) -> Dab {
        let v = self.v;
        let amount = [v.jitter_hue, v.jitter_saturation, v.jitter_brightness];
        if amount == [0.0; 3] {
            dab.colour = self.begin.colour;
            return dab;
        }
        let per_stroke = v.a & (switch::JITTER_COLOUR_PER_STROKE | switch::JITTER_COLOUR_PER_ENDPOINT) != 0;
        let r = [0; 3].map(|_| self.random.next());
        let colour = match self.stroke_colour {
            Some(c) if per_stroke => c,
            _ => jittered(self.begin.colour, amount, r),
        };
        if per_stroke {
            self.stroke_colour = Some(colour);
        }
        dab.colour = colour;
        dab.flags |= OWN_COLOUR;
        dab
    }

    /// Particles within `dab`'s round, instead of it, turned as it is before its jitter (`unjittered`),
    /// and further by their angle about its middle with angle based on centre; angle jitter turns each
    /// on its own.
    fn particles(&mut self, dab: Dab, unjittered: f32) {
        let v = self.v;
        let absolute = v.a & switch::ABSOLUTE_PARTICLE != 0;
        let n = particle_count(v.particle_density, dab.diameter, absolute);
        let from_centre = v.a & switch::ANGLE_FROM_CENTRE != 0;
        let jitter_angle = v.jitter_angle;
        let size = v.particle_size * if absolute { 1.0 } else { dab.diameter };
        let lean = v.particle_deviation.clamp(-1.0, 1.0);
        let per_particle = v.b & switch::THICKNESS_PER_PARTICLE != 0;
        let jitter_thickness = v.jitter_thickness;
        let colour_each = v.a & switch::COLOUR_PER_PARTICLE != 0;
        let base = self.coloured(dab);
        for _ in 0..n {
            let a = self.random.next() * std::f32::consts::TAU;
            let (r1, r2, s) = (self.random.next(), self.random.next(), self.random.next());
            let d = dab.diameter / 2.0 * particle_reach(lean, r1, r2);
            let mut p = if colour_each { self.coloured(dab) } else { base };
            p.x = dab.x + a.cos() * d;
            p.y = dab.y + a.sin() * d;
            if from_centre || jitter_angle > 0.0 {
                p.angle = unjittered + if from_centre { a } else { 0.0 };
                if jitter_angle > 0.0 {
                    p.angle += jitter_angle * std::f32::consts::PI * (2.0 * self.random.next() - 1.0);
                }
            }
            p.diameter = size * if per_particle { 1.0 - jitter_thickness * s } else { 1.0 };
            if p.threshold > 0.0 && p.diameter >= 0.05 {
                p.diameter = p.diameter.max(HARD_LEAST);
            }
            if p.diameter >= 0.05 {
                self.out.push(p);
            }
        }
    }

    /// A Double brush's outline now, behind what the layer held before the stroke (where strokes
    /// cross, a later one's outline doesn't cover an earlier one's body), its body once no outline
    /// after it can reach it.
    fn double(&mut self, dab: Dab) {
        let v = self.v;
        let absolute = v.a & switch::ABSOLUTE_SHADOW != 0;
        let shadow = v.shadow_size;
        let outline = if absolute { dab.diameter + 2.0 * shadow } else { dab.diameter * (1.0 + 2.0 * shadow) };
        let distance = v.shadow_distance * if absolute { 1.0 } else { dab.diameter };
        let turn = v.shadow_angle.to_radians();
        let (mut dx, mut dy) = (turn.cos() * distance, turn.sin() * distance);
        // anti-aliasing off: the shadow moved by whole pixels
        if v.a & switch::ANTI_ALIASING == 0 {
            (dx, dy) = ((dx + 0.5).floor(), (dy + 0.5).floor());
        }
        let [r, g, b, a] = self.brush.ibis.colour().map(|c| f32::from(c) / 255.0);
        let current = self.begin.colour;
        let fill = v.b & switch::FILL_WITH_CURRENT != 0;
        let chosen = fill || v.a & switch::SELECT_SHADOW_COLOUR != 0;
        // by default the body is the brush's own colour and the outline the current one; with the
        // shadow's colour chosen (or the body filled with the current colour), the other way round
        let (body_colour, outline_colour) = if chosen { (current, [r, g, b]) } else { ([r, g, b], current) };
        let shadow_dab = Dab {
            x: dab.x + dx,
            y: dab.y + dy,
            diameter: outline,
            colour: outline_colour,
            flags: OWN_COLOUR | BEHIND,
            opacity: dab.opacity * if fill { a } else { 1.0 },
            flow: 1.0,
            ..dab
        };
        let body = Dab { colour: body_colour, flags: OWN_COLOUR, flow: 1.0, ..dab };
        self.out.push(shadow_dab);
        self.held.push((self.length + (outline + dab.diameter) / 2.0 + distance, body));
        let length = self.length;
        let (ready, wait): (Vec<_>, Vec<_>) = self.held.drain(..).partition(|(at, _)| *at <= length);
        self.held = wait;
        self.out.extend(ready.into_iter().map(|(_, d)| d));
    }

    /// A Watercolor dab: it asks what lies under it, and lays in place a mix of its colour and what
    /// it carries, as opaque as its wetness leaves it (or what it carries is, mixed in).
    fn water(&mut self, dab: Dab) {
        let v = self.v;
        let (mix, wet) = (v.colour_mix.clamp(0.0, 1.0), v.wetness.clamp(0.0, 1.0));
        let c = self.carried;
        let (own, picked) = (1.0 - mix, mix * c[3]);
        let paint = self.coloured(dab).colour;
        let colour = if c[3] > 0.0 && own + picked > 0.0 {
            [0, 1, 2].map(|k| (paint[k] * own + c[k] / c[3] * picked) / (own + picked))
        } else {
            paint
        };
        let alpha = (1.0 - wet.powi(3)).max(picked);
        self.out.push(Dab { flags: ASKS, tip: 0, ..dab });
        self.out.push(Dab {
            flags: OWN_COLOUR | MOVES_PAINT | PICKS_HERE | SOLID,
            colour,
            alpha,
            paint_share: 1.0,
            opacity: dab.opacity * (mix + (1.0 - mix) * WATER_STRENGTH),
            ..dab
        });
    }
}
