//! A QR code brush thinning and fading by speed, drawn through the bundled plugin on a canvas zoomed
//! out and in: its app goes by the hand's speed on the screen, which the plugin counts by how many
//! screen points a canvas pixel spans, told as each stroke starts.

use super::ibis_blend_tests::{choose, plugin, tears};

/// The display's scale these are drawn at (window pixels a screen point).
const SCALE: f32 = 2.0;
/// The digest of the pen's round tip, which the plugin draws itself.
const PEN: [u8; 16] = [0xb0, 0xe8, 0x39, 0x36, 0x69, 0xc5, 0xdb, 0xd4, 0x84, 0xf4, 0x54, 0x40, 0x91, 0xf2, 0x7a, 0x46];

/// A 1 px round pen, whole at both its ends, whose thickness (-50 %) and opacity (-100 %) fall with
/// speed and nothing else moves: a picture of its code.
fn sped_pen() -> Vec<u8> {
    tears(0, |b, after_name| {
        b[0xa0..0xb0].copy_from_slice(&PEN);
        let ends = [(0x1c, 1.0), (0x20, 1.0), (0x24, 1.0), (0x28, 1.0)];
        let steady = [(0x14, 1.0), (0x30, 0.1), (0x3c, 0.0), (0x40, 0.0), (0x44, 0.0), (after_name + 70, 0.0)];
        let sped = [(0x78, -0.5), (0x7c, -1.0)];
        for (at, v) in ends.into_iter().chain(steady).chain(sped) {
            b[at..at + 4].copy_from_slice(&f32::to_be_bytes(v));
        }
    })
}

/// The zigzag's corners, screen points: three legs of 300, each 0.2 s.
const CORNERS: [(f32, f32); 4] = [(40.0, 40.0), (252.0, 252.0), (120.0, 60.0), (332.0, 272.0)];

/// The chosen brush drawn in black along the zigzag on an empty layer, the hand still at its ends and
/// turns (1830 screen points a second at the middle of the leg measured), 240 samples a second, a canvas pixel spanning `seen`
/// points: how much ink there is within 6 points of the first turn and of the middle of the leg after
/// it. With `SPEED_DYN_OUT` naming a folder, the layer goes there as a picture.
fn zigzag(s: &crate::CanvasSession, seen: f32, (w, h): (u32, u32)) -> [f32; 2] {
    let layer = s.add_layer();
    s.set_color(0.0, 0.0, 0.0);
    let per_leg = 48;
    let samples: Vec<crate::PenSample> = (0..=3 * per_leg)
        .map(|n| {
            let leg = (n / per_leg).min(2);
            let u = (n - leg * per_leg) as f32 / per_leg as f32;
            let along = (1.0 - (std::f32::consts::PI * u).cos()) / 2.0;
            let ((ax, ay), (bx, by)) = (CORNERS[leg], CORNERS[leg + 1]);
            // (a little off the window's pixels, so it isn't taken for a mouse)
            crate::PenSample {
                x: (ax + (bx - ax) * along) * SCALE + 0.3,
                y: (ay + (by - ay) * along) * SCALE + 0.3,
                pressure: 1.0,
                tilt: 0.0,
                orientation: 0.0,
                time_ms: 1000.0 + n as f64 * 1000.0 / 240.0,
                roll: 0.0,
            }
        })
        .collect();
    s.stroke_begin(crate::PointerKind::Stylus, samples[..1].to_vec());
    for batch in samples[1..].chunks(4) {
        s.stroke_add(batch.to_vec());
    }
    s.stroke_end(vec![]);
    let px = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(layer)).unwrap();
    if let Ok(dir) = std::env::var("SPEED_DYN_OUT") {
        let grey: Vec<u8> = px.as_chunks::<4>().0.iter().map(|p| 255 - p[3]).collect();
        let picture = crate::brush_files::sized_gray_png(w, h, &grey);
        std::fs::write(format!("{dir}/plugin-zigzag-seen{seen}.png"), picture).unwrap();
    }
    let ink = |(x, y): (f32, f32)| {
        let (cx, cy, r) = (x / seen, y / seen, 6.0 / seen);
        let near = |i: usize| {
            let (px, py) = ((i % w as usize) as f32 + 0.5, (i / w as usize) as f32 + 0.5);
            (px - cx).hypot(py - cy) <= r
        };
        px.as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, _)| near(*i))
            .map(|(_, p)| f32::from(p[3]) / 255.0)
            .sum::<f32>()
    };
    [ink(CORNERS[1]), ink((186.0, 156.0))]
}

/// A quick zigzag by a 1 px brush that thins and fades with speed is a small share of its ink where
/// the hand is quick, zoomed out and in. The plugin wasn't told the zoom and took a canvas pixel for
/// 0.3125 points at each: at 0.5 the middle of a leg kept a good part of its ink, at 2 all of it.
#[test]
fn a_quick_zigzag_fades_where_the_hand_is_quick_at_any_zoom() {
    let (dir, plugins, id) = plugin("speed");
    assert!(plugins.set_on(id, true));
    crate::plugin_migrate_tests::settled(&plugins);
    let mut shares = Vec::new();
    for seen in [0.5_f32, 2.0] {
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return };
        let size = ((372.0 / seen) as u32, (312.0 / seen) as u32);
        let s = crate::CanvasSession::new(size.0, size.1);
        {
            use procraft_engine::{geom::Affine, view::View};
            let mut st = s.shared.lock();
            st.window_size = ((372.0 * SCALE) as u32, (312.0 * SCALE) as u32);
            st.display_scale = SCALE;
            st.view = Some(View::from_affine(Affine::scale(seen * SCALE)));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        s.use_plugins(std::sync::Arc::clone(&plugins));
        choose(&s, sped_pen());
        let [turn, quick] = zigzag(&s, seen, size);
        println!("seen {seen}: ink {turn:.2} at a turn, {quick:.2} at a leg's middle, {:.3} of it", quick / turn);
        assert!(turn > 2.0, "seen {seen}: hardly a line, {turn} at its turn");
        shares.push(quick / turn);
    }
    let _ = std::fs::remove_dir_all(&dir);
    // (measured 0.19 and 0.21, as 0.67 of the thickness and 0.34 of the opacity come to in ink:
    // what its rule leaves at the 1830 points a second of that leg's middle; told no zoom, 0.83
    // and 1.46)
    assert!(shares.iter().all(|s| *s < 0.3), "ink at a leg's middle against a turn: {shares:?}");
    let (least, most) = shares.iter().fold((1.0_f32, 0.0_f32), |m, s| (m.0.min(*s), m.1.max(*s)));
    assert!(most - least < 0.08, "not alike at every zoom: {shares:?}");
}
