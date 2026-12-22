//! The eyedropper: what is shown around a window point, and the canvas colour under it.

use procraft_engine::geom::{Affine, IRect, Vec2};
use procraft_engine::view::View;
use procraft_gpu::{Readback, Target, start_reading, wgpu};

use crate::CanvasSession;

/// What the eyedropper sees.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Pick {
    /// The colour under the point (0xRRGGBB): the canvas's, or the current layer's when a plugin
    /// says to read that (none where it is clear), or a picture's laid there where a plugin says to
    /// read those; none when the point is off all of them.
    pub rgb: Option<u32>,
    /// The window around the point as it is shown, `side` × `side` RGBA8, rows top to bottom.
    pub side: u32,
    pub pixels: Vec<u8>,
    /// It reads the current layer alone (its window shows that layer over plain grey), not the
    /// canvas as shown: a second finger's tap switches, and a plugin may have it begin so.
    pub from_layer: bool,
}

/// What the loupe shows where nothing is painted when it reads the current layer alone (GUESS:
/// three quarters of white, as it looks beside white paper on a filmed screen).
const EMPTY_GREY: u8 = 0xC0;

/// The current layer's part of the window, to be laid in it once read.
struct LayerWindow {
    rect: IRect,
    view: View,
    corner: Vec2,
    canvas: (u32, u32),
    crisp: bool,
}

/// Puts the current layer alone (grey all over where there is none to read: a group) into `window` (`side` × `side` RGBA8, its first pixel's corner at
/// window point `corner`): each pixel that falls on the canvas shows the layer's (premultiplied
/// RGBA8 in `layer`, the pixels of `rect`) over plain grey, as crisp squares or smoothed; the rest
/// (the surround) stays as it was drawn.
fn lay_layer_alone(window: &mut [u8], side: usize, w: &LayerWindow, layer: &[u8]) {
    let (cw, ch) = (w.canvas.0 as i32, w.canvas.1 as i32);
    let rw = (w.rect.x1 - w.rect.x0).max(0) as usize;
    let texel = |x: i32, y: i32| -> [f32; 4] {
        let (x, y) = (x.clamp(0, cw - 1), y.clamp(0, ch - 1));
        if x < w.rect.x0 || y < w.rect.y0 || x >= w.rect.x1 || y >= w.rect.y1 {
            return [0.0; 4];
        }
        let at = ((y - w.rect.y0) as usize * rw + (x - w.rect.x0) as usize) * 4;
        layer.get(at..).and_then(|p| p.first_chunk::<4>()).map_or([0.0; 4], |p| p.map(f32::from))
    };
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| {
        let mut out = a;
        for (o, b) in out.iter_mut().zip(b) {
            *o += (b - *o) * t;
        }
        out
    };
    for (j, row) in window.as_chunks_mut::<4>().0.chunks_exact_mut(side.max(1)).enumerate() {
        for (i, out) in row.iter_mut().enumerate() {
            let screen = Vec2::new(w.corner.x + i as f32 + 0.5, w.corner.y + j as f32 + 0.5);
            let Some(p) = w.view.screen_to_canvas(screen) else { continue };
            if p.x < 0.0 || p.y < 0.0 || p.x >= cw as f32 || p.y >= ch as f32 {
                continue;
            }
            let [r, g, b, a] = if w.crisp {
                texel(p.x as i32, p.y as i32)
            } else {
                let (fx, fy) = (p.x - 0.5, p.y - 0.5);
                let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
                let (x0, y0) = (fx.floor() as i32, fy.floor() as i32);
                let above = mix(texel(x0, y0), texel(x0 + 1, y0), tx);
                mix(above, mix(texel(x0, y0 + 1), texel(x0 + 1, y0 + 1), tx), ty)
            };
            let grey = (1.0 - a / 255.0) * f32::from(EMPTY_GREY);
            let [r, g, b] = [r, g, b].map(|c| (c + grey).round().clamp(0.0, 255.0) as u8);
            *out = [r, g, b, 255];
        }
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The `side` × `side` window pixels centred on window point (`x`, `y`) as they are shown
    /// (canvas through the view, surround and grid), and the colour under the point. None before
    /// the canvas is shown.
    pub fn pick(&self, x: f32, y: f32, side: u32) -> Option<Pick> {
        let side = side.clamp(1, 1024);
        // the window and the colour are copied back once the GPU has drawn them, waited for with
        // the canvas let go: the GPU finishes the frames' work first (a weak GPU's, a large share of
        // a second), and touches and frames would wait on the canvas all that while; so is the GPU's
        // backlog that the read's own submissions would wait for in its hold, first
        let queue = self.shared.lock().gpu.as_ref().map(|gpu| gpu.queue.clone());
        if let Some(queue) = queue {
            queue.catch_up();
        }
        // a second finger's tap flips what the pick began with, a plugin's say (read below, with
        // the canvas held: nothing of the touches is waited on there)
        let flipped = self.shared.pick_flipped.load(std::sync::atomic::Ordering::Relaxed);
        let (window, colour, unpremultiply, from_picture, layer_window) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if st.scene_shown() {
                return st.scene_pick(x, y, side);
            }
            let view = st.view?;
            // the window shifted so that the point lands in the middle of the small target
            let corner = Vec2::new(x - side as f32 / 2.0, y - side as f32 / 2.0);
            let grid = st.surround_grid(Vec2::ZERO - corner);
            let surround = st.surround();
            // with no frames being drawn to lay it, what waits is laid first, all of it: the read's
            // own render, timed as a frame's, lays a share (a slow machine's, one lot of a stroke),
            // and the colour was the paper's where the stroke was still to come
            let frames = st.frames_drawn();
            // smoothed or crisp as the window shows it; the colour picked is the canvas's pixel all
            // the same
            let crisp_from = st.crisp_from(st.display_scale);
            // the pictures laid round the canvas show in it too; their colours are read only where
            // a plugin says so
            let from_picture = st.show_board_to_pick(x, y);
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return None };
            if !frames {
                canvas.render(gpu, &mut st.doc, None);
            }
            crate::surround::put_on(canvas, gpu, st.surround_picture.as_deref());
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("eyedropper"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let target_view = texture.create_view(&Default::default());
            let to_screen = view.to_screen().then(Affine::translate(Vec2::ZERO - corner));
            canvas.render(
                gpu,
                &mut st.doc,
                Some(Target {
                    view: &target_view,
                    format,
                    size: (side, side),
                    to_screen,
                    surround,
                    grid: Some(grid),
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from,
                    look: None,
                    traced: false,
                }),
            );
            let window = start_reading(gpu, &texture, side, side);
            // (a canvas made anew whose composite isn't made yet reads no colour, not its blank)
            let shown = canvas.composites() > 0;
            // the colour is the canvas's own pixel there as composited, not as shown: where it is
            // clear with the background hidden, that is what the composite holds, not the surround
            let (w, h) = (st.doc.width() as f32, st.doc.height() as f32);
            let at = view.screen_to_canvas(Vec2::new(x, y)).filter(|p| p.x >= 0.0 && p.y >= 0.0 && p.x < w && p.y < h);
            if from_picture {
                (window, None, false, true, None)
            } else if st.hooks.as_ref().is_some_and(|hooks| hooks.pick_layer()) != flipped {
                // the current layer's own pixel (kept premultiplied): its colour, where it isn't clear
                let colour = at.and_then(|p| {
                    let (px, py) = (p.x as i32, p.y as i32);
                    let rect = procraft_engine::geom::IRect::new(px, py, px + 1, py + 1);
                    canvas.start_reading_layer_part(gpu, st.doc.current(), rect).ok()
                });
                // and what the loupe shows around it: that layer alone, over grey
                let (corners, full) = (
                    [(0.0, 0.0), (side as f32, 0.0), (0.0, side as f32), (side as f32, side as f32)],
                    IRect::new(0, 0, w as i32, h as i32),
                );
                let seen = corners.map(|(i, j)| view.screen_to_canvas(Vec2::new(corner.x + i, corner.y + j)));
                let layer_window = if seen.iter().all(Option::is_some) {
                    let (lo, hi) = seen.iter().flatten().fold(
                        (Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MIN, f32::MIN)),
                        |(lo, hi), p| {
                            (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
                        },
                    );
                    let rect = IRect::new(
                        lo.x.floor() as i32 - 1,
                        lo.y.floor() as i32 - 1,
                        hi.x.ceil() as i32 + 2,
                        hi.y.ceil() as i32 + 2,
                    )
                    .intersect(full);
                    let crisp = view.zoom() >= crisp_from;
                    let layer = LayerWindow { rect, view, corner, canvas: (w as u32, h as u32), crisp };
                    Some((layer, canvas.start_reading_layer_part(gpu, st.doc.current(), rect).ok()))
                } else {
                    None
                };
                (window, colour, true, false, layer_window)
            } else {
                let colour = at
                    .filter(|_| shown)
                    .and_then(|p| canvas.start_reading_composite_pixel(gpu, p.x as u32, p.y as u32));
                (window, colour, false, false, None)
            }
        };
        // (the layer's pixels are read only where the layer is read: the premultiplied path)
        let from_layer = unpremultiply;
        let mut pixels = window.pixels().ok()?;
        if let Some((lw, read)) = layer_window
            && !lw.rect.is_empty()
        {
            let layer = read.and_then(|read| read.pixels().ok()).unwrap_or_default();
            lay_layer_alone(&mut pixels, side as usize, &lw, &layer);
        }
        if from_picture {
            // the colour as it shows there, in the middle of the window's part
            let middle = (side as usize / 2 * side as usize + side as usize / 2) * 4;
            let [r, g, b] = [0, 1, 2].map(|c| pixels.get(middle + c).copied().map_or(0, u32::from));
            return Some(Pick { rgb: Some(r << 16 | g << 8 | b), side, pixels, from_layer: false });
        }
        let rgb = colour.and_then(|c: Readback| c.pixels().ok()).and_then(|pixel| {
            let [r, g, b, a] = [pixel.first()?, pixel.get(1)?, pixel.get(2)?, pixel.get(3)?].map(|c| u32::from(*c));
            if !unpremultiply {
                return Some(r << 16 | g << 8 | b);
            }
            let un = |c: u32| ((c * 255 + a / 2) / a.max(1)).min(255);
            (a > 0).then(|| un(r) << 16 | un(g) << 8 | un(b))
        });
        Some(Pick { rgb, side, pixels, from_layer })
    }
}

#[cfg(test)]
mod tests {
    use procraft_gpu::Gpu;

    use super::*;
    use crate::{PenSample, PointerKind, TouchCommand};

    fn sample(x: f32, y: f32, ms: f64) -> PenSample {
        PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms, roll: 0.0 }
    }

    fn at(x: f32, y: f32, ms: f64) -> Vec<PenSample> {
        vec![sample(x, y, ms)]
    }

    fn session() -> Option<std::sync::Arc<CanvasSession>> {
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("skipped: {e}");
                return None;
            }
        };
        let s = CanvasSession::new(200, 200);
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.view = Some(View::fit((200, 200), (200, 200)));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        s.studio_begin();
        s.set_studio_setting("streamline".to_owned(), 0.0);
        s.studio_end(true);
        Some(s)
    }

    /// A stroke along row `y` on the current layer.
    fn draw(s: &CanvasSession, y: f32) {
        s.stroke_begin(PointerKind::Stylus, vec![sample(30.0, y, 0.0)]);
        s.stroke_add((1..20).map(|i| sample(30.0 + i as f32 * 6.0, y, f64::from(i) * 8.0)).collect());
        s.stroke_end(vec![sample(150.0, y, 170.0)]);
    }

    fn middle(p: &Pick) -> [u8; 3] {
        let at = (p.side as usize / 2 * p.side as usize + p.side as usize / 2) * 4;
        [p.pixels[at], p.pixels[at + 1], p.pixels[at + 2]]
    }

    /// Discord: a finger holds the eyedropper over paint on a layer under an empty current one; a
    /// second finger's tap switches to that layer alone (nothing under the point: no colour, the
    /// loupe's inside plain grey), over paint of the current layer it reads that paint, the next
    /// tap switches back, and the view never moves; a pick after begins on the canvas again.
    /// Before, the tap changed nothing: every read was the canvas's.
    #[test]
    fn a_second_fingers_tap_switches_the_eyedropper_to_the_current_layer_alone() {
        let Some(s) = session() else { return };
        draw(&s, 50.0);
        s.add_layer();
        draw(&s, 120.0);
        // the current layer is clear at row 50 and painted at row 120
        let view = s.shared.lock().view;
        s.touch_down(1, PointerKind::Finger, at(100.0, 50.0, 0.0));
        assert!(s.touch_tick(400.0).contains(&TouchCommand::Pick { x: 100.0, y: 50.0 }));
        let canvas = s.pick(100.0, 50.0, 21).unwrap();
        assert!(!canvas.from_layer && canvas.rgb.is_some(), "the canvas shows the lower layer's paint");
        assert_ne!(middle(&canvas), [EMPTY_GREY; 3]);

        s.touch_down(2, PointerKind::Finger, at(180.0, 180.0, 500.0));
        let out = s.touch_up(2, at(180.0, 180.0, 560.0));
        assert!(out.contains(&TouchCommand::Pick { x: 100.0, y: 50.0 }), "{out:?}");
        let layer = s.pick(100.0, 50.0, 21).unwrap();
        assert!(layer.from_layer, "the notice says the active layer");
        assert_eq!(layer.rgb, None, "nothing of the current layer under it: no new colour");
        assert_eq!(middle(&layer), [EMPTY_GREY; 3], "its inside is plain grey there");

        // over the current layer's own paint
        assert!(s.touch_move(1, at(100.0, 120.0, 600.0)).contains(&TouchCommand::Pick { x: 100.0, y: 120.0 }));
        let own = s.pick(100.0, 120.0, 21).unwrap();
        assert!(own.from_layer && own.rgb.is_some());
        assert_ne!(middle(&own), [EMPTY_GREY; 3], "the layer's paint shows");

        // the next tap: the canvas as shown again, at the same place
        s.touch_down(3, PointerKind::Finger, at(180.0, 180.0, 700.0));
        let out = s.touch_up(3, at(180.0, 180.0, 740.0));
        assert!(out.contains(&TouchCommand::Pick { x: 100.0, y: 120.0 }), "{out:?}");
        assert!(!s.pick(100.0, 120.0, 21).unwrap().from_layer);
        // switched once more, it lets go with the layer alone read
        s.touch_down(2, PointerKind::Finger, at(180.0, 180.0, 800.0));
        s.touch_up(2, at(180.0, 180.0, 830.0));
        s.touch_move(1, at(100.0, 50.0, 850.0));
        assert!(s.pick(100.0, 50.0, 21).unwrap().from_layer);
        assert!(s.touch_up(1, at(100.0, 50.0, 900.0)).contains(&TouchCommand::PickDone));
        assert_eq!(s.shared.lock().view, view, "the second finger panned, zoomed and turned nothing");

        // the next pick begins on the canvas
        s.touch_down(1, PointerKind::Finger, at(100.0, 50.0, 2000.0));
        assert!(s.touch_tick(2400.0).contains(&TouchCommand::Pick { x: 100.0, y: 50.0 }));
        let again = s.pick(100.0, 50.0, 21).unwrap();
        assert!(!again.from_layer && again.rgb.is_some());
        s.touch_up(1, at(100.0, 50.0, 2500.0));
    }

    /// The loupe's inside with the current layer alone: paint where there is some (smoothed or in
    /// crisp squares), plain grey where there is none or half of it where it is half clear, and the
    /// surround past the canvas's edge left as it was drawn.
    #[test]
    fn the_layer_alone_is_laid_over_plain_grey() {
        // a 4 x 4 canvas, one pixel opaque red at (1, 1), one half clear grey at (2, 1), seen at
        // 4 window pixels to a canvas pixel
        let mut layer = vec![0u8; 4 * 4 * 4];
        layer[(4 + 1) * 4..(4 + 1) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        layer[(4 + 2) * 4..(4 + 2) * 4 + 4].copy_from_slice(&[128, 128, 128, 128]);
        let w = LayerWindow {
            rect: IRect::new(0, 0, 4, 4),
            view: View::fit((4, 4), (16, 16)),
            corner: Vec2::ZERO,
            canvas: (4, 4),
            crisp: true,
        };
        let mut window = vec![7u8; 16 * 16 * 4];
        lay_layer_alone(&mut window, 16, &w, &layer);
        let px = |window: &[u8], x: usize, y: usize| {
            let at = (y * 16 + x) * 4;
            [window[at], window[at + 1], window[at + 2]]
        };
        assert_eq!(px(&window, 0, 0), [EMPTY_GREY; 3], "clear: plain grey");
        assert_eq!(px(&window, 5, 5), [255, 0, 0], "painted: its colour");
        // half clear: its premultiplied colour and half the grey
        assert_eq!(px(&window, 9, 5), [128 + 96, 128 + 96, 128 + 96]);
        let lone = LayerWindow { crisp: false, ..w };
        lay_layer_alone(&mut window, 16, &lone, &layer);
        let [r, g, _] = px(&window, 5, 5);
        assert!(r > EMPTY_GREY && g < EMPTY_GREY, "smoothed it still shows the paint: {r} {g}");
        // no layer to read (a group): grey all over
        let mut none = vec![7u8; 16 * 16 * 4];
        lay_layer_alone(&mut none, 16, &lone, &[]);
        assert!(none.as_chunks::<4>().0.iter().all(|p| *p == [EMPTY_GREY, EMPTY_GREY, EMPTY_GREY, 255]));
        // pixels off the canvas are not touched
        let off = LayerWindow { corner: Vec2::new(-100.0, 0.0), ..lone };
        let mut kept = vec![7u8; 16 * 16 * 4];
        lay_layer_alone(&mut kept, 16, &off, &layer);
        assert!(kept.iter().all(|b| *b == 7));
    }
}
