//! What shows through a frosted panel, read back: what is lifted off the panel (a slider held) is
//! drawn on it, to go on looking as it does on the panel wherever that goes meanwhile.

use procraft_engine::geom::{Affine, Vec2};
use procraft_gpu::{Backdrop, Target, start_reading, wgpu};

use crate::frame::colours_to;
use crate::{BACKDROP_SIGMA_PT, CanvasSession, WINDOW_SIGMA_PT};

/// A part of the window as the canvas shows it, blurred where a panel is: `width` × `height` window
/// pixels, RGBA8, rows top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The largest part read (pixels each way), what the blur takes in round it included.
const LARGEST: u32 = 4096;

impl CanvasSession {
    /// The window's part `width` × `height` pixels big at (`left`, `top`) as the canvas shows it under
    /// the panels ([`CanvasSession::set_glass`]). None before the canvas is shown, and over a model or
    /// the drawing pad as a sphere. Waits for the GPU: not for a thread that draws.
    pub fn behind(&self, left: i32, top: i32, width: u32, height: u32) -> Option<Behind> {
        // (its backlog first, with the canvas let go: see `pick`)
        let queue = self.shared.lock().gpu.as_ref().map(|gpu| gpu.queue.clone());
        if let Some(queue) = queue {
            queue.catch_up();
        }
        let (reading, side, across) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if st.scene_shown() || st.sphere.is_some() || width == 0 || height == 0 {
                return None;
            }
            let view = st.view?;
            let sigma = BACKDROP_SIGMA_PT * st.display_scale;
            // as far round it as the blur reaches
            let side = (sigma * 3.0).ceil().max(0.0) as u32;
            let size = (width.checked_add(side * 2)?, height.checked_add(side * 2)?);
            if size.0.max(size.1) > LARGEST {
                return None;
            }
            let corner = Vec2::new(left as f32 - side as f32, top as f32 - side as f32);
            let moved = |regions: &[[f32; 6]]| -> Vec<[f32; 6]> {
                let by = |[l, t, r, b, round, shown]: [f32; 6]| {
                    [l - corner.x, t - corner.y, r - corner.x, b - corner.y, round, shown]
                };
                regions.iter().copied().map(by).collect()
            };
            let (regions, windows) = (moved(&st.backdrops), moved(&st.backdrop_windows));
            let backdrop = (!regions.is_empty() || !windows.is_empty()).then(|| Backdrop {
                regions: &regions,
                windows: &windows,
                sigma,
                window_sigma: WINDOW_SIGMA_PT * st.display_scale,
            });
            let (grid, surround) = (st.surround_grid(Vec2::ZERO - corner), st.surround());
            let crisp_from = st.crisp_from(st.display_scale);
            let convert = colours_to(st.doc.profile, st.screen);
            let lut = st.display_lut.as_ref().map(|(_, lut)| lut);
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return None };
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("behind a panel"), // i18n: literal
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            canvas.render(
                gpu,
                &mut st.doc,
                Some(Target {
                    view: &texture.create_view(&Default::default()),
                    format,
                    size,
                    to_screen: view.to_screen().then(Affine::translate(Vec2::ZERO - corner)),
                    surround,
                    grid: Some(grid),
                    selection: None,
                    backdrop,
                    convert,
                    lut,
                    crisp_from,
                    look: None,
                    traced: false,
                }),
            );
            (start_reading(gpu, &texture, size.0, size.1), side as usize, size.0 as usize)
        };
        let whole = reading.pixels().ok()?;
        let rows = whole.chunks_exact(across * 4).skip(side).take(height as usize);
        let pixels: Vec<u8> =
            rows.filter_map(|row| row.get(side * 4..(side + width as usize) * 4)).flatten().copied().collect();
        (pixels.len() == width as usize * height as usize * 4).then_some(Behind { width, height, pixels })
    }
}

#[cfg(test)]
mod tests {
    use procraft_engine::profile::Profile;
    use procraft_engine::view::View;
    use procraft_gpu::Gpu;

    use super::*;
    use crate::{PenSample, PointerKind};

    const SIDE: u32 = 400;

    /// A canvas 200 across in the middle of a window 400 across, a panel's glass over most of it: the paper
    /// and the surround round it give the blur something to soften.
    fn session() -> Option<std::sync::Arc<CanvasSession>> {
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("skipped: {e}");
                return None;
            }
        };
        let s = CanvasSession::new(200, 200);
        s.set_backdrops(vec![40.0, 60.0, 360.0, 340.0, 20.0, 1.0]);
        {
            let mut st = s.shared.lock();
            st.window_size = (SIDE, SIDE);
            st.view = Some(View::from_affine(Affine::translate(Vec2::new(100.0, 100.0))));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        Some(s)
    }

    /// The window's next frame.
    fn frame(s: &CanvasSession) -> Vec<u8> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut st = s.shared.lock();
        let texture = st.gpu.as_ref().unwrap().texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        st.draw_frame(&view, format, (SIDE, SIDE), Profile::Srgb, std::time::Instant::now());
        let read = start_reading(st.gpu.as_ref().unwrap(), &texture, SIDE, SIDE);
        drop(st);
        read.pixels().unwrap()
    }

    /// The window once it has drawn all there is to draw.
    fn settled(s: &CanvasSession) -> Vec<u8> {
        for _ in 0..3 {
            frame(s);
        }
        frame(s)
    }

    /// A stroke across the canvas, for the next frame to lay.
    fn stroke(s: &CanvasSession, y: f32) {
        let at = |i: i32| PenSample {
            x: 130.0 + i as f32 * 7.0,
            y,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: f64::from(i) * 8.0,
            roll: 0.0,
        };
        s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
        s.stroke_add((1..20).map(at).collect());
        s.stroke_end(vec![at(20)]);
    }

    /// How many pixels differ.
    fn off(a: &[u8], b: &[u8]) -> usize {
        a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count()
    }

    /// Reading behind a panel takes nothing from the window's own frames: the next is the same to the pixel,
    /// and one with a change still to be drawn shows it as if nothing had been read.
    #[test]
    fn the_windows_next_frame_is_as_it_would_have_been() {
        let (Some(s), Some(other)) = (session(), session()) else { return };
        let before = settled(&s);
        assert_eq!(off(&before, &settled(&other)), 0, "the two are alike");
        // (of other sizes than the window's, over the glass and off it)
        for (left, top, width, height) in [(60, 90, 280, 70), (0, 0, 30, 30), (300, 300, 90, 90)] {
            assert!(s.behind(left, top, width, height).is_some());
            assert_eq!(off(&before, &frame(&s)), 0, "the frame after ({left}, {top})");
        }
        // a stroke waiting to be drawn, on its own and with the glass moved
        for (y, glass) in [(160.0, None), (230.0, Some(vec![80.0, 100.0, 390.0, 380.0, 12.0, 1.0]))] {
            for s in [&s, &other] {
                stroke(s, y);
                if let Some(glass) = &glass {
                    s.set_backdrops(glass.clone());
                }
            }
            assert!(s.behind(60, 90, 280, 70).is_some());
            let (next, without) = (frame(&s), frame(&other));
            println!("{y}: the next frame {} pixels off the other's", off(&next, &without));
            let (rest, without) = (settled(&s), settled(&other));
            assert_eq!(off(&rest, &without), 0, "{y}: all of it drawn");
            assert_eq!(off(&next, &rest), 0, "{y}: at once");
            assert!(off(&rest, &before) > 500, "{y}: and it shows");
        }
    }

    /// What is read is what the frame drew there, under the panel's glass, on its edge and off it.
    #[test]
    fn what_is_read_behind_a_panel_is_what_the_frame_shows_there() {
        let Some(s) = session() else { return };
        let frame = settled(&s);
        for (left, top, width, height) in [(60, 90, 280, 70), (0, 40, 120, 60), (300, 300, 90, 90)] {
            let read = s.behind(left, top, width, height).unwrap();
            assert_eq!((read.width, read.height), (width, height));
            let mut most = 0;
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let there = ((y + top as usize) * SIDE as usize + x + left as usize) * 4;
                    for c in 0..3 {
                        most = most.max(read.pixels[(y * width as usize + x) * 4 + c].abs_diff(frame[there + c]));
                    }
                }
            }
            println!("({left}, {top}): {most} of 255 off at most");
            assert!(most <= 6, "({left}, {top}): {most}");
        }
        assert_eq!(s.behind(0, 0, 0, 10), None);
        assert_eq!(s.behind(0, 0, 9000, 10), None);
    }
}
