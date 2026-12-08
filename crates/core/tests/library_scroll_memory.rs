#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]
//! The brush library scrolled up and down for minutes (#526): every brush's sample stroke asked
//! for again and again, as rows scroll back into sight after the app let their pictures go. The
//! stock library on a 2000 × 1200 canvas, a GPU held to wgpu's downlevel limits, three passes over
//! every brush (530 × 162), then the library closed. Printed: the heap and the GPU (its
//! allocator's blocks) held after each pass over what they held with the canvas open. Measured on
//! an NVIDIA laptop GPU: the heap 50 to 61 MB and the GPU 68 MB after every pass (2400 strokes in
//! two minutes), the GPU 4 MB once closed. Bounds: those, half again; the last pass no more than
//! the second, a few MB either way; the library closed gives the GPU back.

use procraft_core::CanvasSession;
use procraft_gpu::{Gpu, wgpu};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

const SIDE: (u32, u32) = (2000, 1200);
const MB: i64 = 1 << 20;
const PASSES: usize = 3;
/// The most the heap and the GPU may hold after any pass (MB).
const HELD_MOST: (i64, i64) = (92, 102);
/// How much more the heap and the GPU may hold after the last pass than after the second (MB).
const GROWTH_MOST: (i64, i64) = (8, 8);
/// How much more the GPU may hold once the library has closed than with the canvas open (MB).
const CLOSED_MOST: i64 = 8;

fn reserved(gpu: &Gpu) -> i64 {
    gpu.device.generate_allocator_report().map_or(0, |r| r.total_reserved_bytes as i64)
}

#[test]
fn the_brush_library_scrolled_for_minutes_holds_no_more() {
    let gpu = match Gpu::headless_limited(wgpu::Limits::downlevel_defaults()) {
        Ok(g) => g,
        Err(e) => return eprintln!("skipped: {e}"),
    };
    let s = CanvasSession::new(SIDE.0, SIDE.1);
    s.use_gpu(gpu.clone());
    s.show_in(SIDE.0, SIDE.1);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let brushes: Vec<(u32, u32)> =
        s.brush_library().iter().flat_map(|set| set.brushes.iter().map(|b| (b.set, b.index))).collect();
    let profiler = dhat::Profiler::builder().testing().build();
    let heap = || dhat::HeapStats::get().curr_bytes as i64;
    let (heap_before, gpu_before) = (heap(), reserved(&gpu));
    let mut held = Vec::new();
    for pass in 0..PASSES {
        // down, then up: as a finger scrolls the list back and forth
        let order: Box<dyn Iterator<Item = &(u32, u32)>> =
            if pass % 2 == 0 { Box::new(brushes.iter()) } else { Box::new(brushes.iter().rev()) };
        let mut drawn = 0;
        for &(set, index) in order {
            if s.brush_preview(set, index, 530, 162).is_some() {
                drawn += 1;
            }
        }
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let at = ((heap() - heap_before) / MB, (reserved(&gpu) - gpu_before) / MB);
        println!(
            "pass {pass}: {drawn} of {} drawn, the heap {} MB, the GPU {} MB, the strokes' canvas {:?}",
            brushes.len(),
            at.0,
            at.1,
            s.preview_canvas_bytes().map(|b| b.map(|v| v / (1 << 20)))
        );
        held.push(at);
    }
    s.let_go_of_previews();
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let closed = (reserved(&gpu) - gpu_before) / MB;
    println!("the library closed: the GPU {closed} MB");
    drop(profiler);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    for &(heap, gpu) in &held {
        assert!(heap <= HELD_MOST.0 && gpu <= HELD_MOST.1, "a pass held {heap} MB of heap, {gpu} MB of the GPU");
    }
    let (second, last) = (held[1], held[PASSES - 1]);
    assert!(last.0 - second.0 <= GROWTH_MOST.0, "the heap grew from {} MB to {} MB", second.0, last.0);
    assert!(last.1 - second.1 <= GROWTH_MOST.1, "the GPU grew from {} MB to {} MB", second.1, last.1);
    assert!(closed <= CLOSED_MOST, "the GPU holds {closed} MB with the library closed");
}
