//! Strokes drawn here, laid on a little canvas of our own, against numbers measured on strokes the
//! other app drew: a 30 px hard pen, black, swiped across at a steady speed with a sample a frame
//! (60 a second), as the captures were made. Widths are ink-weighted (the ink summed down each
//! column), as shares of the stroke's middle; times from the ink's start or to its end.

use std::rc::Rc;

use crate::brush::{Brush, Mask, load};
use crate::engine::{
    ASKS, BEHIND, Begin, Dab, MOVES_PAINT, OWN_COLOUR, Sample, Stroke, VIEW_SCALE, speed_factor, speed_share,
};
use crate::format::tests::{FRESH_A, FRESH_B, PEN, chunk, naming};
use crate::format::{Kind, NO_PICTURE};

fn brush(kind: u16, set: &[(&str, f32)], a: u32, b: u32) -> Rc<Brush> {
    let mut ibis = crate::format::Ibis::read(140100, chunk(kind, "", &[], a, b)).unwrap();
    for &(k, v) in set {
        assert!(ibis.set(k, v), "{k}");
    }
    Rc::new(load(&crate::brush::data_of(&ibis, &[None, None, None])).unwrap())
}

/// A swipe from x 100 to `100 + length` at `speed` canvas pixels a second, a sample every 1/60 s:
/// its dabs, handed over four samples at a time, told what lies under them by `under`.
fn swipe(b: &Rc<Brush>, length: f32, speed: f32, under: impl FnMut(&[Dab]) -> Vec<[f32; 4]>) -> Vec<Dab> {
    swipe_in(b, [0.0; 3], length, speed, under)
}

/// [`swipe`] in the colour `colour`.
fn swipe_in(
    b: &Rc<Brush>,
    colour: [f32; 3],
    length: f32,
    speed: f32,
    mut under: impl FnMut(&[Dab]) -> Vec<[f32; 4]>,
) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour, diameter: 30.0, seed: 7, ..Begin::default() });
    let ms = length / speed * 1000.0;
    let n = (ms / (1000.0 / 60.0)).ceil() as usize;
    let samples: Vec<Sample> = (0..=n)
        .map(|k| {
            let t = (k as f32 * 1000.0 / 60.0).min(ms);
            Sample { x: 100.0 + speed * t / 1000.0, y: 50.0, pressure: 1.0, ms: f64::from(t) }
        })
        .collect();
    let mut dabs = Vec::new();
    for batch in samples.chunks(4) {
        s.add(batch);
        let laid = std::mem::take(&mut s.out);
        let told = under(&laid);
        s.told(&told);
        dabs.extend(laid);
    }
    s.finish();
    dabs.extend(std::mem::take(&mut s.out));
    dabs
}

/// The ink each column of a canvas 100 high holds under `dabs`, each a hard disc laid towards its
/// opacity (never past the strongest), from x 0 to `width`.
fn columns(dabs: &[Dab], width: usize) -> Vec<f32> {
    let mut ink = vec![0.0_f32; width * 100];
    for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
        let r = d.diameter / 2.0;
        for y in (d.y - r - 1.0).max(0.0) as usize..((d.y + r + 2.0) as usize).min(100) {
            for x in (d.x - r - 1.0).max(0.0) as usize..((d.x + r + 2.0) as usize).min(width) {
                let dist = ((x as f32 + 0.5 - d.x).powi(2) + (y as f32 + 0.5 - d.y).powi(2)).sqrt();
                let cover = (r - dist + 0.5).clamp(0.0, 1.0) * d.opacity;
                let v = &mut ink[y * width + x];
                *v = v.max(cover);
            }
        }
    }
    (0..width).map(|x| (0..100).map(|y| ink[y * width + x]).sum()).collect()
}

/// A stroke's widths at `times` (ms) after its ink starts and before it ends, as shares of its
/// middle's: (start, end).
fn ramps(dabs: &[Dab], speed: f32, starts: &[f32], ends: &[f32]) -> (Vec<f32>, Vec<f32>, f32) {
    let cols = columns(dabs, 1800);
    let on: Vec<usize> = (0..cols.len()).filter(|&x| cols[x] > 0.3).collect();
    let (x0, x1) = (on[0], *on.last().unwrap());
    let mut mid: Vec<f32> = (x0 + 200..x1 - 200).map(|x| cols[x]).collect();
    mid.sort_by(f32::total_cmp);
    let full = mid[mid.len() / 2];
    let at = |x: f32| cols[(x.round() as usize).clamp(x0, x1)] / full;
    (
        starts.iter().map(|t| at(x0 as f32 + t * speed / 1000.0)).collect(),
        ends.iter().map(|t| at(x1 as f32 - t * speed / 1000.0)).collect(),
        full,
    )
}

fn close(got: &[f32], want: &[f32], tolerance: f32, what: &str) {
    let worst = got.iter().zip(want).map(|(g, w)| (g - w).abs()).fold(0.0, f32::max);
    println!("{what}: got {got:.2?}, captured {want:.2?}, worst {worst:.3}");
    assert!(worst <= tolerance, "{what}: worst {worst:.3} over {tolerance}");
}

/// The captured pen: start and end thickness 0, its spacing 22 %.
fn pen(set: &[(&str, f32)]) -> Rc<Brush> {
    let mut all = vec![("start_thickness", 0.0), ("end_thickness", 0.0)];
    all.extend_from_slice(set);
    brush(0, &all, FRESH_A, FRESH_B)
}

const TIMES: [f32; 9] = [0.0, 12.0, 24.0, 36.0, 48.0, 60.0, 72.0, 84.0, 96.0];
const END_TIMES: [f32; 9] = [0.0, 6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 42.0, 48.0];

#[test]
fn the_ends_thin_over_the_captured_times_at_any_speed() {
    // st01: 853 and 3200 canvas pixels a second, durations 100 %
    let captured = [
        (
            853.0,
            [0.06, 0.27, 0.47, 0.62, 0.76, 0.86, 0.93, 0.98, 1.0],
            [0.09, 0.33, 0.51, 0.67, 0.79, 0.87, 0.92, 0.98, 1.0],
        ),
        (
            3200.0,
            [0.02, 0.25, 0.45, 0.61, 0.75, 0.84, 0.92, 0.97, 1.0],
            [0.03, 0.35, 0.57, 0.75, 0.88, 0.97, 1.0, 1.0, 1.0],
        ),
    ];
    for (speed, start, end) in captured {
        let ends = if speed > 1000.0 { [0.0, 8.0, 16.0, 24.0, 32.0, 40.0, 48.0, 56.0, 64.0] } else { END_TIMES };
        let (s, e, full) = ramps(&swipe(&pen(&[]), 1280.0, speed, |_| Vec::new()), speed, &TIMES, &ends);
        assert!((full - 30.0).abs() < 2.5, "a 30 px pen's middle: {full}");
        close(&s, &start, 0.1, &format!("start at {speed} px/s"));
        close(&e, &end, 0.12, &format!("end at {speed} px/s"));
    }
}

#[test]
fn the_ramps_reach_ninety_percent_when_the_captures_did() {
    // the start at 90 % after about 68 ms, the end about 34 ms before the pen lifts (100 %); a
    // start of 298 % and an end of 45 % in proportion
    for (start, end, want_start, want_end) in [(1.0, 1.0, 68.0, 34.0), (2.98, 0.45, 203.0, 15.0)] {
        let b = pen(&[("start_duration", start), ("end_duration", end)]);
        for speed in [853.0, 3200.0] {
            let dabs = swipe(&b, 1600.0, speed, |_| Vec::new());
            let first = dabs[0].x;
            let last = dabs.last().unwrap().x;
            // the brush's whole thickness (at 3200 px/s a start of 298 % takes most of the stroke)
            let full = dabs.iter().map(|d| d.diameter).fold(0.0, f32::max);
            // where the thickness crosses 90 %, between the two dabs either side of it: the pen steps
            // 6.6 px (8 ms at 853 px/s), so the nearest whole dab can be most of a step off, and where
            // the steps fall shifts with how the thin start was spaced
            let level = 0.9 * full;
            let crossing =
                |w: &[Dab]| w[0].x + (w[1].x - w[0].x) * (level - w[0].diameter) / (w[1].diameter - w[0].diameter);
            let t_start = dabs
                .windows(2)
                .find(|w| w[0].diameter < level && w[1].diameter >= level)
                .map(|w| (crossing(w) - first) / speed * 1000.0);
            let t_end = dabs
                .windows(2)
                .rev()
                .find(|w| w[0].diameter >= level && w[1].diameter < level)
                .map(|w| (last - crossing(w)) / speed * 1000.0);
            let (t_start, t_end) = (t_start.unwrap(), t_end.unwrap());
            println!("durations {start}/{end} at {speed}: 90 % after {t_start:.0} ms, before the end {t_end:.0} ms");
            assert!((t_start - want_start).abs() <= want_start * 0.12 + 4.0, "{t_start}");
            assert!((t_end - want_end).abs() <= want_end * 0.15 + 4.0, "{t_end}");
        }
    }
    // st04's slow stroke, start 298 % and end 45 %
    let b = pen(&[("start_duration", 2.98), ("end_duration", 0.45)]);
    let (s, e, _) =
        ramps(&swipe(&b, 1280.0, 853.0, |_| Vec::new()), 853.0, &[60.0, 120.0], &[6.0, 9.0, 12.0, 15.0, 18.0]);
    close(&s, &[0.39, 0.66], 0.08, "st04 start");
    close(&e, &[0.60, 0.71, 0.81, 0.90, 0.95], 0.15, "st04 end");
}

#[test]
fn above_a_hundred_percent_the_ends_swell() {
    // st02: start and end thickness 200 %: the ends twice the middle, easing to it
    let b = pen(&[("start_thickness", 2.0), ("end_thickness", 2.0)]);
    let dabs = swipe(&b, 1280.0, 853.0, |_| Vec::new());
    let full = dabs[dabs.len() / 2].diameter;
    let (first, last) = (dabs[0].diameter / full, dabs.last().unwrap().diameter / full);
    println!("swollen ends: the first dab {first:.3}, the last {last:.3} of the middle's");
    assert!((first - 2.0).abs() < 0.05 && (last - 2.0).abs() < 0.05);
    let cols = columns(&dabs, 1800);
    let widest = cols.iter().copied().fold(0.0, f32::max);
    println!("swollen ends: widest {:.1} against the middle {:.1}", widest, cols[800]);
    assert!((widest / cols[800] - 2.0).abs() < 0.1);
}

#[test]
fn speed_takes_opacity_away_as_the_captures_show() {
    // st05: speed on opacity -104 %: whole at 1280 and slower, about 87 % at 2133. The app counts
    // speed on the screen from 500 to 2500 dp a second (here 1600 to 8000 canvas px a second): at
    // 5120 1 - 1.04 x 0.55 = 43 % (the capture's swipe, its samples' times noisy, looked gone), at
    // 8000 gone
    let b = pen(&[("start_thickness", 0.99), ("end_thickness", 0.99), ("speed_opacity", -1.04)]);
    for (speed, least, most) in [
        (427.0, 0.99, 1.0),
        (800.0, 0.99, 1.0),
        (1280.0, 0.99, 1.0),
        (2133.0, 0.8, 0.94),
        (5120.0, 0.38, 0.48),
        (8000.0, 0.0, 0.03),
    ] {
        let dabs = swipe(&b, 1280.0, speed, |_| Vec::new());
        let middle: Vec<f32> = dabs.iter().filter(|d| (500.0..900.0).contains(&d.x)).map(|d| d.opacity).collect();
        let mean = if middle.is_empty() { 0.0 } else { middle.iter().sum::<f32>() / middle.len() as f32 };
        println!("{speed} px/s: opacity {mean:.3}");
        assert!((least..=most).contains(&mean), "{speed}: {mean}");
    }
    assert_eq!(speed_share(1280.0 * VIEW_SCALE), 0.0);
    assert_eq!(speed_share(8000.0 * VIEW_SCALE), 1.0);
}

/// A stroke's dabs from `samples` (x, ms) along y 50, a brush `diameter` across.
fn stroke_of(b: &Rc<Brush>, diameter: f32, samples: &[(f32, f32)]) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter, seed: 7, ..Begin::default() });
    let samples: Vec<Sample> =
        samples.iter().map(|&(x, t)| Sample { x, y: 50.0, pressure: 1.0, ms: f64::from(t) }).collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

#[test]
fn speed_changes_by_at_most_24000_dp_a_second_each_second() {
    // 1000 canvas px a second (whole at -104 %), then at once 8000 (gone): the app's speed heads for
    // the new one by at most 24000 dp/s per second, 400 a sample, so the dabs fade over about five
    // samples, not at once: each sample takes 1.04 x 400 / 2000 = 0.208 off (speed tells from 500
    // to 2500 dp/s). Measured over the last 50 ms instead, they fell 0.34, then 0.64, gone in two
    let b = pen(&[("start_thickness", 0.99), ("end_thickness", 0.99), ("speed_opacity", -1.04)]);
    let frame = 1000.0 / 60.0;
    let mut samples: Vec<(f32, f32)> = (0..=20).map(|k| (100.0 + 1000.0 * k as f32 / 60.0, k as f32 * frame)).collect();
    let (x0, t0) = *samples.last().unwrap();
    samples.extend((1..=20).map(|k| (x0 + 8000.0 * k as f32 / 60.0, t0 + k as f32 * frame)));
    let dabs = stroke_of(&b, 30.0, &samples);
    let at = |x: f32| dabs.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).unwrap().opacity;
    let fast = 8000.0 / 60.0;
    let into: Vec<f32> = (0..7).map(|k| at(x0 + fast * k as f32)).collect();
    println!("samples into the fast part: opacity {into:.3?}");
    assert!(into[0] > 0.8, "{into:?}");
    for w in into[..5].windows(2) {
        assert!((w[0] - w[1] - 0.208).abs() < 0.015, "a sample's step {} in {into:?}", w[0] - w[1]);
    }
    assert!(into[6] < 0.03, "{into:?}");
}

#[test]
fn opacity_fades_in_evenly_over_the_start() {
    // start opacity 1 %, start duration 100 % (100 ms): half way in, 1 % + 99 % x 0.5
    let b = pen(&[("start_thickness", 1.0), ("end_thickness", 1.0), ("start_opacity", 0.01)]);
    let dabs = swipe(&b, 1280.0, 1280.0, |_| Vec::new());
    let at = |x: f32| dabs.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).unwrap();
    let half = at(100.0 + 1280.0 * 0.05);
    let t = (half.x - 100.0) / 1280.0 * 1000.0;
    let want = 0.01 + 0.99 * t / 100.0;
    assert!((half.opacity - want).abs() < 0.03, "at {t} ms: {} not {want}", half.opacity);
    assert!(at(100.0 + 1280.0 * 0.15).opacity > 0.99);
}

#[test]
fn spacing_counts_a_dab_as_at_most_30_px_across() {
    // max spacing for 30 px (on in a fresh copy): a 100 px brush at spacing 22 % steps 6.6 px, not 22
    let set = [("start_thickness", 1.0), ("end_thickness", 1.0), ("spacing", 0.22)];
    let samples: Vec<(f32, f32)> =
        (0..=30).map(|k| (100.0 + 640.0 * k as f32 / 60.0, k as f32 * 1000.0 / 60.0)).collect();
    let steps = |a: u32| {
        let dabs = stroke_of(&brush(0, &set, a, FRESH_B), 100.0, &samples);
        let xs: Vec<f32> = dabs.iter().map(|d| d.x).filter(|x| (200.0..350.0).contains(x)).collect();
        xs.windows(2).map(|w| w[1] - w[0]).collect::<Vec<f32>>()
    };
    let on = steps(FRESH_A);
    assert!(!on.is_empty() && on.iter().all(|s| (s - 6.6).abs() < 0.1), "{on:?}");
    // with the switch off, 22 % of the full 100 px
    let off = steps(FRESH_A & !crate::format::switch::SPACING_UPPER_LIMIT);
    assert!(!off.is_empty() && off.iter().all(|s| (s - 22.0).abs() < 0.1), "{off:?}");
}

#[test]
fn spacing_counts_a_thin_dab_as_at_least_3_px_across() {
    // spacing for less than 3 px (on in a fresh copy): a 1 px brush at spacing 50 % steps 1.5 px
    let set = [("start_thickness", 1.0), ("end_thickness", 1.0), ("spacing", 0.5)];
    let samples: Vec<(f32, f32)> =
        (0..=30).map(|k| (100.0 + 640.0 * k as f32 / 60.0, k as f32 * 1000.0 / 60.0)).collect();
    let dabs = stroke_of(&brush(0, &set, FRESH_A, FRESH_B), 1.0, &samples);
    let xs: Vec<f32> = dabs.iter().map(|d| d.x).filter(|x| (200.0..250.0).contains(x)).collect();
    let steps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(!steps.is_empty() && steps.iter().all(|s| (s - 1.5).abs() < 0.05), "{steps:?}");
}

#[test]
fn a_double_brush_lays_its_body_over_an_outline_twice_as_wide() {
    // st07: the body the brush's colour (white) at the thickness, the outline the current colour
    // (black) half the thickness on each side
    let b = brush(2, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let dabs = swipe(&b, 1280.0, 1280.0, |_| Vec::new());
    let (outline, body): (Vec<&Dab>, Vec<&Dab>) = dabs.iter().partition(|d| d.colour == [0.0; 3]);
    assert!(!outline.is_empty() && !body.is_empty());
    assert!(body.iter().all(|d| d.colour == [1.0; 3] && d.flags & OWN_COLOUR != 0));
    let (o, d) = (outline[outline.len() / 2].diameter, body[body.len() / 2].diameter);
    assert!((o / d - 2.0).abs() < 1e-3 && (d - 30.0).abs() < 0.5, "{o} {d}");
    // every body is laid after every outline that reaches it: none covered
    for (k, d) in dabs.iter().enumerate().filter(|(_, d)| d.colour == [1.0; 3]) {
        let covered = dabs[k + 1..].iter().any(|o| {
            o.colour == [0.0; 3] && ((o.x - d.x).powi(2) + (o.y - d.y).powi(2)).sqrt() < (o.diameter + d.diameter) / 2.0
        });
        assert!(!covered, "a body at {} covered", d.x);
    }
}

#[test]
fn scattered_particles_stay_within_the_strokes_width() {
    // st06: scatter, particles 5 % of the thickness, 5 a dab
    let b = brush(
        0,
        &[("start_thickness", 1.0), ("end_thickness", 1.0)],
        FRESH_A | crate::format::switch::SCATTER,
        FRESH_B,
    );
    let dabs = swipe(&b, 600.0, 853.0, |_| Vec::new());
    assert!(dabs.iter().all(|d| (d.diameter - 1.5).abs() < 1e-3 && (d.y - 50.0).abs() <= 15.0));
    let places = (600.0 / (30.0 * 0.22_f32)).round() as usize;
    assert!((dabs.len() as f32 / (5 * places) as f32 - 1.0).abs() < 0.1, "{} particles", dabs.len());
}

/// What a canvas of premultiplied colours over white shows at a pixel, 0..255 grey.
fn shown(c: [f32; 4]) -> f32 {
    255.0 * (c[0] + 1.0 - c[3])
}

/// A Watercolor stroke across a column of black (or none), laid as the app lays a dab that lays its
/// colour in place: what is there moved towards the dab's colour at its opacity, by its strength. What
/// it shows over the black and on white.
fn water(mix: f32, wet: f32, drag: f32, black: bool) -> (f32, f32) {
    let b = brush(
        1,
        &[("colour_mix", mix), ("wetness", wet), ("dragging", drag), ("start_thickness", 1.0), ("end_thickness", 1.0)],
        FRESH_A,
        FRESH_B,
    );
    let w = 1400;
    let mut canvas = vec![[0.0_f32; 4]; w * 100];
    if black {
        for y in 0..100 {
            for x in 600..640 {
                canvas[y * w + x] = [0.0, 0.0, 0.0, 1.0];
            }
        }
    }
    let canvas = std::cell::RefCell::new(canvas);
    swipe(&b, 1000.0, 1000.0, |dabs| {
        let mut told = Vec::new();
        let mut c = canvas.borrow_mut();
        for d in dabs {
            let r = d.diameter / 2.0;
            let (mut sum, mut n) = ([0.0_f32; 4], 0.0);
            for y in (d.y - r).max(0.0) as usize..((d.y + r) as usize + 1).min(100) {
                for x in (d.x - r).max(0.0) as usize..((d.x + r) as usize + 1).min(w) {
                    let dist = ((x as f32 + 0.5 - d.x).powi(2) + (y as f32 + 0.5 - d.y).powi(2)).sqrt();
                    if dist > r {
                        continue;
                    }
                    let px = &mut c[y * w + x];
                    if d.flags & ASKS != 0 {
                        let weight = 1.0 - (dist / r).powi(2);
                        (0..4).for_each(|k| sum[k] += px[k] * weight);
                        n += weight;
                    } else if d.flags & MOVES_PAINT != 0 {
                        let to = [d.colour[0] * d.alpha, d.colour[1] * d.alpha, d.colour[2] * d.alpha, d.alpha];
                        (0..4).for_each(|k| px[k] += (to[k] - px[k]) * d.opacity);
                    }
                }
            }
            if d.flags & ASKS != 0 {
                told.push(if n > 0.0 { sum.map(|s| s / n) } else { [0.0; 4] });
            }
        }
        told
    });
    let c = canvas.borrow();
    (shown(c[50 * w + 620]), shown(c[50 * w + 900]))
}

#[test]
fn watercolor_mixes_dilutes_and_drags_as_the_captures_show() {
    // st08: mix, wetness and dragging 50 %: grey about 32 on white
    let (_, white) = water(0.5, 0.5, 0.5, false);
    println!("50/50/50 on white: {white:.0}");
    assert!((white - 32.0).abs() <= 12.0, "{white}");
    // st10: mix 50, wetness 0, dragging 100: black
    let (_, white) = water(0.5, 0.0, 1.0, false);
    println!("50/0/100 on white: {white:.0}");
    assert!(white <= 12.0, "{white}");
    // st09: all 100: nothing on white, and over black a gap (what it carries from the start, clear)
    let (over, white) = water(1.0, 1.0, 1.0, true);
    println!("100/100/100: on white {white:.0}, over black {over:.0}");
    assert!(white >= 250.0 && over >= 230.0, "{white} {over}");
    // st11: mix 0, wetness 100, dragging 0: nothing on white, black washed to about 200
    let (over, white) = water(0.0, 1.0, 0.0, true);
    println!("0/100/0: on white {white:.0}, over black {over:.0}");
    assert!(white >= 250.0 && (150.0..=235.0).contains(&over), "{white} {over}");
}

/// A Watercolor stroke lays the colour it is drawn in: on a clear canvas, with nothing to pick up,
/// every dab that lays paint lays that colour as its own, whatever its colour mix, wetness and
/// dragging; none lays black (#591). Over paint it mixes in what it picks up, as before.
#[test]
fn watercolor_lays_the_colour_it_is_drawn_in() {
    let orange = [0.9, 0.5, 0.2];
    for (mix, wet, drag) in [(0.0, 0.0, 0.0), (0.5, 0.5, 0.5), (1.0, 1.0, 1.0)] {
        let b = brush(
            1,
            &[
                ("colour_mix", mix),
                ("wetness", wet),
                ("dragging", drag),
                ("start_thickness", 1.0),
                ("end_thickness", 1.0),
            ],
            FRESH_A,
            FRESH_B,
        );
        let clear = |dabs: &[Dab]| dabs.iter().filter(|d| d.flags & ASKS != 0).map(|_| [0.0; 4]).collect();
        let dabs = swipe_in(&b, orange, 600.0, 1000.0, clear);
        let laid: Vec<&Dab> = dabs.iter().filter(|d| d.flags & MOVES_PAINT != 0).collect();
        assert!(laid.len() > 10, "{mix}/{wet}/{drag}: {} dabs lay paint", laid.len());
        for d in laid {
            assert!(d.flags & OWN_COLOUR != 0 && d.colour == orange, "{mix}/{wet}/{drag}: a dab lays {:?}", d.colour);
        }
        // over red paint, a colour mix takes in what it picks up: between the two, no darker
        let red = |dabs: &[Dab]| dabs.iter().filter(|d| d.flags & ASKS != 0).map(|_| [1.0, 0.0, 0.0, 1.0]).collect();
        let over = swipe_in(&b, orange, 600.0, 1000.0, red);
        for d in over.iter().filter(|d| d.flags & MOVES_PAINT != 0) {
            let c = d.colour;
            assert!(c[0] >= 0.9 - 1e-4 && c[1] <= 0.5 + 1e-4 && c[2] <= 0.2 + 1e-4, "{mix}: over red {c:?}");
            assert!(mix > 0.0 || c == orange, "no mix: its own colour over red too, {c:?}");
        }
    }
}

#[test]
fn pressure_curves_are_smooth_through_their_points() {
    // a curve bent through (0.5, 0.7): at its point, and between, smooth and rising
    let c = [(0.0, 0.0), (0.5, 0.7), (1.0, 1.0)];
    assert!((crate::engine::curve_at(&c, 0.5) - 0.7).abs() < 1e-6);
    let mut last = 0.0;
    for k in 1..=100 {
        let v = crate::engine::curve_at(&c, k as f32 / 100.0);
        assert!(v >= last && v <= 1.0);
        last = v;
    }
    // with the thickness's curve switched on, pressure follows it
    let b = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B | (1 << 10));
    assert!(b.ibis.curve(0).is_some() && b.ibis.curve(1).is_none());
}

/// A stroke at `diameter` canvas pixels along `points` (x, y), a sample every 1/60 s at full
/// pressure: its dabs.
fn drawn(b: &Rc<Brush>, diameter: f32, points: &[(f32, f32)]) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter, seed: 7, ..Begin::default() });
    let samples: Vec<Sample> = points
        .iter()
        .enumerate()
        .map(|(k, &(x, y))| Sample { x, y, pressure: 1.0, ms: k as f64 * 1000.0 / 60.0 })
        .collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

/// The pixels `dabs` lay on a `w` × `h` canvas, as the app reads them from their words: each pixel
/// takes the share of it a dab's tip covers (a round across its angle, squashed across it), all or
/// nothing past the dab's threshold (word 16: over 1 - threshold paints fully, the rest, with word
/// 17 at 0, not at all), times its opacity; the strongest dab kept.
fn laid(dabs: &[Dab], w: usize, h: usize) -> Vec<f32> {
    const N: usize = 8;
    let mut px = vec![0.0_f32; w * h];
    for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
        let mut bytes = Vec::new();
        d.write(&mut bytes);
        let word = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        let (x0, y0, r, angle, ratio, opacity, threshold) =
            (word(0), word(1), word(2) / 2.0, word(3), word(4), word(5), word(16));
        // its tip laid past it each way, as the app lays it
        let (r, ry) = (r + crate::engine::PAST, r * ratio + crate::engine::PAST);
        let (c, s) = (angle.cos(), angle.sin());
        for y in (y0 - r - 1.0).max(0.0) as usize..((y0 + r + 2.0) as usize).min(h) {
            for x in (x0 - r - 1.0).max(0.0) as usize..((x0 + r + 2.0) as usize).min(w) {
                let mut inside = 0;
                for k in 0..N * N {
                    let dx = x as f32 + ((k % N) as f32 + 0.5) / N as f32 - x0;
                    let dy = y as f32 + ((k / N) as f32 + 0.5) / N as f32 - y0;
                    let (u, v) = ((dx * c + dy * s) / r, (-dx * s + dy * c) / ry);
                    inside += usize::from(u * u + v * v <= 1.0);
                }
                let mut cover = inside as f32 / (N * N) as f32;
                if threshold > 0.0 {
                    cover = if cover > 1.0 - threshold { 1.0 } else { 0.0 };
                }
                let p = &mut px[y * w + x];
                *p = p.max(cover * opacity);
            }
        }
    }
    px
}

/// Pixels neither clear nor fully painted: a soft edge's.
fn soft_pixels(px: &[f32]) -> usize {
    px.iter().filter(|&&v| v > 0.02 && v < 0.98).count()
}

/// A fresh copy with anti-aliasing off (its other switches as they are), its ends not thinned.
fn aliased(set: &[(&str, f32)]) -> Rc<Brush> {
    let mut all = vec![("start_thickness", 1.0), ("end_thickness", 1.0)];
    all.extend_from_slice(set);
    brush(0, &all, FRESH_A & !crate::format::switch::ANTI_ALIASING, FRESH_B)
}

/// The report's stroke at 45 px: a slow line across, and the ink down its middle column.
fn line_45(b: &Rc<Brush>) -> (Vec<f32>, f32) {
    let points: Vec<(f32, f32)> = (0..=60).map(|k| (40.0 + 5.0 * k as f32, 50.3)).collect();
    let px = laid(&drawn(b, 45.0, &points), 400, 100);
    let middle = (0..100).map(|y| px[y * 400 + 200]).sum();
    (px, middle)
}

/// A brush's thickness is its stroke's width (the slider's px a diameter, not a radius: a 30 px pen
/// measured 28 to 30 px across in the other app), with anti-aliasing on or off; with it off, a
/// stroke under a pixel thin still lays whole pixels, as the app raises the least thickness to 1 px.
#[test]
fn a_stroke_is_as_wide_as_its_thickness_and_never_under_a_pixel_without_anti_aliasing() {
    let smooth = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let (_, on) = line_45(&smooth);
    let (_, off) = line_45(&aliased(&[]));
    println!("45 px: {on:.2} px across with anti-aliasing, {off:.2} without");
    assert!((on - 45.0).abs() <= 1.0, "anti-aliased: {on}");
    assert!((off - 45.0).abs() <= 1.0 && off.fract() == 0.0, "aliased, whole pixels: {off}");
    // 0.4 px thin: nothing at all once made hard, unless it is a pixel at least
    let points: Vec<(f32, f32)> = (0..=40).map(|k| (40.0 + 5.0 * k as f32, 50.3)).collect();
    let px = laid(&drawn(&aliased(&[]), 0.4, &points), 400, 100);
    let painted = px.iter().filter(|&&v| v > 0.5).count();
    println!("0.4 px without anti-aliasing: {painted} pixels painted");
    assert!(painted >= 190, "a pixel-wide line across 200 px: {painted}");
}

/// A dab is handed to the app smaller by what the app lays its tip past it, so it lies as wide as it
/// is; one too thin for that (a pen touching lightly) covers as little by being fainter, unless its
/// pixels are hard. One that asks for the colours under it is handed over as it is.
#[test]
fn a_dab_is_laid_as_wide_as_it_is_and_covers_no_more_when_thinner_than_the_app_lays() {
    use crate::engine::PAST;
    let handed = |d: Dab| {
        let mut bytes = Vec::new();
        d.write(&mut bytes);
        let word = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        (word(2) / 2.0, word(4), word(5))
    };
    for (diameter, ratio) in
        [(40.0_f32, 1.0_f32), (6.0, 1.0), (2.0, 1.0), (1.0, 1.0), (0.3, 1.0), (40.0, 0.2), (3.0, 0.3)]
    {
        let (half, squash, opacity) = handed(Dab { diameter, ratio, opacity: 0.8, ..Dab::default() });
        let (wide, high) = (2.0 * (half + PAST), 2.0 * (half * squash + PAST));
        let inked = wide * high * opacity / 0.8;
        println!("{diameter} x {ratio}: laid {wide:.2} x {high:.2} px at {opacity:.3}");
        assert!((wide - diameter.max(2.0 * PAST)).abs() < 0.03, "{diameter}: {wide} wide");
        assert!(inked <= diameter * diameter * ratio * 1.02, "{diameter} x {ratio}: {inked} inked");
        assert!(opacity == 0.8 || diameter * ratio < 2.0 * PAST, "{diameter} x {ratio}: fainter, {opacity}");
    }
    let hard = Dab { diameter: 1.0, ratio: 1.0, opacity: 0.8, threshold: 0.5, ..Dab::default() };
    assert_eq!(handed(hard).2, 0.8, "hard pixels stay whole");
    assert_eq!(handed(hard).0, 0.5, "a hard dab stays a pixel across: made thinner, the app paints none of it");
    let asks = Dab { diameter: 6.0, ratio: 1.0, flags: ASKS, ..Dab::default() };
    assert_eq!(handed(asks).0, 3.0);
}

/// With anti-aliasing off every pixel a stroke lays is painted fully or not at all (hard,
/// pixel-stepped edges, also on a slant and for a Double brush's outline and body); on, its edges
/// are soft.
#[test]
fn without_anti_aliasing_a_stroke_has_hard_pixel_edges() {
    let slant: Vec<(f32, f32)> = (0..=60).map(|k| (40.0 + 5.0 * k as f32, 20.0 + 1.1 * k as f32)).collect();
    let smooth = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let soft = soft_pixels(&laid(&drawn(&smooth, 21.0, &slant), 400, 100));
    let hard = soft_pixels(&laid(&drawn(&aliased(&[]), 21.0, &slant), 400, 100));
    let double = {
        let mut ibis = aliased(&[]).ibis.clone();
        ibis.set_kind(2);
        Rc::new(load(&crate::brush::data_of(&ibis, &[None, None, None])).unwrap())
    };
    let outlined = soft_pixels(&laid(&drawn(&double, 21.0, &slant), 400, 100));
    println!("soft pixels on a slant: {soft} anti-aliased, {hard} without, {outlined} Double without");
    assert!(soft > 200, "anti-aliased edges are soft: {soft}");
    assert_eq!((hard, outlined), (0, 0), "no soft pixel without anti-aliasing");
}

/// A tap of a brush squashed upright (aspect -60 %) without anti-aliasing lays a dot of whole
/// pixels: as tall as its thickness and as narrow as its aspect makes it, upright.
#[test]
fn a_tap_without_anti_aliasing_lays_a_dot_of_whole_pixels_its_aspect_shapes() {
    let b = aliased(&[("aspect", -0.6)]);
    let px = laid(&drawn(&b, 20.0, &[(50.3, 50.6)]), 100, 100);
    let rows: Vec<usize> = (0..100).filter(|&y| (0..100).any(|x| px[y * 100 + x] > 0.5)).collect();
    let cols: Vec<usize> = (0..100).filter(|&x| (0..100).any(|y| px[y * 100 + x] > 0.5)).collect();
    let (tall, wide) = (rows.len(), cols.len());
    println!("dot: {wide} x {tall} px, {} soft pixels", soft_pixels(&px));
    assert_eq!(soft_pixels(&px), 0, "whole pixels");
    assert!((19..=21).contains(&tall), "as tall as its thickness: {tall}");
    assert!((8..=10).contains(&wide), "as narrow as 1 - 0.95 x 60 % of it: {wide}");
}

/// Without anti-aliasing each dab sits on the pixel grid by its size: an odd one on a pixel's
/// middle, an even one on a pixel corner, its size whole pixels; not with dots or anti-aliasing. So
/// a 1 px line on a slant never drops a pixel (off the grid a 1 px round covers no pixel by half).
#[test]
fn without_anti_aliasing_dabs_sit_on_the_pixel_grid() {
    let slant: Vec<(f32, f32)> = (0..=60).map(|k| (40.3 + 5.0 * k as f32, 20.7 + 1.3 * k as f32)).collect();
    let on = |dabs: &[Dab], at: f32| dabs.iter().all(|d| d.x.fract() == at && d.y.fract() == at);
    for (size, at) in [(1.0, 0.5), (1.4, 0.5), (2.0, 0.0), (2.6, 0.5), (21.0, 0.5), (30.0, 0.0)] {
        let dabs = drawn(&aliased(&[]), size, &slant);
        assert!(dabs.len() > 30 && on(&dabs, at), "{size} px: on {at}");
        assert!(dabs.iter().all(|d| d.diameter.fract() == 0.0), "{size} px: whole pixels");
    }
    // with dots, on their grid instead (21 px at 50 %: 10.5, whole pixels 10, even: corners)
    let dotted = drawn(&aliased(&[("dot", 0.5)]), 21.0, &slant);
    let smooth = drawn(&brush(0, &[], FRESH_A, FRESH_B), 1.0, &slant);
    assert!(on(&dotted, 0.0) && !on(&smooth, 0.5), "the dots' grid, or off it with anti-aliasing");
    // a 1 px line across 240 px: a pixel in every column it crosses
    let px = laid(&drawn(&aliased(&[]), 1.0, &slant), 400, 100);
    let gaps = (41..340).filter(|&x| (0..100).all(|y| px[y * 400 + x] < 0.5)).count();
    println!("1 px hard line on a slant: {gaps} columns without a pixel");
    assert_eq!(gaps, 0);
}

/// Without anti-aliasing a blurred dab keeps its blur (only the hard round is made all or nothing).
#[test]
fn without_anti_aliasing_a_blurred_dab_stays_soft() {
    let blurred = aliased(&[("start_blur", 0.6), ("middle_blur", 0.6), ("end_blur", 0.6)]);
    let points: Vec<(f32, f32)> = (0..=20).map(|k| (40.0 + 5.0 * k as f32, 50.0)).collect();
    let dabs = drawn(&blurred, 21.0, &points);
    assert!(dabs.iter().all(|d| d.tip > 0 && d.threshold == 0.0), "blurred: soft");
    let hard = drawn(&aliased(&[]), 21.0, &points);
    assert!(hard.iter().all(|d| d.tip == 0 && d.threshold == 0.5), "unblurred: hard");
}

/// An end longer than 100 % lasts as the app times it: 50 ms at 100 %, growing evenly to 500 ms at
/// 500 % (so 275 ms at 300 %); the start 100 ms a 100 %. The part held back before the pen lifts is
/// the end's length.
#[test]
fn an_end_over_a_hundred_percent_lasts_its_time() {
    for (duration, ms) in [(0.5, 25.0), (1.0, 50.0), (3.0, 275.0), (5.0, 500.0)] {
        let b = pen(&[("end_duration", duration)]);
        let mut s = Stroke::new(Rc::clone(&b), Begin { colour: [0.0; 3], diameter: 30.0, seed: 7, ..Begin::default() });
        // 1000 px a second (speed doesn't tell), x = 100 + t
        let samples: Vec<Sample> = (0..=60)
            .map(|k| {
                let t = k as f32 * 1000.0 / 60.0;
                Sample { x: 100.0 + t, y: 50.0, pressure: 1.0, ms: f64::from(t) }
            })
            .collect();
        s.add(&samples);
        let last = s.out.iter().map(|d| d.x).fold(0.0, f32::max);
        let held = 1100.0 - last;
        println!("end {duration}: {held:.1} ms held back (want {ms})");
        assert!(held >= ms && held <= ms + 8.0, "end {duration}: {held} ms held, want {ms}");
    }
}

/// A speed setting above 0 thins (or fades) a slow stroke to 1/(k + 1) and fills it out when fast
/// (thickness up to 1 + k²/(k + 1)); below 0 it leaves a slow stroke whole.
#[test]
fn a_positive_speed_setting_thins_slow_strokes_and_fills_fast_ones() {
    let middle = |b: &Rc<Brush>, speed: f32| {
        let dabs = swipe(b, 1280.0, speed, |_| Vec::new());
        let m: Vec<&Dab> = dabs.iter().filter(|d| (500.0..900.0).contains(&d.x)).collect();
        let n = m.len().max(1) as f32;
        (m.iter().map(|d| d.diameter).sum::<f32>() / n, m.iter().map(|d| d.opacity).sum::<f32>() / n)
    };
    let ends = [("start_thickness", 1.0), ("end_thickness", 1.0)];
    let thick = brush(0, &[ends[0], ends[1], ("speed_thickness", 1.0)], FRESH_A, FRESH_B);
    let faint = brush(0, &[ends[0], ends[1], ("speed_opacity", 1.0)], FRESH_A, FRESH_B);
    let (slow, _) = middle(&thick, 427.0);
    let (fast, _) = middle(&thick, 9000.0);
    let (_, slow_opacity) = middle(&faint, 427.0);
    println!("speed +100 %: {slow:.1} px slow, {fast:.1} fast; opacity {slow_opacity:.2} slow");
    assert!((slow - 15.0).abs() < 0.5, "slow: half as thick: {slow}");
    assert!((fast - 45.0).abs() < 0.5, "fast: 1.5 times as thick: {fast}");
    assert!((slow_opacity - 0.5).abs() < 0.02, "slow: half as opaque: {slow_opacity}");
}

#[test]
fn position_jitter_throws_a_dab_a_random_share_of_its_width_any_way() {
    // the app: a random direction, a random share (0..1) of the width times the setting, so the
    // mean throw is half of it (not two thirds, as an even spread over the round would give)
    let b = pen(&[("start_thickness", 1.0), ("end_thickness", 1.0), ("jitter_position", 1.0)]);
    let dabs = swipe(&b, 1280.0, 640.0, |_| Vec::new());
    let throws: Vec<f32> = dabs.iter().filter(|d| (300.0..1200.0).contains(&d.x)).map(|d| (d.y - 50.0).abs()).collect();
    assert!(throws.len() > 100);
    // |y| of a throw r at an even angle: mean r x 2/pi; r even in 0..1 gives 1/pi of the width
    let mean = throws.iter().sum::<f32>() / throws.len() as f32 / 30.0;
    assert!((mean - 1.0 / std::f32::consts::PI).abs() < 0.04, "{mean}");
}

/// The layer (premultiplied RGBA) `strokes` lay one after another on a clear `w` × `h` one, each
/// dab over what the ones before laid: its tip's round (squashed across its angle) with a one-pixel
/// soft edge, as opaque as its opacity and flow; one laid behind in the colour of the layer as it
/// was before its stroke laid over its own, as the app lays it.
fn layered(strokes: &[Vec<Dab>], w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut px = vec![[0.0_f32; 4]; w * h];
    for dabs in strokes {
        let before = px.clone();
        for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
            let r = d.diameter / 2.0;
            let (c, s) = (d.angle.cos(), d.angle.sin());
            for y in (d.y - r - 1.0).max(0.0) as usize..((d.y + r + 2.0) as usize).min(h) {
                for x in (d.x - r - 1.0).max(0.0) as usize..((d.x + r + 2.0) as usize).min(w) {
                    let (dx, dy) = (x as f32 + 0.5 - d.x, y as f32 + 0.5 - d.y);
                    let (u, v) = ((dx * c + dy * s) / r, (-dx * s + dy * c) / (r * d.ratio));
                    let cover = (1.0 - ((u * u + v * v).sqrt() - 1.0) * r).clamp(0.0, 1.0);
                    let a = cover * d.opacity.min(1.0) * d.flow.min(1.0);
                    let b = before[y * w + x];
                    let colour: [f32; 3] = if d.flags & BEHIND != 0 {
                        std::array::from_fn(|k| b[k] + d.colour[k] * (1.0 - b[3]))
                    } else {
                        d.colour
                    };
                    let p = &mut px[y * w + x];
                    *p = std::array::from_fn(|k| p[k] * (1.0 - a) + colour.get(k).copied().unwrap_or(1.0) * a);
                }
            }
        }
    }
    px
}

/// The colours `dabs` lay on a `w` × `h` canvas of `under` (a clear layer over it, see [`layered`]).
fn painted(dabs: &[Dab], w: usize, h: usize, under: [f32; 3]) -> Vec<[f32; 3]> {
    let px = layered(&[dabs.to_vec()], w, h);
    px.into_iter().map(|p| std::array::from_fn(|k| p[k] + under[k] * (1.0 - p[3]))).collect()
}

/// The rough-night brush (see below) draws an H: its left stroke down, then its bar across from
/// it. The bar's outline goes behind the paint the layer held before the bar, so the left stroke's
/// cream body stays cream where the bar's outline passes over it, while that outline still shows
/// black beyond the left stroke, and the bar's body is cream where it crosses.
#[test]
fn a_double_brushs_outline_goes_behind_the_paint_before_its_stroke() {
    let found = crate::brush::brushes_in(include_bytes!("fixtures/rough-night-outline.png"));
    let b = Rc::new(load(&crate::brush::data_of(&found[0], &[None, None, None])).unwrap());
    let (w, h) = (480, 400);
    let down: Vec<(f32, f32)> = (0..=30).map(|k| (120.0, 50.0 + k as f32 * 10.0)).collect();
    let across: Vec<(f32, f32)> = (0..=20).map(|k| (120.0 + k as f32 * 12.0, 200.0)).collect();
    let (left, bar) = (drawn(&b, 82.0, &down), drawn(&b, 82.0, &across));
    assert!(bar.iter().any(|d| d.flags & BEHIND != 0), "the bar's outlines are laid behind");
    assert!(bar.iter().all(|d| d.flags & BEHIND == 0 || d.colour == [0.0; 3]), "only its outlines are");
    let px = layered(&[left, bar], w, h);
    let at = |x: usize, y: usize| -> [f32; 3] {
        let p = px[y * w + x];
        std::array::from_fn(|k| p[k] + (1.0 - p[3]))
    };
    let cream = [251.0 / 255.0, 243.0 / 255.0, 236.0 / 255.0];
    let is = |p: [f32; 3], c: [f32; 3]| (0..3).all(|k| (p[k] - c[k]).abs() < 0.02);
    // the left stroke's body, 60 px above and below the bar's middle: where the bar's outline passes
    for (x, y) in [(120, 140), (120, 260), (105, 140), (135, 260)] {
        assert!(is(at(x, y), cream), "the left stroke's body at ({x}, {y}) stays cream: {:?}", at(x, y));
    }
    // the bar's outline past the left stroke, over the clear layer, and its body where it crosses
    for (x, y) in [(300, 140), (300, 260)] {
        assert!(at(x, y).iter().all(|&v| v < 0.05), "the bar's outline at ({x}, {y}) is black: {:?}", at(x, y));
    }
    assert!(is(at(120, 200), cream) && is(at(300, 200), cream), "the bar's body is cream");
}

/// A brush a tester shared as a picture of its code ("rough night (outline)", 14.1.0): a Double
/// brush whose body is its own cream and whose outline is the current colour. Read from the picture
/// and drawn across, its middle is the cream body and a black outline as wide again runs along both
/// sides of it, not one plain colour.
#[test]
fn the_rough_night_outline_brush_draws_a_cream_body_inside_a_black_outline() {
    let found = crate::brush::brushes_in(include_bytes!("fixtures/rough-night-outline.png"));
    assert_eq!(found.len(), 1, "one code in the picture");
    let ibis = &found[0];
    assert!(ibis.name.contains("rough night (outline)"), "{:?}", ibis.name);
    assert_eq!((ibis.kind(), ibis.colour(), ibis.get("thickness")), (Kind::Double, [251, 243, 236, 255], 82.0));
    let b = Rc::new(load(&crate::brush::data_of(ibis, &[None, None, None])).unwrap());
    let (w, h, y) = (480, 300, 150.0);
    let points: Vec<(f32, f32)> = (0..=40).map(|k| (60.0 + k as f32 * 9.0, y)).collect();
    let px = painted(&drawn(&b, 82.0, &points), w, h, [1.0; 3]);
    let at = |dy: f32| px[(y + dy) as usize * w + 240];
    let cream = [251.0 / 255.0, 243.0 / 255.0, 236.0 / 255.0];
    for dy in [-20.0, 0.0, 20.0] {
        let p = at(dy);
        assert!((0..3).all(|k| (p[k] - cream[k]).abs() < 0.02), "the body is its own cream {dy} px across: {p:?}");
    }
    for dy in [-60.0, 60.0] {
        let p = at(dy);
        assert!(p.iter().all(|&v| v < 0.05), "the outline is the current black {dy} px across: {p:?}");
    }
    for dy in [-90.0, 90.0] {
        assert_eq!(at(dy), [1.0; 3], "nothing past the outline, {dy} px across");
    }
}

/// The brush a tester shared as a picture of its code ("for design", 14.1.0): a Double brush whose
/// own colour is a pale pink (#FFF6F6, opaque), with neither Select outline colour nor Fill with
/// current colour, a 2.8 px absolute outline and no colour jitter.
fn for_design() -> crate::format::Ibis {
    let found = crate::brush::brushes_in(include_bytes!("fixtures/for-design.png"));
    assert_eq!(found.len(), 1, "one code in the picture");
    let ibis = found[0].clone();
    assert_eq!(ibis.name, "for design");
    assert_eq!((ibis.kind(), ibis.colour(), ibis.blend()), (Kind::Double, [255, 246, 246, 255], 0));
    assert!((ibis.get("thickness") - 9.1).abs() < 1e-4 && (ibis.get("shadow_size") - 2.8).abs() < 1e-4);
    let (select, absolute) = (crate::format::switch::SELECT_SHADOW_COLOUR, crate::format::switch::ABSOLUTE_SHADOW);
    assert_eq!(ibis.switches() & (select | absolute), absolute);
    assert_eq!(ibis.switches_b() & crate::format::switch::FILL_WITH_CURRENT, 0);
    for key in ["jitter_hue", "jitter_saturation", "jitter_brightness", "opacity"] {
        assert_eq!(ibis.get(key), if key == "opacity" { 1.0 } else { 0.0 }, "{key}");
    }
    ibis
}

/// The dabs of a stroke of `ibis` through `points`, a sample a frame at full pressure, 9.1 px across
/// (its thickness) in `colour`.
fn for_design_stroke(ibis: &crate::format::Ibis, points: &[(f32, f32)], colour: [f32; 3]) -> Vec<Dab> {
    let b = Rc::new(load(&crate::brush::data_of(ibis, &[None, None, None])).unwrap());
    let mut s = Stroke::new(b, Begin { colour, diameter: 9.1, seed: 7, ..Begin::default() });
    let samples: Vec<Sample> = points
        .iter()
        .enumerate()
        .map(|(k, &(x, y))| Sample { x, y, pressure: 1.0, ms: k as f64 * 1000.0 / 60.0 })
        .collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

/// "for design" drawn with the colour black, then with a salmon (#C67766), as the tester had them
/// (black the colour, salmon the second): its body is its own pale pink both times and its outline
/// the colour, as the app it came from draws it (the tester's screenshot shows the same #FFF6F6
/// there, with black).
#[test]
fn the_for_design_brush_draws_its_own_pale_pink_body_whatever_the_colour() {
    let ibis = for_design();
    let (black, salmon, pale) =
        ([0.0; 3], [198.0 / 255.0, 119.0 / 255.0, 102.0 / 255.0], [1.0, 246.0 / 255.0, 246.0 / 255.0]);
    let (w, h, y) = (480, 300, 150.0);
    let points: Vec<(f32, f32)> = (0..=40).map(|k| (60.0 + k as f32 * 9.0, y)).collect();
    let near = |p: [f32; 3], c: [f32; 3]| (0..3).all(|k| (p[k] - c[k]).abs() < 0.01);
    for colour in [black, salmon] {
        let px = painted(&for_design_stroke(&ibis, &points, colour), w, h, [1.0; 3]);
        let at = |dy: f32| px[(y + dy) as usize * w + 240];
        for dy in [-4.0, -2.0, 0.0, 2.0] {
            let p = at(dy);
            assert!(near(p, pale), "the body {dy} px across is its own #FFF6F6 with the colour {colour:?}: {p:?}");
        }
        for dy in [-7.0, 6.0] {
            let p = at(dy);
            assert!(near(p, colour), "the outline {dy} px across is the colour {colour:?}: {p:?}");
        }
        for dy in [-10.0, 10.0] {
            assert_eq!(at(dy), [1.0; 3], "nothing past the outline, {dy} px across");
        }
    }
}

/// "for design" drawn down, then across it: the second stroke's outline goes behind the first's
/// body where they cross (that body stays pale pink), its own body over the first's outline, and
/// its outline black past the first stroke.
#[test]
fn the_for_design_brush_s_outline_goes_behind_an_earlier_stroke_s_body() {
    let ibis = for_design();
    let (w, h) = (300, 300);
    let down: Vec<(f32, f32)> = (0..=30).map(|k| (150.0, 30.0 + k as f32 * 8.0)).collect();
    let across: Vec<(f32, f32)> = (0..=30).map(|k| (30.0 + k as f32 * 8.0, 150.0)).collect();
    let (first, second) = (for_design_stroke(&ibis, &down, [0.0; 3]), for_design_stroke(&ibis, &across, [0.0; 3]));
    let px = layered(&[first, second.clone()], w, h);
    let at = |x: usize, y: usize| -> [f32; 3] {
        let p = px[y * w + x];
        std::array::from_fn(|k| p[k] + (1.0 - p[3]))
    };
    let pale = [1.0, 246.0 / 255.0, 246.0 / 255.0];
    let near = |p: [f32; 3], c: [f32; 3]| (0..3).all(|k| (p[k] - c[k]).abs() < 0.01);
    // the second stroke's outline band (6.5 px off its middle) over the first's body
    for (x, y) in [(148, 143), (152, 156), (150, 143), (150, 156)] {
        assert!(near(at(x, y), pale), "the first stroke's body at ({x}, {y}) stays pale pink: {:?}", at(x, y));
    }
    // the second stroke's body over the first's outline, 6.5 px off the first's middle
    for (x, y) in [(143, 150), (156, 150)] {
        assert!(near(at(x, y), pale), "the second stroke's body at ({x}, {y}) is over: {:?}", at(x, y));
    }
    // past the first stroke, the second's outline is black
    for (x, y) in [(100, 143), (200, 156)] {
        assert!(near(at(x, y), [0.0; 3]), "the second stroke's outline at ({x}, {y}): {:?}", at(x, y));
    }
    assert!(second.iter().any(|d| d.flags & BEHIND != 0), "the outline's dabs are laid behind");
    assert!(second.iter().all(|d| d.flags & BEHIND == 0 || d.colour == [0.0; 3]), "only the outline's are");
}

/// A stroke's dabs from `samples` (x, ms) along y 50 at `pressure`, a brush `diameter` across, on a
/// canvas `canvas` (width, height) across.
fn stroke_with(b: &Rc<Brush>, diameter: f32, samples: &[(f32, f32)], pressure: f32, canvas: [f32; 2]) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter, seed: 7, canvas, ..Begin::default() });
    let samples: Vec<Sample> =
        samples.iter().map(|&(x, t)| Sample { x, y: 50.0, pressure, ms: f64::from(t) }).collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

/// Samples from x 100 along `length` at `speed` canvas pixels a second, one every 1/60 s: (x, ms).
fn even(length: f32, speed: f32) -> Vec<(f32, f32)> {
    let ms = length / speed * 1000.0;
    let n = (ms / (1000.0 / 60.0)).ceil() as usize;
    (0..=n).map(|k| (k as f32 * 1000.0 / 60.0).min(ms)).map(|t| (100.0 + speed * t / 1000.0, t)).collect()
}

/// A brush of the fresh copy, its ends as thick as its middle, with `set`.
fn flat(kind: u16, set: &[(&str, f32)], a: u32, b: u32) -> Rc<Brush> {
    let mut all = vec![("start_thickness", 1.0), ("end_thickness", 1.0), ("speed_thickness", 0.0)];
    all.extend_from_slice(set);
    brush(kind, &all, a, b)
}

const SCATTER: u32 = 1 << 16;

#[test]
fn blur_goes_evenly_from_its_start_to_its_middle() {
    // start blur 0, middle 100 %, start duration 100 % (100 ms): t ms in, the blur is t / 100, so
    // the tip (blur x 5, rounded) at 20 ms is 1 (eased out squared it was 0.36: tip 2)
    let b = flat(0, &[("start_blur", 0.0), ("middle_blur", 1.0), ("end_blur", 1.0)], FRESH_A, FRESH_B);
    let dabs = swipe(&b, 600.0, 1000.0, |_| Vec::new());
    let mut checked = 0;
    for d in &dabs {
        let t = d.x - 100.0;
        let want = 5.0 * t / 100.0;
        if t < 100.0 && (want.fract() - 0.5).abs() > 0.05 {
            assert_eq!(d.tip, want.round() as u32, "at {t} ms");
            checked += 1;
        }
    }
    assert!(checked > 10);
}

#[test]
fn pressure_and_speed_take_shares_of_the_blur() {
    let middle = |b: &[(&str, f32)]| {
        let mut all = vec![("start_blur", 0.8), ("middle_blur", 0.8), ("end_blur", 0.8)];
        all.extend_from_slice(b);
        flat(0, &all, FRESH_A, FRESH_B)
    };
    let tips = |dabs: &[Dab]| dabs.iter().map(|d| d.tip).collect::<std::collections::BTreeSet<_>>();
    // pressure 50 %: 0.8 x (1 - 1 x 0.5) = 0.4, tip 2 (added, it was 0.8 + 0.5, tip 5); at 200 %, none
    let slow = even(200.0, 1000.0);
    assert_eq!(
        tips(&stroke_with(&middle(&[("pressure_blur", 1.0)]), 30.0, &slow, 0.5, [0.0; 2])),
        std::collections::BTreeSet::from([2])
    );
    assert_eq!(
        tips(&stroke_with(&middle(&[("pressure_blur", 2.0)]), 30.0, &slow, 0.5, [0.0; 2])),
        std::collections::BTreeSet::from([0])
    );
    // 4800 canvas px a second = 1500 dp: speed tells by (1500 - 500) / 2000 = 0.5. Blur 0.4: at -100 %,
    // 0.4 x 0.5 = 0.2, tip 1 (added: 0.4 - 0.5, tip 0); at +100 %, 0.4 x (1 + (0.5 - 1/2)) = 0.4,
    // tip 2 (added: 0.9, tip 5)
    let set = |k: f32| [("start_blur", 0.4), ("middle_blur", 0.4), ("end_blur", 0.4), ("speed_blur", k)];
    for (k, want) in [(-1.0, 1), (1.0, 2)] {
        let dabs = swipe(&flat(0, &set(k), FRESH_A, FRESH_B), 1500.0, 4800.0, |_| Vec::new());
        let mid: Vec<&Dab> = dabs.iter().filter(|d| d.x > 700.0 && d.x < 1000.0).collect();
        assert!(mid.len() > 10 && mid.iter().all(|d| d.tip == want), "speed blur {k}: {:?}", tips(&dabs));
    }
}

#[test]
fn blur_jitter_takes_a_random_share_off_each_dab() {
    // blur 100 %, its jitter 100 %: each dab's blur 1 - r, so its tip round(5 (1 - r)) is 2.5 on average
    let set = [("start_blur", 1.0), ("middle_blur", 1.0), ("end_blur", 1.0), ("jitter_blur", 1.0)];
    let dabs = swipe(&flat(0, &set, FRESH_A, FRESH_B), 1500.0, 1000.0, |_| Vec::new());
    let mean = dabs.iter().map(|d| d.tip as f32).sum::<f32>() / dabs.len() as f32;
    let kinds = dabs.iter().map(|d| d.tip).collect::<std::collections::BTreeSet<_>>();
    println!("{} dabs, mean tip {mean:.2}, tips {kinds:?}", dabs.len());
    assert!((mean - 2.5).abs() < 0.3 && kinds.len() >= 5, "mean {mean}, {kinds:?}");
}

#[test]
fn particles_crowd_the_middle_or_the_rim_as_their_deviation_says() {
    use crate::engine::particle_reach;
    // deviation 0.5 (f 0.5): r2 against 0.25 + 0.5 r1; -0.5 (f 1.5): 0.5 + 0.5 v
    for (dev, r1, r2, want) in
        [(0.5, 0.2, 0.3, 0.2), (0.5, 0.2, 0.4, 0.8), (-0.5, 0.2, 0.1, 0.6), (-0.5, 0.2, 0.5, 0.9), (1.0, 0.3, 0.6, 0.7)]
    {
        assert!((particle_reach(dev, r1, r2) - want).abs() < 1e-6, "{dev} {r1} {r2}");
    }
    // a tap: one dab 30 px across at (100, 50), 100 particles. At -1 all on its rim; at +1 even by
    // distance (a mean of half the radius); the other way round before
    let reach = |dev: f32| {
        let set = [("particle_density", 100.0), ("particle_deviation", dev)];
        let dabs = stroke_with(&flat(0, &set, FRESH_A | SCATTER, FRESH_B), 30.0, &[(100.0, 0.0)], 1.0, [0.0; 2]);
        assert_eq!(dabs.len(), 100);
        dabs.iter().map(|d| ((d.x - 100.0).powi(2) + (d.y - 50.0).powi(2)).sqrt() / 15.0).collect::<Vec<f32>>()
    };
    assert!(reach(-1.0).iter().all(|u| (u - 1.0).abs() < 1e-3));
    let middle = reach(1.0);
    let mean = middle.iter().sum::<f32>() / 100.0;
    assert!((mean - 0.5).abs() < 0.1, "mean {mean}");
}

#[test]
fn an_absolute_particle_size_counts_particles_by_the_dabs_area() {
    use crate::engine::particle_count;
    // trunc(T^2 x density / 10000), at most 100: 30 px at 50 = 4.5 -> 4; 10 px -> 0; 200 px -> 100
    assert_eq!(particle_count(50.0, 30.0, true), 4);
    assert_eq!(particle_count(50.0, 10.0, true), 0);
    assert_eq!(particle_count(50.0, 200.0, true), 100);
    assert_eq!(particle_count(50.0, 30.0, false), 50);
    let set = [("particle_density", 50.0), ("particle_size", 2.0)];
    let b = flat(0, &set, FRESH_A | SCATTER | (1 << 19), FRESH_B);
    assert_eq!(stroke_with(&b, 30.0, &[(100.0, 0.0)], 1.0, [0.0; 2]).len(), 4);
}

#[test]
fn colour_jitter_moves_saturation_either_way_and_brightness_by_whole_units() {
    use crate::engine::jittered;
    let near = |got: [f32; 3], want: [f32; 3]| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-5);
    // (0.5, 0.25, 0.25): red, saturation 0.5, brightness 0.5
    let c = [0.5, 0.25, 0.25];
    // saturation 0.4 at r 0.25: 0.5 - 0.4 x 0.5 = 0.3; brightness 0.2 at r 0.5: 0.6 -> (0.6, 0.42, 0.42)
    let got = jittered(c, [0.0, 0.4, 0.2], [0.5, 0.25, 0.5]);
    assert!(near(got, [0.6, 0.42, 0.42]), "{got:?}");
    // saturation at r 0.9: 0.5 + 0.4 x 0.8 = 0.82 -> (0.5, 0.09, 0.09)
    let got = jittered(c, [0.0, 0.4, 0.0], [0.5, 0.9, 0.0]);
    assert!(near(got, [0.5, 0.09, 0.09]), "{got:?}");
    // brightness -0.4 at r 0.5: 0.3 -> (0.3, 0.15, 0.15); +1 at r 1: 1.5, kept to 1
    assert!(near(jittered(c, [0.0, 0.0, -0.4], [0.5, 0.5, 0.5]), [0.3, 0.15, 0.15]));
    assert!(near(jittered(c, [0.0, 0.0, 1.0], [0.5, 0.5, 1.0]), [1.0, 0.5, 0.5]));
}

#[test]
fn with_dots_dabs_sit_on_a_grid_of_the_thickness_times_the_dot() {
    let on = |d: &Dab, g: f32, at: f32| {
        let k = (d.x - at) / g;
        (k - k.round()).abs() < 1e-3 && (d.y - (g * (50.0 / g).floor() + at)).abs() < 1e-3
    };
    // 30 px at 50 %: a 15 px grid, odd, so on its cells' middles (y 45.5); 20 px: 10, corners (y 50)
    let b = flat(0, &[("dot", 0.5)], FRESH_A, FRESH_B);
    for (across, g, at) in [(30.0, 15.0, 0.5), (20.0, 10.0, 0.0)] {
        let dabs = stroke_with(&b, across, &even(300.0, 1000.0), 1.0, [0.0; 2]);
        assert!(dabs.len() > 10 && dabs.iter().all(|d| on(d, g, at)), "{across}: {:?}", &dabs[..3]);
    }
    // anti-aliasing off, 30 px at 35 %: 10.5, whole pixels 10, even: corners
    let b = flat(0, &[("dot", 0.35)], FRESH_A & !1, FRESH_B);
    let dabs = stroke_with(&b, 30.0, &even(300.0, 1000.0), 1.0, [0.0; 2]);
    assert!(dabs.iter().all(|d| on(d, 10.0, 0.0)), "{:?}", &dabs[..3]);
}

#[test]
fn texture_moving_moves_each_dabs_texture_with_it() {
    let mut ibis = crate::format::Ibis::read(140100, chunk(0, "", &[], FRESH_A, FRESH_B)).unwrap();
    for (k, v) in [("start_thickness", 1.0), ("texture_moving", 0.5), ("texture_opacity", 1.0)] {
        assert!(ibis.set(k, v));
    }
    let texture = crate::brush::Mask::plain(2, 2, vec![0, 255, 255, 0]);
    let b = Rc::new(load(&crate::brush::data_of(&ibis, &[None, Some(texture), None])).unwrap());
    // a dab at (100, 50) on a 2000 x 1000 canvas (middle (1000, 500)): moved back by half its way
    // from the middle, (450, 225), the texture pinned half to the dab
    let dabs = stroke_with(&b, 30.0, &[(100.0, 0.0)], 1.0, [2000.0, 1000.0]);
    assert_eq!(dabs[0].texture_shift, [450.0, 225.0]);
    let mut out = Vec::new();
    dabs[0].write(&mut out);
    assert_eq!(out[52..60], [450.0_f32.to_le_bytes(), 225.0_f32.to_le_bytes()].concat());
    // not told the canvas: fixed to the canvas
    assert_eq!(stroke_with(&b, 30.0, &[(100.0, 0.0)], 1.0, [0.0; 2])[0].texture_shift, [0.0; 2]);
}

#[test]
fn particles_turn_by_their_angle_about_the_dabs_middle() {
    use std::f32::consts::{PI, TAU};
    let tap = |a: u32, set: &[(&str, f32)]| {
        let mut all = vec![("particle_density", 40.0), ("angle", 0.0)];
        all.extend_from_slice(set);
        stroke_with(&flat(0, &all, a, FRESH_B), 30.0, &[(100.0, 0.0)], 1.0, [0.0; 2])
    };
    // angle based on centre: each turned as it lies about (100, 50)
    for d in tap(FRESH_A | SCATTER | (1 << 17), &[]) {
        let off = (d.angle - (d.y - 50.0).atan2(d.x - 100.0)).rem_euclid(TAU);
        assert!(off.min(TAU - off) < 1e-3, "{d:?}");
    }
    // angle jitter 50 %: each its own turn within a quarter turn either way
    let turns: Vec<f32> = tap(FRESH_A | SCATTER, &[("jitter_angle", 0.5)]).iter().map(|d| d.angle).collect();
    assert!(turns.iter().all(|a| a.abs() <= PI / 2.0 + 1e-4));
    let spread = turns.iter().fold(f32::MIN, |m, &a| m.max(a)) - turns.iter().fold(f32::MAX, |m, &a| m.min(a));
    assert!(spread > 1.5, "{turns:?}");
}

#[test]
fn spacing_jitter_moves_dabs_along_the_path_and_keeps_the_step() {
    // 30 px at 22 %: a 6.6 px step; jitter 50 % moves each dab up to 3.3 px on or back, the same
    // number of dabs as without
    let path = even(600.0, 1000.0);
    let plain = stroke_with(&flat(0, &[], FRESH_A, FRESH_B), 30.0, &path, 1.0, [0.0; 2]);
    let moved = stroke_with(&flat(0, &[("jitter_spacing", 0.5)], FRESH_A, FRESH_B), 30.0, &path, 1.0, [0.0; 2]);
    assert_eq!(plain.len(), moved.len());
    let most = plain.iter().zip(&moved).map(|(a, b)| (a.x - b.x).abs()).fold(0.0, f32::max);
    assert!(most <= 3.3 + 1e-3 && most > 1.5, "most {most}");
    assert!(plain.iter().zip(&moved).all(|(a, b)| a.y == b.y));
}

#[test]
fn a_thin_dab_is_spaced_at_least_0_45_px_only_with_anti_aliasing_and_msaa() {
    use crate::engine::least_step;
    let (aa, msaa) = (1, 1 << 4);
    assert_eq!(least_step(aa | msaa, 47.0), 0.45);
    assert!(least_step(aa | msaa, 48.0) < 0.1 && least_step(aa, 10.0) < 0.1 && least_step(msaa, 10.0) < 0.1);
    // 20 px at 1 %: 0.2 px, raised to 0.45 with both on (the fresh copy), kept without MSAA
    let gap = |a: u32| {
        let dabs = stroke_with(&flat(0, &[("spacing", 0.01)], a, FRESH_B), 20.0, &even(40.0, 500.0), 1.0, [0.0; 2]);
        let mut gaps: Vec<f32> = dabs.windows(2).map(|w| w[1].x - w[0].x).collect();
        gaps.sort_by(f32::total_cmp);
        gaps[gaps.len() / 2]
    };
    assert!((gap(FRESH_A) - 0.45).abs() < 1e-3, "{}", gap(FRESH_A));
    assert!((gap(FRESH_A & !msaa) - 0.2).abs() < 1e-3, "{}", gap(FRESH_A & !msaa));
}

#[test]
fn without_anti_aliasing_a_double_brushs_shadow_moves_by_whole_pixels() {
    // 3.3 px at 30 degrees: (2.858, 1.65); anti-aliasing off rounds it to (3, 2)
    let set = [("shadow_distance", 3.3), ("shadow_angle", 30.0)];
    for (a, want) in [(FRESH_A & !1, (3.0, 2.0)), (FRESH_A, (3.3 * 0.866_025_4, 1.65))] {
        let dabs = stroke_with(&flat(2, &set, a | (1 << 24), FRESH_B), 30.0, &[(100.0, 0.0)], 1.0, [0.0; 2]);
        let shadow = dabs.iter().find(|d| d.flags & BEHIND != 0).unwrap();
        let body = dabs.iter().find(|d| d.flags & BEHIND == 0).unwrap();
        let (dx, dy) = (shadow.x - body.x, shadow.y - body.y);
        assert!((dx - want.0).abs() < 1e-4 && (dy - want.1).abs() < 1e-4, "{dx} {dy}");
    }
}

#[test]
fn a_pressure_curve_bends_along_the_circle_through_each_point_and_its_neighbours() {
    // (0, 0), (0.5, 0.5), (1, 0): a right angle at the middle, so its handles are level, together
    // 4/3 tan 22.5 deg x 1 = 0.55228 long, half each side: (0.22386, 0.5) and (0.77614, 0.5). The ends'
    // handles a third of the way in, (1/6, 1/6) and (5/6, 1/6). Half way along the first piece:
    // x = (3/6 + 3 x 0.22386 + 0.5) / 8 = 0.20895, y = (3/6 + 3 x 0.5 + 0.5) / 8 = 0.3125, a step's end
    // (a monotone cubic gave 0.260 there)
    let c = [(0.0, 0.0), (0.5, 0.5), (1.0, 0.0)];
    for (x, want) in [(0.208_95, 0.3125), (0.791_05, 0.3125), (0.5, 0.5)] {
        let got = crate::engine::curve_at(&c, x);
        assert!((got - want).abs() < 2e-4, "at {x}: {got}, not {want}");
    }
    // three in a line: the line itself
    let line = [(0.0, 0.0), (0.4, 0.4), (1.0, 1.0)];
    for k in 0..=10 {
        let x = k as f32 / 10.0;
        assert!((crate::engine::curve_at(&line, x) - x).abs() < 1e-5, "{x}");
    }
}

/// The pixels `dabs` lay on a `w` × `h` canvas with `b`'s own tips, as the app stamps them: the tip
/// its look hands over read between its pixels where a pixel's middle falls within the dab's square,
/// all or nothing past the dab's threshold, times its opacity; the strongest dab kept.
fn stamped(b: &Brush, dabs: &[Dab], w: usize, h: usize) -> Vec<f32> {
    let look = b.look();
    let tips: Vec<Mask> =
        crate::rec::fields(&look).filter(|(i, _)| *i == 1).map(|(_, v)| Mask::read(v).unwrap()).collect();
    let mut px = vec![0.0_f32; w * h];
    for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
        let tip = &tips[(d.tip as usize).min(tips.len() - 1)];
        let (tw, th) = (tip.width as usize, tip.height as usize);
        let at = |i: f32, j: f32| {
            let (i, j) = (i.clamp(0.0, tw as f32 - 1.0) as usize, j.clamp(0.0, th as f32 - 1.0) as usize);
            f32::from(tip.pixels[j * tw + i]) / 255.0
        };
        let (r, c, s) = (d.diameter / 2.0, d.angle.cos(), d.angle.sin());
        let most = r * std::f32::consts::SQRT_2;
        for y in (d.y - most - 1.0).max(0.0) as usize..((d.y + most + 2.0).max(0.0) as usize).min(h) {
            for x in (d.x - most - 1.0).max(0.0) as usize..((d.x + most + 2.0).max(0.0) as usize).min(w) {
                let (dx, dy) = (x as f32 + 0.5 - d.x, y as f32 + 0.5 - d.y);
                let (u, v) = ((dx * c + dy * s) / r, (-dx * s + dy * c) / (r * d.ratio.clamp(0.05, 1.0)));
                if u.abs() > 1.0 || v.abs() > 1.0 {
                    continue;
                }
                let (i, j) = ((u + 1.0) / 2.0 * tw as f32 - 0.5, (v + 1.0) / 2.0 * th as f32 - 0.5);
                let (i0, j0) = (i.floor(), j.floor());
                let (fi, fj) = (i - i0, j - j0);
                let mut cover = (at(i0, j0) * (1.0 - fi) + at(i0 + 1.0, j0) * fi) * (1.0 - fj)
                    + (at(i0, j0 + 1.0) * (1.0 - fi) + at(i0 + 1.0, j0 + 1.0) * fi) * fj;
                if d.threshold > 0.0 {
                    cover = if cover > 1.0 - d.threshold { 1.0 } else { 0.0 };
                }
                let p = &mut px[y * w + x];
                *p = p.max(cover * d.opacity);
            }
        }
    }
    px
}

/// A pen whose pattern is one white pixel, as a user shared one (its numbers here are our own): no
/// anti-aliasing, the least spacing, its ends 40 % thick, its size pressed. It comes in as a picture of
/// its code does, named `digest` for its pattern.
fn shared_pen(digest: [u8; 16], set: &[(&str, f32)], more: u32) -> Rc<Brush> {
    let a = (FRESH_A & !crate::format::switch::ANTI_ALIASING & !crate::format::switch::THIN_SPACING) | more;
    let mut ibis = crate::format::Ibis::read(140100, naming(chunk(0, "Corners", &[], a, FRESH_B), digest)).unwrap();
    let own = [("spacing", 0.01), ("start_thickness", 0.4), ("end_thickness", 0.4)];
    for &(k, v) in own.iter().chain(set) {
        assert!(ibis.set(k, v), "{k}");
    }
    let (w, h, px) = crate::brush::tests::picture_of(&[&crate::brush::tests::code_of(&ibis.data)], 3);
    let made = crate::brush::import("pen.png", &crate::brush::tests::grey_png(w, h, &px));
    let (_, record) = crate::rec::fields(&made).next().expect("its code read");
    let data = crate::rec::fields(record).find(|(i, _)| *i == 2).unwrap().1;
    Rc::new(load(data).unwrap().with_built_in())
}

/// The inked box of a picture (left, top, width, height) and how many of its pixels are inked.
fn ink(px: &[f32], w: usize) -> (usize, usize, usize, usize, usize) {
    let on: Vec<(usize, usize)> = (0..px.len()).filter(|&i| px[i] > 0.5).map(|i| (i % w, i / w)).collect();
    let (x0, x1) = (on.iter().map(|p| p.0).min().unwrap(), on.iter().map(|p| p.0).max().unwrap());
    let (y0, y1) = (on.iter().map(|p| p.1).min().unwrap(), on.iter().map(|p| p.1).max().unwrap());
    (x0, y0, x1 - x0 + 1, y1 - y0 + 1, on.len())
}

/// A brush whose pattern is one white pixel stamps that pixel stretched over the dab: a tap is an
/// upright square as wide as the brush is thick, every pixel of it inked to its corners (the app's
/// own drawing of such a pen: 23 x 23 px, all 529 inked), where a pen naming its round, or a picture
/// its maker drew, which a code can't bring, lays a round.
#[test]
fn a_pattern_of_one_white_pixel_stamps_an_upright_square() {
    let tap = |b: &Rc<Brush>, size: f32| ink(&stamped(b, &drawn(b, size, &[(50.3, 50.6)]), 100, 100), 100);
    for size in [14.0, 23.0, 40.0] {
        let t = size as usize;
        let (_, _, wide, tall, inked) = tap(&shared_pen(NO_PICTURE, &[], 0), size);
        println!("{size} px square tap: {wide} x {tall}, {inked} inked");
        assert_eq!((wide, tall, inked), (t, t, t * t), "{size} px: filled to its corners");
        for (what, digest) in [("the pen's round", PEN), ("its maker's own", [0x5a; 16])] {
            let (_, _, wide, tall, inked) = tap(&shared_pen(digest, &[], 0), size);
            let share = inked as f32 / (wide * tall) as f32;
            println!("{size} px, {what}: {wide} x {tall}, {share:.2} of its box inked");
            assert!((share - std::f32::consts::FRAC_PI_4).abs() < 0.06, "{what}: a round: {share}");
        }
    }
    // squeezed by its aspect, an upright rectangle (a shared thin rectangle pen's kind)
    let (_, _, wide, tall, inked) = tap(&shared_pen(NO_PICTURE, &[("aspect", -0.6)], 0), 30.0);
    assert!(tall == 30 && (12..=14).contains(&wide) && inked == wide * tall, "{wide} x {tall}, {inked}");
    // with anti-aliasing, square too, its rim smoothed at most over a pixel
    let smooth = shared_pen(NO_PICTURE, &[], crate::format::switch::ANTI_ALIASING);
    let (_, _, wide, tall, inked) = tap(&smooth, 24.0);
    assert!((23..=25).contains(&wide) && (23..=25).contains(&tall) && inked == wide * tall, "{wide} x {tall}");
}

/// Drawn along an S, the upright square makes the stroke's thickness: straight across or down it is
/// as thick as the brush, on a slant up to the square's diagonal (1.41 times), its edges straight
/// and its end cut square: the outermost column of ink at least as tall as the last dab is wide.
/// (In the app's own drawing of such a pen: 23 px across and down, 46 px of a row on a 45 degree
/// slant.)
#[test]
fn a_square_tip_sweeps_a_stroke_thicker_on_a_slant_with_square_ends() {
    // along y 40, down x 200, back on a 45 degree slant, along y 220: 10 px a sample
    let corners: [(f32, f32); 5] = [(60.0, 40.5), (200.5, 40.5), (200.5, 140.5), (120.5, 220.5), (260.5, 220.5)];
    let mut points = vec![corners[0]];
    for w in corners.windows(2) {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let n = (dx * dx + dy * dy).sqrt().div_euclid(10.0).max(1.0) as usize;
        points.extend((1..=n).map(|k| (w[0].0 + dx * k as f32 / n as f32, w[0].1 + dy * k as f32 / n as f32)));
    }
    let measure = |b: &Rc<Brush>| {
        let px = stamped(b, &drawn(b, 23.0, &points), 320, 270);
        let on = |x: usize, y: usize| usize::from(px[y * 320 + x] > 0.5);
        let across = (0..100).map(|y| on(130, y)).sum::<usize>();
        let down = (100..320).map(|x| on(x, 90)).sum::<usize>();
        let slant = (60..320).map(|x| on(x, 180)).sum::<usize>();
        // the last column inked past the lower leg's end
        let last = (0..320).rev().find(|&x| (200..270).any(|y| on(x, y) > 0)).unwrap();
        let end = (200..270).map(|y| on(last, y)).sum::<usize>();
        (across, down, slant, end)
    };
    let square = measure(&shared_pen(NO_PICTURE, &[], 0));
    let round = measure(&shared_pen(PEN, &[], 0));
    println!("across, down, a row of the slant, the end's last column: square {square:?}, round {round:?}");
    assert_eq!((square.0, square.1), (23, 23), "as thick as the brush, straight across and down");
    assert!((45..=47).contains(&square.2), "a row of the slant twice the brush: {}", square.2);
    assert!(square.3 >= 9, "the end at least as tall as its last dab (40 % of 23) is wide: {}", square.3);
    assert!(round.2 <= 35 && round.3 <= 5, "a round: the slant 1.41 times, its end to a point: {round:?}");
}

/// A tap lays one dab as thick as the brush is pressed, whatever its start and end are set to (the
/// app's own drawings show a tap as big as its pen's strokes are thick): for one sample, for a pen
/// resting or wobbling within a tenth of the brush, at the hardest it was pressed. A stroke that goes
/// on from there still starts and ends thin.
#[test]
fn a_tap_is_as_thick_as_the_brush_whatever_its_ends() {
    let lay = |b: &Rc<Brush>, samples: &[(f32, f32, f64)]| {
        let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter: 60.0, seed: 7, ..Begin::default() });
        for &(x, pressure, ms) in samples {
            s.add(&[Sample { x, y: 50.0, pressure, ms }]);
        }
        s.finish();
        std::mem::take(&mut s.out)
    };
    for (start, end) in [(0.0, 0.0), (0.4, 0.4), (1.0, 1.0), (2.0, 2.0)] {
        let b =
            shared_pen(NO_PICTURE, &[("start_thickness", start), ("end_thickness", end), ("start_opacity", 0.01)], 0);
        let widest = |dabs: &[Dab]| dabs.iter().map(|d| d.diameter).fold(0.0, f32::max);
        let once = lay(&b, &[(50.0, 1.0, 0.0)]);
        assert_eq!((once.len(), once[0].diameter, once[0].opacity), (1, 60.0, 1.0), "ends {start}: one whole dab");
        let resting = lay(&b, &[(50.0, 0.1, 0.0), (50.0, 0.5, 30.0), (50.0, 0.2, 60.0), (50.0, 0.0, 90.0)]);
        assert!((widest(&resting) - 30.0).abs() < 1e-3, "pressed half at most: {}", widest(&resting));
        let wobble = lay(&b, &[(50.0, 1.0, 0.0), (54.0, 1.0, 16.0), (52.0, 1.0, 40.0)]);
        assert!((widest(&wobble) - 60.0).abs() < 1e-3, "ends {start}: {}", widest(&wobble));
        let stroke = lay(&b, &[(50.0, 1.0, 0.0), (70.0, 1.0, 16.0), (90.0, 1.0, 32.0), (110.0, 1.0, 300.0)]);
        let (first, last) = (stroke[0].diameter, stroke.last().unwrap().diameter);
        for (got, want) in [(first, start), (last, end)] {
            // (the last dab laid can be a millisecond short of the lift: a few hundredths thicker)
            assert!((got - (60.0 * want).max(1.0)).abs() < 2.0, "a stroke's ends stay {want}: {got}");
        }
    }
}

/// However fast a stroke goes, its dabs overlap: 1 % spacing steps a hundredth of each dab, also at a
/// stroke's thin ends, so dots apart from each other are taps, never a stroke's.
#[test]
fn a_fast_stroke_leaves_no_gaps() {
    let b = shared_pen(NO_PICTURE, &[], 0);
    for size in [14.0, 129.0] {
        let points: Vec<(f32, f32)> = (0..=12).map(|k| (100.0 + 130.0 * k as f32, 50.0)).collect();
        let dabs = drawn(&b, size, &points);
        let widest = dabs.windows(2).map(|w| (w[1].x - w[0].x) / w[0].diameter).fold(0.0, f32::max);
        println!("{size} px at 7800 px/s: {} dabs, at most {widest:.3} of a dab apart", dabs.len());
        assert!(widest < 0.25, "{widest}");
    }
}

/// A pixel brush users share (its numbers here in a code of our own): Dot 81 %, anti-aliasing on, its
/// tip a picture its maker drew, which a code can't bring. Its dabs sit on the Dot grid (the size
/// times 0.81 apart), so a slanted stroke steps by whole cells. With no picture its tip is the soft
/// round that stands in for one; with a square attached in the studio, as the person can, every
/// pixel it lays is whole or clear and the stroke is exactly the square blocks on the grid: the hard
/// pixel look the brush has in its own app.
#[test]
fn a_dot_brush_steps_on_its_grid_and_with_a_square_attached_lays_hard_blocks() {
    let mut ibis =
        crate::format::Ibis::read(140100, naming(chunk(0, "Pixel", &[], FRESH_A, FRESH_B), [0x5a; 16])).unwrap();
    let own = [
        ("spacing", 0.01),
        ("dot", 0.81),
        ("aspect", 0.01),
        ("pressure_thickness", 0.36),
        ("pressure_opacity", -0.63),
        ("start_thickness", 1.0),
        ("end_thickness", 1.0),
    ];
    for (k, v) in own {
        assert!(ibis.set(k, v), "{k}");
    }
    let points: Vec<(f32, f32)> = (0..=40).map(|k| (20.0 + 4.0 * k as f32, 20.0 + 2.0 * k as f32)).collect();
    let square = Mask::plain(8, 8, vec![255; 64]);
    let drawn_with = |tip: Option<Mask>| {
        let b = Rc::new(load(&crate::brush::data_of(&ibis, &[tip, None, None])).unwrap().with_built_in());
        let dabs = drawn(&b, 10.0, &points);
        let px = stamped(&b, &dabs, 200, 120);
        (dabs, px)
    };
    let (dabs, round) = drawn_with(None);
    let (blocks_dabs, blocks) = drawn_with(Some(square));
    let grid = 10.0 * 0.81;
    let on_grid = |v: f32| ((v / grid) - (v / grid).round()).abs() < 1e-3;
    assert!(dabs.len() > 10 && dabs.iter().all(|d| on_grid(d.x) && on_grid(d.y)), "on the Dot grid, 8.1 px");
    let cells: std::collections::BTreeSet<(i32, i32)> =
        dabs.iter().map(|d| ((d.x / grid).round() as i32, (d.y / grid).round() as i32)).collect();
    // the square blocks themselves, worked out from where the dabs sit: a pixel whose middle lies in
    // any dab's 10 px square
    let want: Vec<f32> = (0..200 * 120)
        .map(|i| {
            let (x, y) = ((i % 200) as f32 + 0.5, (i / 200) as f32 + 0.5);
            let inside = blocks_dabs.iter().any(|d| {
                (x - d.x).abs() <= d.diameter / 2.0 && (y - d.y).abs() <= d.diameter / 2.0 * d.ratio.clamp(0.05, 1.0)
            });
            if inside { 1.0 } else { 0.0 }
        })
        .collect();
    let soft = |px: &[f32]| px.iter().filter(|&&v| v > 0.02 && v < 0.98).count();
    let differ = blocks.iter().zip(&want).filter(|(a, b)| (*a - *b).abs() > 0.02).count();
    println!(
        "{} dabs in {} grid cells; with a square: {} soft pixels, {differ} off the blocks; the round stand-in: {} soft",
        dabs.len(),
        cells.len(),
        soft(&blocks),
        soft(&round)
    );
    assert!(cells.len() >= 15, "a slant steps through the grid's cells: {}", cells.len());
    assert_eq!((soft(&blocks), differ), (0, 0), "hard square blocks on the grid");
    assert!(soft(&round) > 50, "without its picture: the soft round stand-in");
}

/// However fast a pen at the least spacing is flicked (1 % of its width counted as at least 3 px,
/// its width falling with speed and a light pen), one call lays at most [`MOST_DABS_A_CALL`] dabs, its
/// steps widened to fit; a person once had the plugin switched off as stuck mid-stroke on a phone,
/// each call laying thousands. Up to 40,000 canvas px a second the dabs still overlap; flicked faster
/// (1,700 px between samples) a 1 px pen dots. Drawn as a hand draws, the steps are the brush's own.
#[test]
fn one_call_lays_at_most_its_share_of_dabs_however_fast_and_a_hands_stroke_keeps_its_steps() {
    use crate::engine::MOST_DABS_A_CALL;
    let set = [("spacing", 0.01), ("speed_thickness", -0.7), ("start_thickness", 1.0), ("end_thickness", 1.0)];
    let thin = FRESH_A & !crate::format::switch::ANTI_ALIASING;
    let b = brush(0, &set, thin, FRESH_B);
    // 4 samples a call, a sample every 1/120 s, a light pen
    let calls = |speed: f32| {
        let mut s = Stroke::new(Rc::clone(&b), Begin { colour: [0.0; 3], diameter: 36.0, seed: 7, ..Begin::default() });
        let mut laid = Vec::new();
        for call in 0..12 {
            let samples: Vec<Sample> = (0..4)
                .map(|k| {
                    let t = (call * 4 + k) as f32 / 120.0;
                    Sample { x: 100.0 + speed * t, y: 50.0, pressure: 0.35, ms: f64::from(t) * 1000.0 }
                })
                .collect();
            s.add(&samples);
            laid.push(std::mem::take(&mut s.out));
        }
        s.finish();
        laid.push(std::mem::take(&mut s.out));
        laid
    };
    for speed in [8000.0_f32, 40_000.0, 200_000.0] {
        let laid = calls(speed);
        let most = laid.iter().map(Vec::len).max().unwrap();
        let all: Vec<Dab> = laid.concat();
        let apart = all.windows(2).map(|w| (w[1].x - w[0].x).abs() / w[0].diameter.max(1.0)).fold(0.0, f32::max);
        println!("{speed} px/s: {} dabs, at most {most} in a call, at most {apart:.3} of a dab apart", all.len());
        assert!(most as f32 <= MOST_DABS_A_CALL + 2.0, "{speed}: {most} in a call");
        assert!(apart < 1.0 || speed > 40_000.0, "{speed}: still overlapping, {apart:.3} of a dab apart");
    }
    // as a hand draws: every step the brush's own (1 % of the dab, counted as 3 px at least; with
    // anti-aliasing and MSAA on and under 48 px, at least 0.45 px)
    let b = brush(0, &set, FRESH_A, FRESH_B);
    let mut s = Stroke::new(Rc::clone(&b), Begin { colour: [0.0; 3], diameter: 36.0, seed: 7, ..Begin::default() });
    for call in 0..10 {
        let samples: Vec<Sample> = (0..4)
            .map(|k| {
                let t = (call * 4 + k) as f32 / 120.0;
                Sample { x: 100.0 + 1000.0 * t, y: 50.0, pressure: 1.0, ms: f64::from(t) * 1000.0 }
            })
            .collect();
        s.add(&samples);
    }
    let dabs = std::mem::take(&mut s.out);
    assert!(dabs.len() > 100);
    for w in dabs.windows(2) {
        let d = w[0].diameter;
        let want = (0.01 * d.clamp(3.0, 30.0)).max(if d < 48.0 { 0.45 } else { 0.05 });
        assert!(
            ((w[1].x - w[0].x) - want).abs() < 1e-3,
            "a step of {} for {d} px, the brush's {want}",
            w[1].x - w[0].x
        );
    }
}

/// A steady stroke of `b`, 30 px across, at `speed` dp a second on the screen for 0.3 s, `rate`
/// samples a second, on a canvas whose pixels span `seen_at` dp: its dabs from 0.1 s to 0.2 s, how
/// thick (a share of 30 px) and how opaque they are on average (both 0 where it laid none).
fn on_screen(b: &Rc<Brush>, speed: f32, rate: f32, begin: Begin, seen_at: f32) -> [f32; 2] {
    let mut s = Stroke::new(Rc::clone(b), Begin { diameter: 30.0, seed: 7, ..begin });
    let across = speed / seen_at;
    let samples: Vec<Sample> = (0..=(rate * 0.3) as usize)
        .map(|k| k as f32 / rate)
        .map(|t| Sample { x: 100.0 + across * t, y: 50.0, pressure: 1.0, ms: f64::from(t) * 1000.0 })
        .collect();
    let mut dabs = Vec::new();
    for batch in samples.chunks(4) {
        s.add(batch);
        dabs.append(&mut s.out);
    }
    s.finish();
    dabs.append(&mut s.out);
    let middle = 100.0 + across * 0.1..100.0 + across * 0.2;
    let laid: Vec<&Dab> = dabs.iter().filter(|d| middle.contains(&d.x)).collect();
    let mean = |of: fn(&Dab) -> f32| laid.iter().map(|d| of(d)).sum::<f32>() / laid.len().max(1) as f32;
    [mean(|d| d.diameter) / 30.0, mean(|d| d.opacity)]
}

/// The hand's speed on the screen thins (-50 %) and fades (-100 %) a stroke as [`speed_factor`]
/// says, whatever the zoom: canvas pixels spanning 0.125 to 2 dp, 60 to 240 samples a second. Taken
/// as 0.3125 dp at every zoom, a stroke at 2 dp a pixel hardly thinned at 4000 dp a second, and one
/// at 0.125 was thin and faint at 1500.
#[test]
fn speed_is_the_hands_on_the_screen_at_any_zoom() {
    let ends = [("start_thickness", 1.0), ("end_thickness", 1.0)];
    let thins = pen(&[ends[0], ends[1], ("speed_thickness", -0.5)]);
    let fades = pen(&[ends[0], ends[1], ("speed_opacity", -1.0)]);
    let mut worst = 0.0_f32;
    for speed in [300.0, 1500.0, 2500.0, 4000.0] {
        let want = [speed_factor(-0.5, speed, true), speed_factor(-1.0, speed, false)];
        for rate in [60.0, 120.0, 240.0] {
            let got = [0.125, 0.3125, 0.5, 2.0].map(|seen_at| {
                let begin = Begin { seen_at, ..Begin::default() };
                [on_screen(&thins, speed, rate, begin, seen_at)[0], on_screen(&fades, speed, rate, begin, seen_at)[1]]
            });
            println!(
                "{speed} dp/s at {rate}/s: thickness, opacity {got:.3?} at 0.125, 0.3125, 0.5, 2 (its rule {want:.3?})"
            );
            for g in got {
                worst = worst.max((g[0] - want[0]).abs()).max((g[1] - want[1]).abs());
            }
        }
    }
    assert!(worst < 0.01, "off its rule by {worst}");
}

/// A quick zigzag (three legs in 0.2 s each, the hand still at its turns; the middle one 233 dp long,
/// 1830 dp a second at its quickest) through the engine on the hand's own samples: at the middle
/// leg's middle it thins and fades as [`speed_factor`] says at that speed, at 240 and 60 samples a
/// second.
#[test]
fn a_quick_zigzag_thins_and_fades_at_a_leg_s_middle_as_its_speed_says() {
    let ends = [("start_thickness", 1.0), ("end_thickness", 1.0)];
    let b = pen(&[ends[0], ends[1], ("speed_thickness", -0.5), ("speed_opacity", -1.0)]);
    let corners = [(40.0_f32, 40.0_f32), (252.0, 252.0), (120.0, 60.0), (332.0, 272.0)];
    let quickest = (corners[2].0 - corners[1].0).hypot(corners[2].1 - corners[1].1) * std::f32::consts::PI / 0.4;
    let want = [speed_factor(-0.5, quickest, true), speed_factor(-1.0, quickest, false)];
    let seen_at = 0.5;
    for rate in [240.0_f32, 60.0] {
        let mut s = Stroke::new(Rc::clone(&b), Begin { diameter: 30.0, seed: 7, seen_at, ..Begin::default() });
        let per_leg = (rate * 0.2) as usize;
        let samples: Vec<Sample> = (0..=3 * per_leg)
            .map(|n| {
                let leg = (n / per_leg).min(2);
                let along = (1.0 - (std::f32::consts::PI * (n - leg * per_leg) as f32 / per_leg as f32).cos()) / 2.0;
                let (a, c) = (corners[leg], corners[leg + 1]);
                Sample {
                    x: (a.0 + (c.0 - a.0) * along) / seen_at,
                    y: (a.1 + (c.1 - a.1) * along) / seen_at,
                    pressure: 1.0,
                    ms: n as f64 * 1000.0 / f64::from(rate),
                }
            })
            .collect();
        let mut dabs = Vec::new();
        for batch in samples.chunks(4) {
            s.add(batch);
            dabs.append(&mut s.out);
        }
        s.finish();
        dabs.append(&mut s.out);
        let away = |d: &Dab, x: f32, y: f32| (d.x * seen_at - x).hypot(d.y * seen_at - y);
        let near = |x: f32, y: f32| {
            let dab = dabs.iter().min_by(|p, q| away(p, x, y).total_cmp(&away(q, x, y)));
            dab.map_or([0.0; 2], |d| [d.diameter / 30.0, d.opacity])
        };
        let (turn, quick) = (near(252.0, 252.0), near(186.0, 156.0));
        println!("zigzag at {rate}/s: a turn {turn:.3?}, a leg's middle {quick:.3?} (its rule {want:.3?})");
        assert!((quick[0] - want[0]).abs() < 0.1 && (quick[1] - want[1]).abs() < 0.1, "at {rate}/s: {quick:?}");
    }
}

/// The app tells how many dp a canvas pixel spans in field 13 of a stroke's start; told nothing (an
/// app older than that) or nonsense, it is taken as before.
#[test]
fn a_stroke_s_start_says_how_large_the_canvas_shows() {
    let b = pen(&[]);
    crate::with(|s| s.brushes.push((9, Rc::clone(&b))));
    let begun = |told: Option<f32>| {
        let mut r = crate::rec::Record::default();
        r.field(1, &9_u64.to_le_bytes()).real(4, 30.0);
        if let Some(v) = told {
            r.real(13, v);
        }
        let record = r.bytes();
        let len = record.len() as i32;
        crate::with(|s| s.input = record);
        let number = crate::craft_brush_begin(len);
        assert!(number >= 0);
        crate::with(|s| s.strokes.iter().find(|(n, _)| *n == number).unwrap().1.begin.seen_at)
    };
    assert_eq!([0.125, 0.5, 2.0].map(|v| begun(Some(v))), [0.125, 0.5, 2.0]);
    assert_eq!([None, Some(0.0), Some(-1.0), Some(f32::NAN), Some(f32::INFINITY)].map(begun), [VIEW_SCALE; 5]);
}
