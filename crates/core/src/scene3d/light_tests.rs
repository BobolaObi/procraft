//! How a model is lit: by its environment, as bright and tinted as each is meant to be, and by
//! its lights, both staying with the camera.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use procraft_engine::environment::{irradiance, read_hdr};
use procraft_gpu::Orbit;

use super::package::tests::{Folder, frame, look_from, shown};
use super::{ModelFile, ModelLight};
use crate::CanvasSession;
use crate::project::png_of;

const SIDE: u32 = 240;

/// How bright the light is that each environment casts on white paper facing the cube's corners
/// between them: +x +y +z, +x +y -z, +x -y +z, +x -y -z, then the same with -x.
const CORNERS: [[f32; 8]; 11] = [
    [0.57, 0.57, 0.45, 0.47, 0.71, 0.55, 0.59, 0.45],
    [0.46, 0.49, 0.22, 0.24, 0.41, 0.39, 0.18, 0.15],
    [0.41, 0.40, 0.25, 0.23, 0.36, 0.33, 0.22, 0.19],
    [0.58, 0.48, 0.34, 0.33, 0.41, 0.35, 0.30, 0.34],
    [0.31, 0.33, 0.19, 0.19, 0.31, 0.38, 0.18, 0.23],
    [0.36, 0.38, 0.20, 0.21, 0.36, 0.41, 0.18, 0.22],
    [0.29, 0.24, 0.36, 0.30, 0.27, 0.24, 0.35, 0.31],
    [0.04, 0.03, 0.07, 0.05, 0.07, 0.06, 0.10, 0.08],
    [0.49, 0.48, 0.24, 0.23, 0.54, 0.49, 0.25, 0.20],
    [0.24, 0.23, 0.17, 0.16, 0.17, 0.18, 0.11, 0.12],
    [0.23, 0.25, 0.12, 0.13, 0.18, 0.20, 0.10, 0.10],
];

/// What each environment casts on white paper facing the model's right, left, up, down, the
/// viewer and away (linear RGB): `tools/env/make_env.py` makes the pictures so, each channel on the
/// whole and how bright they are each way.
const CASTS: [(&str, [[f32; 3]; 6]); 11] = [
    (
        "studio",
        [
            [0.43, 0.43, 0.43],
            [0.54, 0.54, 0.54],
            [0.64, 0.64, 0.64],
            [0.45, 0.45, 0.45],
            [0.66, 0.66, 0.66],
            [0.54, 0.54, 0.54],
        ],
    ),
    (
        "sunrise",
        [
            [0.44, 0.37, 0.43],
            [0.30, 0.24, 0.34],
            [0.46, 0.42, 0.61],
            [0.10, 0.07, 0.08],
            [0.30, 0.27, 0.40],
            [0.32, 0.28, 0.35],
        ],
    ),
    (
        "beach",
        [
            [0.43, 0.36, 0.35],
            [0.31, 0.27, 0.31],
            [0.36, 0.35, 0.46],
            [0.17, 0.11, 0.10],
            [0.33, 0.29, 0.33],
            [0.31, 0.24, 0.26],
        ],
    ),
    (
        "coast",
        [
            [0.50, 0.42, 0.41],
            [0.36, 0.28, 0.24],
            [0.54, 0.54, 0.61],
            [0.39, 0.33, 0.31],
            [0.45, 0.35, 0.31],
            [0.42, 0.29, 0.23],
        ],
    ),
    (
        "mountain",
        [
            [0.21, 0.23, 0.32],
            [0.25, 0.27, 0.35],
            [0.15, 0.31, 0.54],
            [0.15, 0.08, 0.07],
            [0.24, 0.24, 0.33],
            [0.31, 0.31, 0.38],
        ],
    ),
    (
        "city",
        [
            [0.20, 0.27, 0.42],
            [0.22, 0.28, 0.41],
            [0.25, 0.36, 0.63],
            [0.08, 0.10, 0.15],
            [0.20, 0.25, 0.39],
            [0.25, 0.31, 0.44],
        ],
    ),
    (
        "industrial",
        [
            [0.37, 0.34, 0.28],
            [0.29, 0.31, 0.35],
            [0.19, 0.18, 0.17],
            [0.32, 0.31, 0.27],
            [0.31, 0.34, 0.39],
            [0.31, 0.27, 0.21],
        ],
    ),
    (
        "auditorium",
        [
            [0.09, 0.03, 0.08],
            [0.24, 0.02, 0.06],
            [0.02, 0.00, 0.01],
            [0.11, 0.02, 0.04],
            [0.19, 0.02, 0.04],
            [0.08, 0.03, 0.07],
        ],
    ),
    (
        "daytime",
        [
            [0.28, 0.32, 0.37],
            [0.29, 0.33, 0.43],
            [0.53, 0.60, 0.78],
            [0.13, 0.16, 0.23],
            [0.36, 0.39, 0.45],
            [0.29, 0.33, 0.43],
        ],
    ),
    (
        "nightlife",
        [
            [0.32, 0.21, 0.20],
            [0.17, 0.12, 0.17],
            [0.08, 0.15, 0.41],
            [0.19, 0.09, 0.02],
            [0.19, 0.12, 0.19],
            [0.20, 0.14, 0.15],
        ],
    ),
    (
        "portside",
        [
            [0.17, 0.18, 0.28],
            [0.08, 0.13, 0.23],
            [0.09, 0.20, 0.43],
            [0.07, 0.06, 0.07],
            [0.11, 0.12, 0.21],
            [0.12, 0.16, 0.26],
        ],
    ),
];

fn environments() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../android/app/src/main/assets/environments")
}

fn environment(folder: &Path, name: &str) -> Vec<u8> {
    std::fs::read(folder.join(format!("{name}.hdr"))).unwrap()
}

/// Balls of radius 1, 2.4 apart: a matte 18 % grey one, a matte white one and a metal one; or of
/// them the white one alone.
fn balls(white_alone: bool) -> Arc<CanvasSession> {
    let (rows, columns) = (48usize, 96usize);
    let mut obj = "mtllib balls.mtl\n".to_owned();
    let which = if white_alone { vec!["white"] } else { vec!["grey", "white", "metal"] };
    for (ball, name) in which.iter().enumerate() {
        let middle = (ball as f32 - (which.len() - 1) as f32 / 2.0) * 2.4;
        writeln!(obj, "o {name}\nusemtl {name}").unwrap();
        for row in 0..=rows {
            for column in 0..=columns {
                let (v, u) = (row as f32 / rows as f32, column as f32 / columns as f32);
                let (down, round) = (v * std::f32::consts::PI, u * std::f32::consts::TAU);
                let n = [down.sin() * round.sin(), down.cos(), down.sin() * round.cos()];
                writeln!(obj, "v {} {} {}\nvt {u} {}", middle + n[0], n[1], n[2], 1.0 - v).unwrap();
                writeln!(obj, "vn {} {} {}", n[0], n[1], n[2]).unwrap();
            }
        }
        let at = |row: usize, column: usize| 1 + ball * (rows + 1) * (columns + 1) + row * (columns + 1) + column;
        for row in 0..rows {
            for column in 0..columns {
                let corners = [at(row, column), at(row + 1, column), at(row + 1, column + 1), at(row, column + 1)];
                let [a, b, c, d] = corners.map(|i| format!("{i}/{i}/{i}"));
                writeln!(obj, "f {a} {b} {c}\nf {a} {c} {d}").unwrap();
            }
        }
    }
    let grey = 0.18f32.powf(1.0 / 2.2);
    let mtl = format!(
        "newmtl grey\nKd {grey} {grey} {grey}\nPr 1\nPm 0\nnewmtl white\nKd 1 1 1\nPr 1\nPm 0\n\
         newmtl metal\nKd 0.95 0.95 0.95\nPr 0.2\nPm 1\n"
    );
    let files = vec![ModelFile { name: "balls.mtl".into(), bytes: mtl.into_bytes() }];
    CanvasSession::open_model(obj.into_bytes(), "balls.obj".into(), files, "Balls".into(), 64).unwrap()
}

/// The mean colour of the 5 pixels square about (`x`, `y`) of a picture `side` wide.
fn colour(px: &[u8], side: usize, x: usize, y: usize) -> [f32; 3] {
    let mut sum = [0.0f32; 3];
    for (dx, dy) in (0..25).map(|i| (i % 5, i / 5)) {
        for (s, v) in sum.iter_mut().zip(&px[((y + dy - 2) * side + x + dx - 2) * 4..]) {
            *s += f32::from(*v) / 25.0;
        }
    }
    sum
}

fn turned(s: &CanvasSession, yaw: f32, pitch: f32) {
    let framing = Orbit::framing(&s.shared.lock().scene.as_ref().unwrap().mesh);
    look_from(s, Orbit { rotation: Orbit::rotation_of(yaw, pitch), ..framing });
}

/// Pixels of the ball in the middle (well inside its outline) that differ by more than `by`.
fn differing(a: &[u8], b: &[u8], by: u8) -> usize {
    let side = SIDE as usize;
    let inside = |i: usize| {
        let (x, y) = ((i % side) as f32 - side as f32 / 2.0, (i / side) as f32 - side as f32 / 2.0);
        (x * x + y * y).sqrt() < side as f32 * 0.2
    };
    let differ = |(p, q): (&[u8; 4], &[u8; 4])| p.iter().zip(q).any(|(p, q)| p.abs_diff(*q) > by);
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .enumerate()
        .filter(|(i, pq)| inside(*i) && differ(*pq))
        .count()
}

#[test]
fn each_environment_casts_the_light_it_is_meant_to() {
    let axes =
        [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    let corners = [0, 1, 2, 3, 4, 5, 6, 7].map(|i: u8| {
        let side = |bit: u8| if i & bit == 0 { 1.0 } else { -1.0 } / 3f32.sqrt();
        [side(4), side(2), side(1)]
    });
    let bright = |v: [f32; 3]| v.iter().sum::<f32>() / 3.0;
    for ((name, casts), between) in CASTS.into_iter().zip(CORNERS) {
        let sh = read_hdr(&environment(&environments(), name)).unwrap().irradiance_sh();
        let got = axes.map(|axis| irradiance(&sh, axis));
        let whole = |all: [[f32; 3]; 6]| [0, 1, 2].map(|c| all.iter().map(|v| v[c]).sum::<f32>() / 6.0);
        let (mean, want) = (whole(got), whole(casts));
        assert!(mean.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.02), "{name}: {mean:?} for {want:?}");
        // (some have less to give one way than their preset's)
        let far = if matches!(name, "daytime" | "auditorium") { 0.06 } else { 0.025 };
        let ways = axes.iter().chain(&corners).zip(casts.map(bright).into_iter().chain(between));
        for (way, want) in ways {
            let got = bright(irradiance(&sh, *way));
            assert!((got - want).abs() < far, "{name} {way:?}: {got} for {want}");
        }
    }
}

#[test]
fn white_paper_shows_as_bright_as_its_environment_says() {
    let s = balls(true);
    if !shown(&s, SIDE) {
        return;
    }
    s.set_model_lights(Vec::new());
    s.set_model_environment_shown(false);
    turned(&s, 0.0, 0.0);
    let middle = SIDE as usize / 2;
    for (name, _) in CASTS {
        let hdr = environment(&environments(), name);
        let cast = irradiance(&read_hdr(&hdr).unwrap().irradiance_sh(), [0.0, 0.0, 1.0]);
        assert!(s.set_model_environment(name.into(), hdr));
        s.set_model_exposure(1.0);
        let got = colour(&frame(&s, SIDE), SIDE as usize, middle, middle);
        for (got, light) in got.iter().zip(cast) {
            let want = light.powf(1.0 / 2.2) * 255.0;
            assert!((got - want).abs() < 6.0, "{name}: {got} for {want}");
        }
        // twice the exposure is twice the light, and none is black
        s.set_model_exposure(2.0);
        let twice = colour(&frame(&s, SIDE), SIDE as usize, middle, middle);
        for (once, twice) in got.iter().zip(twice).filter(|(_, twice)| *twice < 250.0) {
            assert!((once * 2.0f32.powf(1.0 / 2.2) - twice).abs() < 3.0, "{name}: {once} then {twice}");
        }
        s.set_model_exposure(0.0);
        assert_eq!(colour(&frame(&s, SIDE), SIDE as usize, middle, middle), [0.0; 3]);
    }
}

#[test]
fn the_light_stays_with_the_camera_as_a_model_turns() {
    let s = balls(true);
    if !shown(&s, SIDE) {
        return;
    }
    assert!(s.set_model_environment("city".into(), environment(&environments(), "city")));
    s.set_model_environment_shown(false);
    turned(&s, 0.0, 0.0);
    let front = frame(&s, SIDE);
    // lit from above, so not the same all over
    let (side, middle) = (SIDE as usize, SIDE as usize / 2);
    assert!(colour(&front, side, middle, middle - 40)[2] > colour(&front, side, middle, middle + 40)[2] + 20.0);
    for (yaw, pitch) in [(1.2, 0.3), (3.0, -0.6)] {
        turned(&s, yaw, pitch);
        assert_eq!(differing(&front, &frame(&s, SIDE), 3), 0, "{yaw} {pitch}");
    }
}

#[test]
fn a_model_is_lit_as_the_studio_was_left_showing_it() {
    let folder = Folder::new("studio light");
    let s = balls(true);
    if !shown(&s, SIDE) {
        return;
    }
    assert!(s.set_model_environment("city".into(), environment(&environments(), "city")));
    s.set_model_environment_shown(false);
    // one light, far off to the right
    let light = ModelLight { x: 8.0, y: 0.0, z: 0.0, hue: 0.0, saturation: 0.0, intensity: 0.4 };
    s.set_model_lights(vec![light]);
    turned(&s, 0.0, 0.0);
    let (side, middle) = (SIDE as usize, SIDE as usize / 2);
    let sides = |px: &[u8]| (colour(px, side, middle - 40, middle)[1], colour(px, side, middle + 40, middle)[1]);
    let before = frame(&s, SIDE);
    let (left, right) = sides(&before);
    assert!(right > left + 30.0, "{left} {right}");

    // looked at in the studio and left alone, it is lit as it was
    s.set_lighting_studio(true);
    frame(&s, SIDE);
    s.set_lighting_studio(false);
    assert_eq!(differing(&before, &frame(&s, SIDE), 0), 0);

    // gone half round, the light is on the left there, and so on the model after, however that is
    // turned
    s.set_lighting_studio(true);
    s.studio_turn(std::f32::consts::PI / super::STUDIO_TURN_PER_SIDE * SIDE as f32, 0.0);
    s.set_lighting_studio(false);
    let after = frame(&s, SIDE);
    let (left, right) = sides(&after);
    assert!(left > right + 30.0, "{left} {right}");
    turned(&s, 1.0, 0.2);
    assert_eq!(differing(&after, &frame(&s, SIDE), 3), 0);
    turned(&s, 0.0, 0.0);

    // kept with the artwork
    s.save(folder.at("artwork")).unwrap();
    let again = CanvasSession::open(folder.at("artwork")).unwrap();
    assert!(shown(&again, SIDE));
    assert!(again.set_model_environment("city".into(), environment(&environments(), "city")));
    assert_eq!(differing(&after, &frame(&again, SIDE), 1), 0);

    // turned again but cancelled, it is lit as before
    s.set_lighting_studio(true);
    s.studio_turn(40.0, 30.0);
    s.put_back_light_turn();
    s.set_lighting_studio(false);
    assert_eq!(differing(&after, &frame(&s, SIDE), 0), 0);
}

/// Writes a picture of the grey, white and metal balls under each environment in each of the
/// folders `BALLS_ENVIRONMENTS` (parted by `;`), one row a folder, to `BALLS_OUT`, and prints what
/// the balls' middles show: with a new model's lights and with none.
#[test]
#[ignore = "writes pictures to look at"]
fn balls_under_every_environment_to_look_at() {
    let set = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} isn't set"));
    let folders: Vec<PathBuf> = set("BALLS_ENVIRONMENTS").split(';').map(PathBuf::from).collect();
    let s = balls(false);
    assert!(shown(&s, SIDE), "no GPU");
    let lights = s.model_lights();
    let framing = Orbit::framing(&s.shared.lock().scene.as_ref().unwrap().mesh);
    look_from(&s, Orbit { distance: framing.distance * 0.6, ..framing });
    let side = SIDE as usize;
    // the balls' band of each picture
    let (top, band) = (side * 3 / 10, side * 4 / 10);
    let mut sheet = vec![0u8; side * CASTS.len() * band * folders.len() * 2 * 4];
    for (row, folder) in folders.iter().enumerate() {
        for (column, (name, _)) in CASTS.iter().enumerate() {
            assert!(s.set_model_environment((*name).to_owned(), environment(folder, name)));
            for (k, lit) in [lights.clone(), Vec::new()].into_iter().enumerate() {
                s.set_model_lights(lit);
                let px = frame(&s, SIDE);
                let shows = [-1i32, 0, 1].map(|ball| {
                    // (the row is 6.8 across, scaled to 4, seen 4.8 off through 50 degrees)
                    let step = 2.4 * 4.0 / 6.8 / (4.8 * 2.0 * (50f32.to_radians() / 2.0).tan()) * side as f32;
                    let x = (side as f32 / 2.0 + ball as f32 * step) as usize;
                    colour(&px, side, x, side / 2).map(|v| v.round() as u8)
                });
                println!("{row} {name} {}: {shows:?}", if k == 0 { "with lights" } else { "alone" });
                for y in 0..band {
                    let to = ((row * 2 + k) * band + y) * side * CASTS.len() + column * side;
                    let from = &px[(top + y) * side * 4..][..side * 4];
                    sheet[to * 4..][..side * 4].copy_from_slice(from);
                }
            }
        }
    }
    let (w, h) = (side * CASTS.len(), band * folders.len() * 2);
    std::fs::write(set("BALLS_OUT"), png_of(w as u32, h as u32, &sheet).unwrap()).unwrap();
}
