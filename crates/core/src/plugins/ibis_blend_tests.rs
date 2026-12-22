//! Blending QR code brushes (#627): Watercolor brushes that mix in the colour under them, drawn
//! through the bundled plugin on each kind of GPU the app draws with.

use std::sync::Arc;

/// The brush of a code users shared ("Tears", a Double brush).
const TEARS: &str = "SVBCWgABrnhjZGBiYmBgVGBgYgDRliDs8ICBwfEDA4P9di5bEHZgYGAAYRCwC6l6aN/AwLBCQUAWRIMAjIYBdD42sN/qoYe9OJctLj12M2fOAlICSx8qSe5Vr7c7kP5L09R+30+wmD+D48qH0az8qkeSP94u8WTgurDwwu6LEy9sv9gN0vv///9su1a5HbY+Z846LMBqPaYZaMBuStVDZP7///9uAAA=";

/// "Tears" made a Watercolor (1) brush of colour mix `mix`, wetness `wet` and dragging `drag`, in
/// blend mode normal and built up over its dabs: a picture of its code.
fn blending(mix: f32, wet: f32, drag: f32) -> Vec<u8> {
    let code = procraft_engine::base64::decode(TEARS).unwrap();
    let mut b = miniz_oxide::inflate::decompress_to_vec(&code[8..]).unwrap();
    let named = usize::from(u16::from_be_bytes([b[0xc4], b[0xc5]]));
    let blend_at = 0xc6 + named + if named > 0 { 2 } else { 0 };
    b[0x0a..0x0c].copy_from_slice(&1_u16.to_be_bytes());
    b[blend_at..blend_at + 2].copy_from_slice(&0_u16.to_be_bytes());
    let switches = u32::from_be_bytes(b[0x38..0x3c].try_into().unwrap()) & !(1 << 27);
    b[0x38..0x3c].copy_from_slice(&switches.to_be_bytes());
    for (at, v) in [(0x6c, mix), (0x70, wet), (0x74, drag)] {
        b[at..at + 4].copy_from_slice(&v.to_be_bytes());
    }
    let c = [&code[..8], &miniz_oxide::deflate::compress_to_vec(&b, 6)[..]].concat();
    let q = qrcode::QrCode::with_error_correction_level(&c, qrcode::EcLevel::M).unwrap();
    let (scale, margin) = (4, 16);
    let side = q.width() * scale + 2 * margin;
    let mut grey = vec![255_u8; side * side];
    for y in 0..q.width() * scale {
        for x in 0..q.width() * scale {
            if q[(x / scale, y / scale)] == qrcode::Color::Dark {
                grey[(margin + y) * side + margin + x] = 0;
            }
        }
    }
    crate::brush_files::sized_gray_png(side as u32, side as u32, &grey)
}

/// A canvas on the GPU (as `kind` says: with compute passes, or without them), its brushes drawn by
/// `plugins` if given (else as the app reads them).
fn session(kind: &str, plugins: Option<&Arc<crate::Plugins>>) -> Option<Arc<crate::CanvasSession>> {
    let gpu = procraft_gpu::Gpu::headless().ok()?;
    if kind == "fragments" {
        gpu.emulate_window_fault(procraft_gpu::WindowFault::ComputeIdle);
    }
    let s = crate::CanvasSession::new(200, 120);
    {
        let mut st = s.shared.lock();
        st.window_size = (200, 120);
        st.view = Some(procraft_engine::view::View::fit((200, 120), (200, 120)));
        st.gpu = Some(gpu);
        st.ensure_canvas();
    }
    if let Some(p) = plugins {
        s.use_plugins(Arc::clone(p));
    }
    Some(s)
}

const RED: [u8; 3] = [220, 40, 40];
const BLUE: [u8; 3] = [40, 60, 220];

/// The brush of `picture` brought in and chosen.
fn choose(s: &crate::CanvasSession, picture: Vec<u8>) {
    let read = crate::read_brushes(picture, Some("blending.png".to_owned())).unwrap();
    let set = s.add_brushes_read(read, 0).unwrap();
    assert!(s.select_brush(set, 0));
    s.wait_for_look();
}

/// The chosen brush drawn in `colour` across a new layer, red paint on its left half and blue on
/// its right if `painted`, else empty; its samples coming a few at a time as a pen's do: the
/// stroke's row (premultiplied, with its alpha).
fn drawn(s: &crate::CanvasSession, colour: [f32; 3], painted: bool) -> Vec<[u8; 4]> {
    let layer = s.add_layer();
    if painted {
        let mut st = s.shared.lock();
        let id = procraft_engine::document::LayerId(layer);
        let half = |c: [u8; 3]| [c[0], c[1], c[2], 255].repeat(100 * 120);
        st.rewrite_layer(id, procraft_engine::geom::IRect::new(0, 0, 100, 120), half(RED));
        st.rewrite_layer(id, procraft_engine::geom::IRect::new(100, 0, 200, 120), half(BLUE));
    }
    s.set_color(colour[0], colour[1], colour[2]);
    let at = |x: f32| crate::PenSample {
        x,
        y: 60.0,
        pressure: 1.0,
        tilt: 0.0,
        orientation: 0.0,
        time_ms: f64::from(x) * 4.0,
        roll: 0.0,
    };
    s.stroke_begin(crate::PointerKind::Stylus, vec![at(20.0)]);
    for x in (21..=180).step_by(3) {
        s.stroke_add((x..x + 3).map(|x| at(x as f32)).collect());
    }
    s.stroke_end(vec![]);
    let px = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(layer)).unwrap();
    (0..200).map(|x| [0, 1, 2, 3].map(|k| px[(60 * 200 + x) * 4 + k])).collect()
}

/// What is wrong with a blending brush (colour mix `mix`) drawn in black from red into blue: it lays
/// its own black where it mixes in all it picks up, or carries no red into the blue.
fn blending_faults(what: &str, mix: f32, row: &[[u8; 4]]) -> Vec<String> {
    println!("{what}: at 60 {:?}, 104 {:?}, 116 {:?}, 150 {:?}", row[60], row[104], row[116], row[150]);
    let darkest = row[20..180].iter().map(|c| c[0].max(c[1]).max(c[2])).min().unwrap();
    let reddest = row[102..140].iter().map(|c| c[0]).max().unwrap();
    let mut faults = Vec::new();
    if mix >= 1.0 && darkest < 60 {
        faults.push(format!("{what}: laid its own black ({darkest})"));
    }
    // (some of its own black with it where it mixes in less than all)
    if row[104][0] < BLUE[0] + 20 || reddest < BLUE[0] + 20 {
        faults.push(format!("{what}: carried no red into the blue ({reddest})"));
    }
    faults
}

/// Colour mixes, wetnesses and draggings of blending brushes.
const BLENDING: [(f32, f32, f32); 4] = [(1.0, 0.0, 0.5), (1.0, 0.0, 0.9), (1.0, 0.5, 0.8), (0.8, 0.2, 0.9)];

/// Blending brushes (#627) drawn through the plugin carry the red they pick up into the blue and,
/// mixing in all of it, lay none of their own black; on an empty layer, with nothing to pick up,
/// they lay their colour. On a GPU with compute passes and on one without them.
#[test]
fn a_blending_qr_code_brush_carries_the_paint_it_picks_up() {
    let dir = std::env::temp_dir().join(format!("procraft-qr-blending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = crate::Plugins::with_store(dir.to_string_lossy().into_owned());
    let packed = crate::bundled::BUNDLED.iter().find(|(name, _)| *name == "ibis-brushes").unwrap().1;
    assert_eq!(plugins.install(packed.to_vec()), None);
    let id = plugins.plugins().into_iter().find(|p| p.name == "ibisPaint brushes").unwrap().id;
    assert!(plugins.set_on(id, true));
    crate::plugin_migrate_tests::settled(&plugins);
    let mut faults = Vec::new();
    for kind in ["compute", "fragments"] {
        let Some(s) = session(kind, Some(&plugins)) else { return };
        for (mix, wet, drag) in BLENDING {
            let what = format!("{kind}, mix {mix} wetness {wet} dragging {drag}");
            choose(&s, blending(mix, wet, drag));
            faults.extend(blending_faults(&what, mix, &drawn(&s, [0.0; 3], true)));
            let empty = drawn(&s, [0.9, 0.5, 0.2], false);
            println!("{what}: on an empty layer, at 60 {:?}, 150 {:?}", empty[60], empty[150]);
            if empty[60][3] < 180 || empty[150][3] < 180 {
                faults.push(format!("{what}: faint on an empty layer, {:?} {:?}", empty[60], empty[150]));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(faults.is_empty(), "{faults:#?}");
}
