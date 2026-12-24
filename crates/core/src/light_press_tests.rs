//! What a pen touching lightly draws (#471): the stamps of our inks and of brushes brought in, and
//! lines on the canvas, from a press of 0.02 up. With `PROCRAFT_LIGHT_PRESS_PICTURES=<folder>` set,
//! each of the brushes drawn on the canvas is drawn there as a picture too: a line pressed from
//! nothing up to full and back, and a quick light flick.

use std::sync::Arc;

use procraft_engine::brush::{Brush, Taper};
use procraft_engine::geom::Vec2;
use procraft_engine::input::{Pointer, Sample};
use procraft_engine::krita::{KritaBrush, KritaTip};
use procraft_engine::stroke::{Stamp, StrokeBuilder};

const PRESSES: [f32; 6] = [0.02, 0.05, 0.1, 0.25, 0.5, 1.0];
const W: u32 = 400;
const H: u32 = 120;

/// A shared brush's code (our own, see `plugin_brushes.rs`), to put a pen's settings in.
const PEN: &str = "SVBCWgACI0RjZGBiYmBgrGQAkgwM6gJAgtEJSDp+YGCwO3PmrL3PmbMOQEEQBgEb5etc9g0MDCsUmGRANAiAaHsGBICJ4wP7jY2N7SVnzsKlx24mWE5gwwtLs8yjt6+0fAlxmPipyg0kttSfwXHlw2hWftUjyR9vl3gysDvnF+WlFhWDNP4HApBjbEEOX4DVbkwD8AImnIJgjzfgFcPggz0HDFgQhrj3Xz0A";

/// The code of a plain round pen `thickness` px thick, its thickness all by the pressure, even from
/// end to end and at any speed.
fn pen_code(thickness: f32) -> Vec<u8> {
    let code = procraft_engine::base64::decode(PEN).unwrap();
    let mut b = miniz_oxide::inflate::decompress_to_vec(&code[8..]).unwrap();
    for (at, v) in [
        (0x14, thickness),
        (0x18, 100.0),
        (0x1c, 1.0),
        (0x20, 1.0),
        (0x24, 1.0),
        (0x28, 1.0),
        (0x30, 0.1),
        (0x34, 1.0),
        (0x3c, 1.0),
        (0x40, 0.0),
        (0x44, 0.0),
        (0x48, 0.0),
        (0x54, 1.0),
        (0x78, 0.0),
        (0x7c, 0.0),
        (0x98, 0.3_f32),
    ] {
        b[at..at + 4].copy_from_slice(&v.to_be_bytes());
    }
    [&code[..8], &miniz_oxide::deflate::compress_to_vec(&b, 6)[..]].concat()
}

/// A Krita preset's round pen: its size or its opacity all by the pressure.
fn krita_pen(by_size: bool) -> Brush {
    let straight = Some(vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]);
    let b = super::krita_brush(&KritaBrush {
        name: "Pen".into(),
        tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
        spacing: Some(0.1),
        angle: 0.0,
        follows: false,
        turns_at_random: false,
        speckled: false,
        rotation_random: 0.0,
        rotation_per_stroke: false,
        follows_tilt: false,
        mirror: (false, false),
        scatter: None,
        speed: Default::default(),
        color_random: [0.0; 4],
        color_per_stroke: [0.0; 4],
        ratio_random: 0.0,
        ratio_pressure: None,
        mix_pressure: None,
        size_pressure: straight.clone().filter(|_| by_size),
        opacity_pressure: straight.filter(|_| !by_size),
        flow_pressure: None,
        opacity: 1.0,
        flow: 1.0,
        wash: false,
        texture: None,
        missing: Vec::new(),
        masking: None,
    });
    Brush { pen_taper: Taper::NONE, ..b }
}

/// The stamps `brush` lays `diameter` px across at full press along a slow line pressed `pressure`:
/// those of its middle third.
fn stamps(brush: &Brush, diameter: f32, pressure: f32) -> Vec<Stamp> {
    let samples: Vec<Sample> = (0..720)
        .map(|i| Sample::at(Vec2::new(100.0 + 0.5 * i as f32, 300.0), pressure, f64::from(i) * 1000.0 / 240.0))
        .collect();
    let mut b = StrokeBuilder::with_seed(brush.clone(), diameter, Pointer::Stylus, 1);
    for chunk in samples.chunks(4) {
        b.add(chunk);
    }
    b.finish().into_iter().filter(|s| (120.0..240.0).contains(&s.distance)).collect()
}

/// Our inks thin down to their own least size and no floor above it, at a small and a middle size.
#[test]
fn a_light_press_thins_our_inks_down_to_their_own_least() {
    let sets = crate::stock_library::shipped();
    // (two sets are called Inking: ours from before, which comes first, and the stock one)
    let inks: Vec<&Brush> = sets.iter().filter(|s| s.name == "Inking").flat_map(|s| s.brushes.iter()).collect();
    for name in ["Studio Pen", "Technical Pen", "Dry Ink", "Inklet"] {
        let mut b = (*inks.iter().find(|b| b.name == name).unwrap()).clone();
        b.pen_taper = Taper::NONE;
        b.tilt.size = 0.0;
        for key in ["jitter_size", "speed_size", "pen_taper_pressure"] {
            b.set_setting(key, 0.0);
        }
        for diameter in [6.0_f32, 20.0] {
            let mut said = format!("{name} at {diameter} px (least {:.2})", b.min_size);
            for p in PRESSES {
                let laid = stamps(&b, diameter, p);
                assert!(!laid.is_empty(), "{name}");
                let n = laid.len() as f32;
                let width = laid.iter().map(|s| 2.0 * s.radius).sum::<f32>() / n;
                let alpha = laid.iter().map(|s| s.alpha).sum::<f32>() / n;
                said += &format!("; {p}: {width:.2} px, {alpha:.2}");
                let least = b.min_size.min(diameter);
                let factor = 1.0 - b.pressure_size * (1.0 - b.size_curve.eval(b.pressure_curve.eval(p)));
                let want = (least + (diameter - least) * factor).max(if b.round_tip() { 0.5 } else { 0.02 });
                assert!((width - want).abs() < 0.03 + 0.02 * want, "{name} at {p}: {width} px, not {want}");
            }
            println!("{said}");
        }
    }
    let ibis = super::ibis_brush(&procraft_engine::ibis::read_code(&pen_code(12.0)).unwrap());
    let ibis = Brush { pen_taper: Taper::NONE, ..ibis };
    for (name, b) in [("QR code pen, read by the app", ibis), ("Krita pen", krita_pen(true))] {
        let said = PRESSES.map(|p| {
            let laid = stamps(&b, 12.0, p);
            let first = laid.first().unwrap();
            format!("{p}: {:.2} px, {:.2}", 2.0 * first.radius, first.alpha)
        });
        println!("{name} at 12 px (least {:.2}): {}", b.min_size, said.join("; "));
    }
}

/// A canvas on the GPU; none without one.
fn canvas() -> Option<Arc<crate::CanvasSession>> {
    let gpu = procraft_gpu::Gpu::headless().ok()?;
    let s = crate::CanvasSession::new(W, H);
    {
        let mut st = s.shared.lock();
        st.window_size = (W, H);
        st.view = Some(procraft_engine::view::View::fit((W, H), (W, H)));
        st.gpu = Some(gpu);
        st.ensure_canvas();
    }
    Some(s)
}

/// How wide the chosen brush's stamps are at full press, canvas pixels.
fn across(s: &crate::CanvasSession) -> f32 {
    let mut st = s.shared.lock();
    let (tool, current) = (st.tool, st.doc.current());
    let (_, _, diameter) = st.stroke_brush(tool, current);
    diameter * st.brush_scale()
}

/// `s` with `brush` in hand, `diameter` px across at full press.
fn hold(s: &crate::CanvasSession, brush: Brush, diameter: f32) {
    let share = {
        let mut st = s.shared.lock();
        let (tool, scale) = (st.tool, st.brush_scale());
        let share = brush.slider_at(diameter / scale).unwrap();
        *st.brush_mut(tool).expect("a brush") = brush;
        share
    };
    s.set_brush_size(share);
    assert!((across(s) - diameter).abs() < 0.1, "{} px, not {diameter}", across(s));
}

/// Black strokes of `strokes` (each sample's place, pressure and time) on a new layer: its alpha.
fn drawn(s: &crate::CanvasSession, strokes: &[Vec<(f32, f32, f32, f64)>]) -> Vec<f32> {
    let layer = s.add_layer();
    s.set_color(0.0, 0.0, 0.0);
    for stroke in strokes {
        let samples: Vec<crate::PenSample> = stroke
            .iter()
            .map(|&(x, y, pressure, time_ms)| crate::PenSample {
                x,
                y,
                pressure,
                tilt: 0.0,
                orientation: 0.0,
                time_ms,
                roll: 0.0,
            })
            .collect();
        s.stroke_begin(crate::PointerKind::Stylus, samples[..1].to_vec());
        for few in samples[1..].chunks(4) {
            s.stroke_add(few.to_vec());
        }
        s.stroke_end(vec![]);
    }
    let px = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(layer)).unwrap();
    px.as_chunks::<4>().0.iter().map(|p| f32::from(p[3]) / 255.0).collect()
}

/// A slow level line pressed `pressure`: how much ink lies across it (pixels of full paint), and
/// how strong its strongest pixel is.
fn line(s: &crate::CanvasSession, pressure: f32) -> (f32, f32) {
    let px = drawn(s, &[(0..180).map(|k| (20.0 + 2.0 * k as f32, 60.3, pressure, f64::from(k) * 4.0)).collect()]);
    let across = |x: usize| (0..H as usize).map(move |y| y * W as usize + x);
    let ink: f32 = (150..250).map(|x| across(x).map(|i| px[i]).sum::<f32>()).sum::<f32>() / 100.0;
    let most: f32 = (150..250).map(|x| across(x).map(|i| px[i]).fold(0.0, f32::max)).sum::<f32>() / 100.0;
    (ink, most)
}

/// The brush in hand as a picture named `name`, three times as large, if one is asked for: a line
/// pressed from nothing to full and back, and under it a light flick over in 80 ms.
fn picture(s: &crate::CanvasSession, name: &str) {
    let Some(folder) = std::env::var_os("PROCRAFT_LIGHT_PRESS_PICTURES") else { return };
    let swell = (0..=360).map(|k| {
        let t = k as f32 / 360.0;
        (20.0 + 360.0 * t, 40.0, 1.0 - (2.0 * t - 1.0).abs(), f64::from(k) * 1000.0 / 240.0)
    });
    let flick = (0..=19).map(|k| {
        let t = k as f32 / 19.0;
        let pressure = if t < 0.3 { 0.03 + 0.5 * t } else { 0.18 * (1.0 - t) / 0.7 + 0.01 };
        (60.0 + 280.0 * t, 95.0 - 10.0 * t, pressure, 2000.0 + f64::from(k) * 1000.0 / 240.0)
    });
    let px = drawn(s, &[swell.collect(), flick.collect()]);
    let grey: Vec<u8> = (0..H * 3)
        .flat_map(|y| (0..W * 3).map(move |x| (y / 3 * W + x / 3) as usize))
        .map(|i| (255.0 * (1.0 - px[i])).round() as u8)
        .collect();
    let folder = std::path::PathBuf::from(folder);
    std::fs::write(folder.join(format!("{name}.png")), super::sized_gray_png(W * 3, H * 3, &grey)).unwrap();
}

/// A Krita pen whose size the pressure takes down to nothing draws a hairline touching lightly, not
/// a whole pixel's line (our round pen's least held it there), and one whose opacity it takes down
/// lays as much as its curve says.
#[test]
fn a_krita_pen_touching_lightly_draws_a_hairline() {
    let Some(s) = canvas() else { return };
    let mut wrong = Vec::new();
    hold(&s, krita_pen(true), 12.0);
    let said = PRESSES.map(|p| (p, line(&s, p)));
    println!("Krita pen, 12 px, size by pressure (press, (ink, most)): {said:.2?}");
    // the renderer lays the same skirt round a stamp of any size (13.1 px of ink for the 12 px
    // pen pressed fully): taken off, the lightest touch leaves the hairline, 0.2 px (it left 1 px)
    let (ink, skirt) = (said[0].1.0, said[5].1.0 - 12.0);
    if !(0.05..0.9).contains(&(ink - skirt)) || !(0.0..2.0).contains(&skirt) {
        wrong.push(format!("size, pressed 0.02: {ink} px of ink, {skirt} of it the stamp's skirt"));
    }
    picture(&s, "krita-size");
    hold(&s, krita_pen(false), 12.0);
    let said = PRESSES.map(|p| (p, line(&s, p)));
    println!("Krita pen, 12 px, opacity by pressure (press, (ink, most)): {said:.2?}");
    // about six stamps lie over each place, each as strong as the press: 1 - 0.98^6 = 0.11 (each
    // laid a quarter of that: 0.03)
    let (_, most) = said[0].1;
    if !(0.08..0.3).contains(&most) {
        wrong.push(format!("opacity, pressed 0.02: {most} at most"));
    }
    picture(&s, "krita-opacity");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A QR code pen drawn by its plugin lays a line as thick as its thickness at every press, down to a
/// hairline: the app lays a dab's tip 0.71 px past it each way, which made each line 1.4 px and more
/// too thick, the lightest a solid two pixels.
#[test]
fn a_qr_code_pen_draws_as_thin_as_the_press_says() {
    let Some(s) = canvas() else { return };
    let dir = std::env::temp_dir().join(format!("procraft-light-press-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = crate::Plugins::with_store(dir.to_string_lossy().into_owned());
    let packed = crate::bundled::BUNDLED.iter().find(|(name, _)| *name == "ibis-brushes").unwrap().1;
    assert_eq!(plugins.install(packed.to_vec()), None);
    let id = plugins.plugins().into_iter().find(|p| p.name == "ibisPaint brushes").unwrap().id;
    assert!(plugins.set_on(id, true));
    crate::plugin_migrate_tests::settled(&plugins);
    s.use_plugins(Arc::clone(&plugins));
    let q = qrcode::QrCode::with_error_correction_level(pen_code(12.0), qrcode::EcLevel::M).unwrap();
    let (scale, margin) = (4, 16);
    let side = q.width() * scale + 2 * margin;
    let grey: Vec<u8> = (0..side * side)
        .map(|i| {
            let on = |v: usize| v.checked_sub(margin).map(|v| v / scale).filter(|&v| v < q.width());
            let dark = on(i % side).zip(on(i / side)).is_some_and(|at| q[at] == qrcode::Color::Dark);
            if dark { 0 } else { 255 }
        })
        .collect();
    let png = super::sized_gray_png(side as u32, side as u32, &grey);
    let read = crate::read_brushes(png, Some("pen.png".to_owned())).unwrap();
    let set = s.add_brushes_read(read, 0).unwrap();
    assert!(s.select_brush(set, 0));
    s.wait_for_look();
    let full = across(&s);
    let mut wrong = Vec::new();
    for p in PRESSES {
        let ((ink, most), want) = (line(&s, p), full * p);
        println!("QR code pen of {full:.1} px pressed {p}: {want:.2} px thick, {ink:.2} px of ink, {most:.2} at most");
        // (a hard pen's dab stays a pixel across, which the app lays as two: thinner, it lays none)
        if !(want * 0.3 - 0.05..(want + 1.1).max(2.05)).contains(&ink) {
            wrong.push(format!("pressed {p}: {ink} px of ink, {want} px thick"));
        }
    }
    picture(&s, "qr-plugin");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
