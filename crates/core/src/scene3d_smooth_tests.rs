//! Painting a model carries on only what each frame has changed: the same texels as carrying the
//! whole stroke each time, for a small part of the drawing; and a bench of what it costs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_engine::geom::IRect;
use procraft_gpu::{Gpu, Orbit, wgpu};

use crate::{CanvasSession, PenSample, PointerKind};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Two parts: a square leaning back and one in front of it over its right, each with its own
/// texture.
const TWO_PARTS: &str = "v -1 -1 0\nv 1 -1 0\nv 1 1 -0.6\nv -1 1 -0.6\nv 0.3 -0.8 0.4\nv 1.2 -0.8 0.4\nv 1.2 0.2 0.4\nv 0.3 0.2 0.4\n\
                         vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                         usemtl a\nf 1/1 2/2 3/3 4/4\nusemtl b\nf 5/1 6/2 7/3 8/4\n";

/// A cube whose every face covers the whole texture.
const CUBE: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                    f 1/1 4/4 3/3 2/2\nf 5/1 6/2 7/3 8/4\nf 4/1 8/2 7/3 3/4\n\
                    f 1/1 2/2 6/3 5/4\nf 2/1 3/2 7/3 6/4\nf 1/1 5/2 8/3 4/4\n";

fn sample(x: f32, y: f32, t: f64) -> PenSample {
    PenSample { x, y, pressure: 0.8, tilt: 0.0, orientation: 0.0, time_ms: t, roll: 0.0 }
}

/// A model open in a window, and the window.
struct Shown {
    s: Arc<CanvasSession>,
    gpu: Gpu,
    view: wgpu::TextureView,
    window: (u32, u32),
}

impl Shown {
    fn new(gpu: &Gpu, model: &str, side: u32, window: (u32, u32)) -> Shown {
        let s = CanvasSession::open_model(model.into(), "model.obj".into(), Vec::new(), "Model".into(), side).unwrap();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test window"),
            size: wgpu::Extent3d { width: window.0, height: window.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        {
            let mut st = s.shared.lock();
            st.window_size = window;
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let shown = Shown { s, gpu: gpu.clone(), view, window };
        shown.frame();
        shown
    }

    /// As it was before: strokes carried on whole each frame, and all the texture's levels made.
    fn carried_whole(self) -> Shown {
        self.s.shared.lock().scene.as_mut().unwrap().view.as_mut().unwrap().carry_whole_each_time(true);
        self
    }

    fn frame(&self) {
        self.s.shared.lock().render_scene(&self.view, FORMAT, self.window, None);
    }

    /// A frame, and the GPU done with it.
    fn frame_done(&self) -> Duration {
        let began = Instant::now();
        self.frame();
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        began.elapsed()
    }

    fn turn(&self, yaw: f32) {
        let mut st = self.s.shared.lock();
        let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
        view.orbit = Orbit { rotation: Orbit::rotation_of(yaw, 0.35), ..view.orbit };
    }

    fn texels_drawn(&self) -> u64 {
        self.s.shared.lock().scene.as_ref().unwrap().view.as_ref().unwrap().texels_drawn()
    }

    /// The current part's colour, roughness and metalness as they are.
    fn textures(&self) -> Vec<Vec<u8>> {
        let mut guard = self.s.shared.lock();
        let st = &mut *guard;
        let canvas = st.canvas.as_mut().unwrap();
        canvas.render(&self.gpu, &mut st.doc, None);
        let mut all = vec![canvas.read_composite(&self.gpu).unwrap()];
        let scene = st.scene.as_mut().unwrap();
        let part = scene.current;
        for set in scene.channels.get_mut(part).into_iter().flatten().flatten() {
            if let Some(canvas) = set.canvas.as_mut() {
                canvas.render(&self.gpu, &mut set.doc, None);
                all.push(canvas.read_composite(&self.gpu).unwrap());
            }
        }
        all
    }

    /// A stroke winding across the window, a frame every five samples (and one with none new), the
    /// model turned under it halfway if `turned`; the textures halfway and at its end.
    fn wind(&self, start: f64, turned: bool) -> [Vec<Vec<u8>>; 2] {
        let (w, h) = (self.window.0 as f32, self.window.1 as f32);
        let at = |i: usize| {
            let t = i as f32 / 60.0;
            sample(w * (0.25 + 0.5 * t), h * (0.5 + 0.2 * (t * 7.0).sin()), start + i as f64 * 8.0)
        };
        self.s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
        let mut halfway = Vec::new();
        for i in 1..60 {
            self.s.stroke_add(vec![at(i)]);
            if i % 5 == 0 {
                self.frame();
            }
            if i == 30 {
                self.frame();
                halfway = self.textures();
                if turned {
                    self.turn(0.5);
                }
            }
        }
        self.s.stroke_end(vec![at(60)]);
        self.frame();
        [halfway, self.textures()]
    }
}

fn differs(a: &[Vec<u8>], b: &[Vec<u8>]) -> Vec<(usize, u8)> {
    assert_eq!(a.len(), b.len(), "as many textures");
    a.iter()
        .zip(b)
        .map(|(a, b)| {
            assert_eq!(a.len(), b.len());
            a.iter().zip(b).fold((0, 0), |(n, most), (a, b)| (n + usize::from(a != b), most.max(a.abs_diff(*b))))
        })
        .collect()
}

/// A stroke carried onto a model only where each frame changed it lands on the same texels as one
/// carried on whole each frame, colour, roughness and metalness, byte for byte: while it is drawn,
/// once it is kept, after the model turned under it, after one over it, and undone. With the brush
/// as it comes, a smudge (which changes what is under it) and an eraser; on a model whose faces
/// share texels too, and painting through it.
#[test]
fn a_stroke_carried_where_it_changed_lands_as_one_carried_whole() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    for (name, model) in [("two parts", TWO_PARTS), ("cube", CUBE)] {
        let shown = || Shown::new(&gpu, model, 512, (400, 300));
        let (kept, whole) = (shown(), shown().carried_whole());
        // (each stroke lays roughness and metalness down too)
        for shown in [&kept, &whole] {
            shown.s.studio_begin();
            shown.s.set_studio_setting("roughness_amount".into(), 0.2);
            shown.s.set_studio_setting("metallic_amount".into(), 0.7);
            shown.s.studio_end(true);
        }
        let blank = kept.textures();
        let mut last = blank.clone();
        for (k, (tool, turned, through)) in [
            (crate::ToolKind::Paint, false, false),
            (crate::ToolKind::Paint, true, false),
            (crate::ToolKind::Smudge, false, false),
            (crate::ToolKind::Erase, true, false),
            (crate::ToolKind::Paint, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let wound = [&kept, &whole].map(|shown| {
                shown.s.set_tool(tool);
                shown.s.set_brush_size(0.3);
                shown.s.set_color(0.8, 0.2 * k as f32, 0.3);
                shown.s.shared.lock().scene.as_mut().unwrap().paint_through = through;
                shown.turn(0.2);
                shown.frame();
                shown.wind(k as f64 * 2000.0, turned)
            });
            let [kept_now, whole_now] = &wound;
            for (when, (kept, whole)) in ["halfway", "kept"].iter().zip(kept_now.iter().zip(whole_now)) {
                let differ = differs(kept, whole);
                assert!(differ.iter().all(|d| d.0 == 0), "{name}, {tool:?} {k}, {when}: {differ:?}");
            }
            assert!(differs(&kept_now[1][..1], &last[..1])[0].0 > 100, "{name}, {tool:?} {k} changed the texture");
            last = kept_now[1].clone();
        }
        for shown in [&kept, &whole] {
            for _ in 0..5 {
                let _ = shown.s.undo();
            }
            shown.frame();
            assert_eq!(differs(&shown.textures()[..1], &blank[..1])[0].0, 0, "{name}, undone");
        }
        let (kept, whole) = (kept.textures(), whole.textures());
        assert_eq!(kept.len(), 3, "{name}: the colour, roughness and metalness");
        assert!(differs(&kept, &whole).iter().all(|d| d.0 == 0), "{name}, all undone");
    }
    assert_eq!(gpu.errors(), 0);
}

/// Painting a model with 4096 texel textures draws, a frame, a small part of what it did before:
/// at most a tenth of the texels (the stroke carried on, and the levels it is shown through), and
/// none at all in a frame with nothing new from the pen.
#[test]
fn painting_a_model_draws_only_what_changed_of_its_textures() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let drawn = |shown: &Shown| {
        shown.s.stroke_begin(PointerKind::Stylus, vec![sample(300.0, 400.0, 0.0)]);
        shown.frame();
        let before = shown.texels_drawn();
        for i in 1..=20 {
            shown.s.stroke_add(vec![sample(300.0 + 12.0 * i as f32, 400.0, 16.0 * f64::from(i))]);
            shown.frame();
        }
        let moving = (shown.texels_drawn() - before) / 20;
        shown.frame();
        let before = shown.texels_drawn();
        for _ in 0..5 {
            shown.frame();
        }
        let still = (shown.texels_drawn() - before) / 5;
        shown.s.stroke_end(vec![sample(540.0, 400.0, 400.0)]);
        shown.frame();
        (moving, still)
    };
    let shown = || Shown::new(&gpu, TWO_PARTS, 4096, (1200, 800));
    let now = drawn(&shown());
    let before = drawn(&shown().carried_whole());
    eprintln!(
        "texels drawn a frame: {:.2} M moving, {:.2} M still; before {:.1} M, {:.1} M",
        now.0 as f64 / 1e6,
        now.1 as f64 / 1e6,
        before.0 as f64 / 1e6,
        before.1 as f64 / 1e6
    );
    assert!(now.0 > 0 && now.0 * 10 < before.0, "{now:?} {before:?}");
    assert_eq!(now.1, 0);
    assert_eq!(gpu.errors(), 0);
}

fn quantile(times: &[f64], q: f64) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(((sorted.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or_default()
}

/// What painting a model costs (two parts, 4096 texel textures, a 1600 × 1000 window): a pen at
/// 200 Hz moving 900 px a second in real time, a frame each 60 Hz refresh with the samples there
/// are by then, the GPU waited for. Printed, now and as it was before: each frame's time, how long
/// after a sample its paint was drawn, the frames in a second, and the first frame of a stroke and
/// its last. Run by hand with `--ignored --nocapture` (`WGPU_POWER_PREF=low` for a built-in GPU).
#[test]
#[ignore = "a bench"]
fn model_stroke_bench() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    eprintln!("on {}", gpu.adapter.get_info().name);
    let refresh = Duration::from_micros(16_667);
    for (name, before, size) in
        [("before", true, 0.15), ("now", false, 0.15), ("before, big brush", true, 0.6), ("now, big brush", false, 0.6)]
    {
        let shown = Shown::new(&gpu, TWO_PARTS, 4096, (1600, 1000));
        let shown = if before { shown.carried_whole() } else { shown };
        shown.s.set_brush_size(size);
        for _ in 0..3 {
            shown.frame_done();
        }
        for stroke in 0..3 {
            let at = |ms: f64| {
                let t = ms / 1000.0;
                let (x, y) = (450.0 + 500.0 * t, 500.0 + 150.0 * (t * 5.0).sin());
                sample(x as f32, y as f32, f64::from(stroke) * 5000.0 + ms)
            };
            let begun = Instant::now();
            shown.s.stroke_begin(PointerKind::Stylus, vec![at(0.0)]);
            shown.frame_done();
            let first = begun.elapsed().as_secs_f64() * 1e3;
            let start = Instant::now();
            let (mut fed, mut frames, mut trail) = (0usize, Vec::new(), Vec::new());
            let mut tick = refresh;
            while start.elapsed() < Duration::from_millis(1300) {
                while start.elapsed() < tick {
                    std::thread::yield_now();
                }
                let due = (start.elapsed().as_secs_f64() * 200.0) as usize;
                let samples: Vec<PenSample> = (fed + 1..=due).map(|k| at(k as f64 * 5.0)).collect();
                shown.s.stroke_add(samples);
                frames.push(shown.frame_done().as_secs_f64() * 1e3);
                let done = start.elapsed().as_secs_f64() * 1e3;
                trail.extend((fed + 1..=due).map(|k| done - k as f64 * 5.0));
                fed = due;
                while tick <= start.elapsed() {
                    tick += refresh;
                }
            }
            let took = start.elapsed().as_secs_f64();
            // (the last of them carried on whole as the pen lifts, to tell what lifting costs by itself)
            if stroke == 2 && !before {
                shown.s.shared.lock().scene.as_mut().unwrap().view.as_mut().unwrap().carry_whole_each_time(true);
            }
            let lifted = Instant::now();
            shown.s.stroke_end(vec![]);
            shown.frame_done();
            let last = lifted.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "{name}, stroke {}: frame median {:.1} ms, worst {:.1}; paint behind the pen median {:.1} ms, 95% {:.1}; {:.0} frames a second; first frame {first:.1} ms, lift {last:.1} ms",
                stroke + 1,
                quantile(&frames, 0.5),
                quantile(&frames, 1.0),
                quantile(&trail, 0.5),
                quantile(&trail, 0.95),
                frames.len() as f64 / took,
            );
        }
        let still: Vec<f64> = (0..30).map(|_| shown.frame_done().as_secs_f64() * 1e3).collect();
        eprintln!("{name}: a frame at rest {:.2} ms", quantile(&still, 0.5));
    }
    assert_eq!(gpu.errors(), 0);
}

/// A canvas says where its picture was redrawn since a count of redraws, and that it can't for one
/// it never had.
#[test]
fn a_canvas_says_where_it_was_redrawn_since() {
    use procraft_engine::document::Document;
    use procraft_engine::geom::Vec2;
    use procraft_engine::stroke::Stamp;
    use procraft_gpu::{Canvas, StrokeStyle, StrokeTool};
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let mut doc = Document::new(256, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    let count = canvas.composites();
    assert_eq!(canvas.composited_since(count), Some(Vec::new()));
    assert_eq!(canvas.composited_since(count + 1000), None);
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    let mut dab = |x: f32| {
        canvas.add_stamps(&[Stamp::round(Vec2::new(x, 40.0), 6.0, 1.0)]);
        canvas.render(&gpu, &mut doc, None);
    };
    dab(30.0);
    dab(200.0);
    let parts = canvas.composited_since(count).unwrap();
    let holds = |x: i32| parts.iter().any(|p| !p.intersect(IRect::new(x, 40, x + 1, 41)).is_empty());
    assert!(holds(30) && holds(200), "{parts:?}");
    assert!(parts.iter().all(|p| p.y1 < 80), "{parts:?}");
}
