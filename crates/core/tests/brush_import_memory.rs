//! Texture brushes with big pictures are made side by side only as many as their pictures fit in
//! the memory work done side by side may hold (#548: brushes whose pictures were decoded all at
//! once took so much memory that the system closed the app). The heap at its fullest is counted,
//! the threads held to 8 and the memory to 128 MB. (A test of its own, as it counts every
//! allocation the program makes.)
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use procraft_core::{BrushFileReading, ReadBrushes, read_brushes_from};
use procraft_engine::brush::Brush;
use procraft_engine::brushfile::{Pictures, write_set};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// One heap count at a time (the tests here run side by side).
static COUNTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

const MB: usize = 1 << 20;
/// The memory work done side by side is held to here, and the most the heap may hold reading
/// (what is decoded, and beside it the files' bytes and the brushes made).
const HELD_TO: usize = 128 * MB;
const MOST: usize = 200 * MB;
/// Brushes (or presets), and the side of the picture all of them have: 64 MB decoded.
const BRUSHES: usize = 8;
const SIDE: u32 = 4096;

/// A picture `side` square in colour, of strands on clear (as fur is drawn): it compresses well, so
/// its file is a small share of what it decodes to.
fn strands_png(side: u32) -> Vec<u8> {
    let n = side as usize;
    let mut px = vec![0u8; n * n * 4];
    let mut x = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..n / 2 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let (sx, sy) = ((x as usize) % n, ((x >> 20) as usize) % n);
        let len = ((x >> 40) as usize % (n / 4)).max(8);
        for k in 0..len {
            let at = (((sy + k) % n) * n + (sx + k / 6) % n) * 4;
            if let Some(p) = px.get_mut(at..at + 4) {
                p.copy_from_slice(&[40, 30, 20, 255]);
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&px).expect("pixels");
    writer.finish().expect("end");
    out
}

/// A Krita bundle of `presets` presets with a round tip, each textured by one pattern, `png`.
fn krita_bundle(presets: usize, png: &[u8]) -> Vec<u8> {
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add("mimetype", b"application/x-krita-resourcebundle");
    zip.add("patterns/fur.png", png);
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0; 4]);
        out
    };
    for i in 0..presets {
        let xml = format!(
            r#"<Preset paintopid="paintbrush" name="Fur {i}"><param name="brush_definition"><![CDATA[<Brush type="auto_brush" spacing="0.2" useAutoSpacing="0"><MaskGenerator type="circle" ratio="1" hfade="0.5" vfade="0.5"/></Brush>]]></param><param name="Texture/Pattern/Enabled"><![CDATA[true]]></param><param name="Texture/Pattern/Name"><![CDATA[fur.png]]></param><param name="Texture/Pattern/PatternFileName"><![CDATA[fur.png]]></param><param name="Texture/Pattern/Scale"><![CDATA[0.5]]></param><param name="Texture/Pattern/Strength"><![CDATA[0.7]]></param></Preset>"#
        );
        // a preset is a PNG (its preview) carrying its settings as text
        let mut kpp = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        kpp.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]));
        let mut text = b"preset\0".to_vec();
        text.extend_from_slice(xml.as_bytes());
        kpp.extend(chunk(b"tEXt", &text));
        kpp.extend(chunk(b"IEND", &[]));
        zip.add(&format!("paintoppresets/p{i}.kpp"), &kpp);
    }
    zip.finish()
}

/// The brushes read from the file at `path` (called `name`) with the threads held to 8 and the
/// memory to [`HELD_TO`], and the heap at its fullest meanwhile.
fn read_counted(path: &std::path::Path, name: &str) -> (Vec<Brush>, usize) {
    let counting = COUNTING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    procraft_engine::par::hold_threads_to(BRUSHES);
    procraft_engine::par::hold_memory_to(HELD_TO);
    let profiler = dhat::Profiler::builder().testing().build();
    let started = std::time::Instant::now();
    let read = read_brushes_from(path, Some(name.into()), &BrushFileReading::default());
    let held = dhat::HeapStats::get().max_bytes;
    let took = started.elapsed().as_secs_f32();
    drop(profiler);
    procraft_engine::par::hold_threads_to(0);
    procraft_engine::par::hold_memory_to(0);
    drop(counting);
    let file = std::fs::metadata(path).map_or(0, |m| m.len() as usize);
    eprintln!("{name}: file {} MB, heap at its fullest {} MB, in {took:.1} s", file / MB, held / MB);
    let Some(ReadBrushes::Set { brushes, .. }) = read else { panic!("{name}: no set read") };
    (brushes, held)
}

/// Each brush has the picture's grain, the same for all of them.
fn all_grained(brushes: &[Brush]) {
    assert_eq!(brushes.len(), BRUSHES);
    let first = brushes.first().and_then(|b| b.grain.source.as_ref()).map(|s| s.id);
    assert!(first.is_some(), "no grain");
    assert!(brushes.iter().all(|b| b.grain.source.as_ref().map(|s| s.id) == first), "grains differ");
}

#[test]
fn a_set_of_big_pictures_is_decoded_only_as_many_as_fit() {
    let dir = std::env::temp_dir().join(format!("procraft-brush-import-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Fur.brushset");
    {
        let png = strands_png(SIDE);
        let brushes: Vec<Brush> =
            (0..BRUSHES).map(|i| Brush { name: format!("Fur {i}"), ..Brush::round_pen() }).collect();
        let pictures = || Pictures {
            shape_png: &[],
            grain_png: Some(&png),
            metallic_png: None,
            roughness_png: None,
            thumbnail_png: &[],
            author_png: None,
            signature_png: None,
            secondary: None,
        };
        let list: Vec<(&Brush, &str, Pictures<'_>)> = brushes.iter().map(|b| (b, "", pictures())).collect();
        std::fs::write(&path, write_set("Fur", &list, |i| format!("folder-{i}"))).unwrap();
    }
    let (brushes, held) = read_counted(&path, "Fur.brushset");
    let _ = std::fs::remove_dir_all(&dir);
    all_grained(&brushes);
    // two of the 64 MB pictures at once, not all eight (512 MB and more)
    assert!(held < MOST, "held {} MB reading the set", held / MB);
}

#[test]
fn a_krita_bundle_of_big_patterns_is_decoded_only_as_many_as_fit() {
    let dir = std::env::temp_dir().join(format!("procraft-krita-import-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Fur.bundle");
    std::fs::write(&path, krita_bundle(BRUSHES, &strands_png(SIDE))).unwrap();
    let (brushes, held) = read_counted(&path, "Fur.bundle");
    let _ = std::fs::remove_dir_all(&dir);
    all_grained(&brushes);
    // one preset's pattern at a time (decoded, and its mask), not all eight
    assert!(held < MOST, "held {} MB reading the bundle", held / MB);
}
