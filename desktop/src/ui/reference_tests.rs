//! Krita's reference pictures in the desktop's own window, from the plugin the app comes with: picked,
//! laid round the canvas, selected with the pointer and changed on the plugin's panel. Drawn on a
//! headless GPU as the window draws it, the interface over the canvas; no window opens.
//!
//! `PROCRAFT_DUMP=dir` writes the two pictures it takes; `PROCRAFT_REFERENCES=dir` has it load the set
//! `set.krf` in that folder rather than lay plain pictures, over the sketch `canvas.png` in it, and
//! pick the picture at `PROCRAFT_PICK=x,y` of the window.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Pos2, RawInput};
use procraft_core::{PickedFile, PluginPick, PluginPickFrom, PluginPlatform, PluginRequest, PluginResponse, Plugins};
use procraft_gpu::wgpu;

use super::*;

const KRITA: &str = "io.github.artcraftandroid.krita-brushes";
const SIZE: (u32, u32) = (1920, 1200);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// An app whose pickers the test answers.
#[derive(Default)]
struct Platform(Mutex<Vec<(u64, PluginPick)>>);

impl PluginPlatform for Platform {
    fn wake(&self) {}
    fn fetch(&self, _: PluginRequest) -> PluginResponse {
        PluginResponse { status: 0, headers: Vec::new(), body: Vec::new(), error: Some("none".into()) }
    }
    fn pick_file(&self, _: String, request: u64, pick: PluginPick) -> bool {
        self.0.lock().unwrap().push((request, pick));
        true
    }
    fn save_file(&self, _: String, _: u64, _: String, _: String) -> bool {
        false
    }
    fn pick_folder(&self, _: String, _: u64) -> bool {
        false
    }
}

/// The window over a canvas, its canvas and interface drawn into one picture.
pub(super) struct Shot {
    gpu: procraft_gpu::Gpu,
    ctx: egui::Context,
    pub(super) ui: Interface,
    input: Input,
    pub(super) session: Arc<CanvasSession>,
    renderer: egui_wgpu::Renderer,
    target: wgpu::Texture,
    time: f64,
}

impl Shot {
    pub(super) fn open(plugins: Arc<Plugins>, canvas: (u32, u32)) -> Option<Shot> {
        let gpu = procraft_gpu::Gpu::headless().map_err(|e| eprintln!("skipped: {e}")).ok()?;
        let session = CanvasSession::new(canvas.0, canvas.1);
        session.set_display_scale(1.0);
        session.use_gpu(gpu.clone());
        session.show_in(SIZE.0, SIZE.1);
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut ui = Interface::with_prefs(crate::prefs::Prefs::default());
        ui.prefs.plugins = plugins;
        // (the plugins ask the test's platform, not the desktop's own)
        ui.plugins_platform = true;
        ui.opened(&session, 1.0);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let renderer = egui_wgpu::Renderer::new(&gpu.device, FORMAT, egui_wgpu::RendererOptions::default());
        Some(Shot { gpu, ctx, ui, input: Input::default(), session, renderer, target, time: 0.0 })
    }

    /// A frame as the window shows one: the canvas, then the interface over it.
    fn frame(&mut self) {
        self.time += 0.25;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIZE.0 as f32, SIZE.1 as f32))),
            time: Some(self.time),
            ..RawInput::default()
        };
        // (as the app's loop does when a plugin wakes it)
        self.session.use_plugins(Arc::clone(&self.ui.prefs.plugins));
        let Shot { ctx, ui, input, session, .. } = &mut *self;
        let mut output = ctx.clone().run_ui(raw, |egui_ui| ui.show(egui_ui, session, input));
        for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
            for delta in deltas {
                self.renderer.update_texture(&self.gpu.device, &self.gpu.queue, id, &delta);
            }
        }
        output.textures_delta.clear();
        let view = self.target.create_view(&Default::default());
        self.session.draw(&view, FORMAT, SIZE, procraft_engine::profile::Profile::Srgb, Instant::now());
        self.gpu.flush();
        let jobs = self.ctx.tessellate(output.shapes, 1.0);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [SIZE.0, SIZE.1], pixels_per_point: 1.0 };
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let uploads = self.renderer.update_buffers(&self.gpu.device, &self.gpu.queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("interface"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        self.gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
    }

    /// Frames until `ok`, which a plugin's thread or the pictures' makes so.
    pub(super) fn until(&mut self, what: &str, mut ok: impl FnMut(&mut Shot) -> bool) {
        let started = Instant::now();
        while !ok(self) {
            assert!(started.elapsed() < Duration::from_secs(30), "waited too long for: {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        // and what eases in settles, a window that fades with it
        let settling = Instant::now();
        while settling.elapsed() < crate::window_fade::FADE + Duration::from_millis(50) {
            self.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn picture(&self) -> image::RgbaImage {
        let px = procraft_gpu::read_texture(&self.gpu, &self.target, SIZE.0, SIZE.1).unwrap();
        image::RgbaImage::from_raw(SIZE.0, SIZE.1, px).unwrap()
    }

    pub(super) fn keep(&self, name: &str) {
        if let Some(dir) = std::env::var_os("PROCRAFT_DUMP") {
            let path = std::path::Path::new(&dir).join(name);
            self.picture().save(&path).unwrap();
            println!("drew {}", path.display());
        }
    }
}

fn file(path: &std::path::Path) -> PickedFile {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    PickedFile { name, path: path.to_string_lossy().into_owned(), width: 0, height: 0 }
}

/// Twelve plain pictures to lay.
fn pictures(dir: &std::path::Path) -> Vec<PickedFile> {
    (0..12_u32)
        .map(|i| {
            let (w, h) = (300 + i * 17 % 120, 240 + i * 31 % 160);
            let path = dir.join(format!("{i:02}.png"));
            let shade = [(60 + i * 15) as u8, (200 - i * 13) as u8, 120, 255];
            image::RgbaImage::from_pixel(w, h, image::Rgba(shade)).save(&path).unwrap();
            file(&path)
        })
        .collect()
}

/// Whether the panel has what is picked to change.
fn has_opacity(plugins: &Plugins) -> bool {
    let rows = plugins.panel().map(|p| p.rows).unwrap_or_default();
    rows.iter().any(|r| matches!(r, procraft_core::PanelRow::Slider { label, .. } if label == "Opacity"))
}

/// The row that picks all or none.
fn select_row(plugins: &Plugins) -> u32 {
    let rows = plugins.panel().map(|p| p.rows).unwrap_or_default();
    let at = rows.iter().position(|r| matches!(r, procraft_core::PanelRow::Buttons { label, .. } if label == "Select"));
    at.unwrap() as u32
}

#[test]
fn krita_s_reference_pictures_are_picked_laid_round_the_canvas_and_changed_on_their_panel() {
    let dir = std::env::temp_dir().join(format!("procraft-reference-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let plugins = Plugins::with_bundled(dir.join("plugins").to_string_lossy().into_owned());
    let platform = Arc::new(Platform::default());
    plugins.use_platform(Arc::clone(&platform) as Arc<dyn PluginPlatform>);
    assert!(plugins.set_restricted(false));
    let Some(mut shot) = Shot::open(Arc::clone(&plugins), (1400, 1000)) else { return };
    let given = std::env::var_os("PROCRAFT_REFERENCES").map(std::path::PathBuf::from);
    if let Some(Ok(sketch)) = given.as_ref().map(|d| image::open(d.join("canvas.png"))) {
        let sketch = sketch.to_rgba8();
        let (width, height) = sketch.dimensions();
        let _ = shot.session.paste(procraft_core::ThumbnailImage { width, height, rgba: sketch.into_raw() });
    }
    // on, with its brushes alone: nothing of the pictures is offered until its switch
    let command = format!("{KRITA}:references");
    let offered = |p: &Plugins| p.commands().iter().any(|c| c.name == command);
    assert!(plugins.set_on(KRITA.into(), true));
    shot.until("it runs", |s| s.ui.prefs.plugins.plugins().iter().any(|p| p.id == KRITA && p.on));
    assert!(!offered(&plugins));
    // (its card has the switch once it has started)
    shot.until("the switch", |s| s.ui.prefs.plugins.set_switch(format!("{KRITA}.references"), true));
    shot.until("the command", |s| offered(&s.ui.prefs.plugins));
    assert!(plugins.run_command(command.clone(), String::new()));
    shot.until("the panel", |s| s.ui.prefs.plugins.panel().is_some_and(|p| p.title == "Reference pictures"));
    assert!(shot.session.arranging_pictures());

    // Add's second button: photos, as many as are picked; or the set's Load
    let rows = |s: &Shot| s.ui.prefs.plugins.panel().map_or(0, |p| p.rows.len());
    let few = rows(&shot);
    let touched = |row: usize, value: f32| plugins.panel_touched(row as u32, value, Arc::clone(&shot.session));
    assert!(if given.is_some() { touched(few - 1, 0.0) } else { touched(0, 1.0) });
    shot.until("the picker", |_| !platform.0.lock().unwrap().is_empty());
    let (request, pick) = platform.0.lock().unwrap().remove(0);
    let files = match &given {
        Some(dir) => {
            assert_eq!((pick.from, &*pick.accept), (PluginPickFrom::Files, &[".krf".to_owned()][..]));
            vec![file(&dir.join("set.krf"))]
        }
        None => {
            assert_eq!((pick.from, pick.many, pick.most_side), (PluginPickFrom::Photos, true, Some(2048)));
            pictures(&dir.join("in"))
        }
    };
    plugins.files_picked(KRITA.into(), request, files);
    shot.until("the pictures", |s| rows(s) > few);
    if given.is_some() {
        let middle = (SIZE.0 as f32 / 2.0, SIZE.1 as f32 / 2.0);
        shot.session.view_gesture(middle.0, middle.1, 0.0, 30.0, 0.5, 0.0);
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1500) {
        shot.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    // the panel closed: they stay up, and touches paint again
    plugins.close_panel();
    shot.until("the touches given back", |s| !s.session.arranging_pictures());
    shot.keep("references-round-the-canvas.png");
    let with = shot.picture();

    // open again, one picked with the pointer: its box, and its rows on the panel
    assert!(plugins.run_command(command, String::new()));
    shot.until("arranging", |s| s.session.arranging_pictures() && s.ui.prefs.plugins.panel().is_some());
    let bare = rows(&shot);
    plugins.panel_touched(select_row(&plugins), 1.0, Arc::clone(&shot.session));
    shot.until("none picked", |s| rows(s) < bare || !has_opacity(&s.ui.prefs.plugins));
    let asked = std::env::var("PROCRAFT_PICK").ok();
    let asked = asked.as_ref().and_then(|p| p.split_once(',')).map(|(x, y)| [x.parse().unwrap(), y.parse().unwrap()]);
    // where the window shows a picture: tapped from the right on, clear of the panel
    let spots = asked.into_iter().chain((1..12).flat_map(|i| (2..10).map(move |j| [1900 - i * 60, j * 110])));
    let mut clock = 9_000_000.0;
    let spot = spots.into_iter().find(|at: &[u32; 2]| {
        let sample = |t: f64| procraft_core::PenSample {
            x: at[0] as f32,
            y: at[1] as f32,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: t,
            roll: 0.0,
        };
        clock += 5000.0;
        shot.session.touch_down(1, procraft_core::PointerKind::Mouse, vec![sample(clock)]);
        shot.session.touch_up(1, vec![sample(clock + 60.0)]);
        for _ in 0..12 {
            shot.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        has_opacity(&plugins)
    });
    let spot = spot.expect("a picture on the window");
    for _ in 0..8 {
        shot.frame();
    }
    shot.keep("references-one-selected.png");
    let selected = shot.picture();
    assert!(with.as_raw() != selected.as_raw());

    // hidden from the pen's command: gone from the window, and back
    plugins.close_panel();
    shot.until("the touches given back", |s| !s.session.arranging_pictures());
    let toggle = format!("{KRITA}:references-toggle");
    let shown = *with.get_pixel(spot[0], spot[1]);
    assert!(plugins.run_command(toggle.clone(), String::new()));
    shot.until("them hidden", |s| *s.picture().get_pixel(spot[0], spot[1]) != shown);
    assert!(plugins.run_command(toggle, String::new()));
    shot.until("them back", |s| *s.picture().get_pixel(spot[0], spot[1]) == shown);
    drop(shot);
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}
