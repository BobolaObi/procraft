//! Every piece of text the desktop's interface draws, in every language the app ships and at the
//! interface's sizes, held against its room: none may run out of the box it sits in, cross other
//! text or an icon, or be cut across. The walk runs in a process of its own (the app's language is
//! the process's), on a headless GPU; no window opens.
//!
//! `PROCRAFT_FIT_ONLY=de,ta` walks only those languages (English is always walked: what it shows is
//! the design, and a place English already strays at is not counted against the others);
//! `PROCRAFT_FIT_OUT=file` writes every problem found as a tab-separated line;
//! `PROCRAFT_FIT_DUMP=dir` with `PROCRAFT_FIT_PICTURES=view:language:scale,...` draws those frames
//! into `dir`, each problem outlined in red; `PROCRAFT_FIT_ENGLISH=dir` draws every English frame
//! and writes each one's fingerprint into `dir/english.tsv` (and the pictures, with
//! `PROCRAFT_FIT_ENGLISH_PICTURES=1`), to hold one build's English against another's.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use egui::epaint::{ClippedShape, ImageDelta};
use egui::{Pos2, RawInput, TextureId, Vec2};

use super::*;
use crate::fit_audit::{self, Problem};

/// How much further than English a language's text must stray where English already does to
/// count (points).
const SLACK: f32 = 1.0;

/// The interface's sizes (pixels a point), on a screen of [`SCREEN`] pixels.
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];
const SCREEN: (f32, f32) = (1920.0, 1080.0);

/// Each part of the interface the walk shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Bare,
    Actions(usize),
    Adjustments,
    Brushes,
    Layers,
    Colours(crate::colours::Mode),
    Selection,
    Transform,
    Studio(usize),
    Gallery,
    Settings,
    /// Prefs' pages: Pressure and Smoothing, Advanced cursor, Pen buttons.
    Page(crate::actions::Page),
    LayerOptions,
    LayerBlend,
    Adjust(procraft_core::Adjustment),
    CanvasInfo,
    Gestures,
    PdfQuestion,
}

impl View {
    fn name(self) -> String {
        match self {
            View::Bare => "bars".to_owned(),
            View::Actions(tab) => format!("actions-{tab}"),
            View::Adjustments => "adjustments".to_owned(),
            View::Brushes => "brushes".to_owned(),
            View::Layers => "layers".to_owned(),
            View::Colours(mode) => format!("colours-{mode:?}").to_lowercase(),
            View::Selection => "selection".to_owned(),
            View::Transform => "transform".to_owned(),
            View::Studio(page) => format!("studio-{page}"),
            View::Gallery => "gallery".to_owned(),
            View::Settings => "settings".to_owned(),
            View::Page(page) => format!("page-{page:?}").to_lowercase(),
            View::LayerOptions => "layer-options".to_owned(),
            View::LayerBlend => "layer-blend".to_owned(),
            View::Adjust(a) => format!("adjust-{a:?}").to_lowercase(),
            View::CanvasInfo => "canvas-info".to_owned(),
            View::Gestures => "gestures".to_owned(),
            View::PdfQuestion => "pdf-question".to_owned(),
        }
    }
}

fn views() -> Vec<View> {
    use crate::colours::Mode;
    let mut views = vec![View::Bare];
    views.extend((0..7).map(View::Actions));
    views.extend([View::Adjustments, View::Brushes, View::Layers]);
    views.extend([Mode::Disc, Mode::Classic, Mode::Harmony, Mode::Value, Mode::Palettes].map(View::Colours));
    views.extend([View::Selection, View::Transform]);
    views.extend((0..crate::studio::Studio::PAGE_COUNT).map(View::Studio));
    views.extend([View::Gallery, View::Settings]);
    use crate::actions::Page;
    views.extend([Page::Pressure, Page::Cursor, Page::PenButtons].map(View::Page));
    views.extend([View::LayerOptions, View::LayerBlend]);
    use procraft_core::Adjustment as A;
    views.extend(
        [A::Hsb, A::ColorBalance, A::Curves, A::GradientMap, A::GaussianBlur, A::Liquify, A::Clone].map(View::Adjust),
    );
    views.extend([View::CanvasInfo, View::Gestures, View::PdfQuestion]);
    views
}

/// The interface over a canvas, at one size, its frames' shapes kept.
struct Shown {
    ctx: egui::Context,
    ui: Interface,
    input: Input,
    session: Arc<CanvasSession>,
    size: Vec2,
    time: f64,
    gpu: procraft_gpu::Gpu,
    gallery: crate::gallery::Gallery,
    gallery_dir: PathBuf,
    /// Every texture made so far, in order, while pictures are wanted.
    textures: Option<Vec<(TextureId, ImageDelta)>>,
}

impl Shown {
    fn open(gpu: &procraft_gpu::Gpu, scale: f32, keep_textures: bool) -> Shown {
        let size = vec2(SCREEN.0 / scale, SCREEN.1 / scale);
        let session = CanvasSession::new(800, 600);
        session.set_display_scale(scale);
        session.use_gpu(gpu.clone());
        session.show_in(SCREEN.0 as u32, SCREEN.1 as u32);
        // something on the layer, for Transform
        let block = [40, 90, 200, 255].repeat(200 * 150);
        let _ = session.paste(procraft_core::ThumbnailImage { width: 200, height: 150, rgba: block });
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        crate::look::install_fonts_now(&ctx);
        let mut ui = Interface::with_prefs(crate::prefs::Prefs::default());
        ui.opened(&session, scale);
        let dir = std::env::temp_dir().join(format!("procraft-fit-walk-{}-{scale}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = procraft_core::ArtworkStore::open(dir.to_string_lossy().into_owned());
        for name in ["Untitled Artwork", "Portrait study"] {
            let folder = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":48}}}}"#);
            let _ = std::fs::write(std::path::Path::new(&folder).join("artwork.json"), json);
        }
        let gallery = crate::gallery::Gallery::with_store(store);
        Shown {
            ctx,
            ui,
            input: Input::default(),
            session,
            size,
            time: 0.0,
            gpu: gpu.clone(),
            gallery,
            gallery_dir: dir,
            textures: keep_textures.then(Vec::new),
        }
    }

    /// A frame of `view` (each half a second after the last, so what eases in has settled); its
    /// shapes.
    fn frame(&mut self, view: View) -> Vec<ClippedShape> {
        self.time += 0.5;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            ..RawInput::default()
        };
        let Shown { ctx, ui, input, session, gallery, .. } = self;
        let mut output = ctx.clone().run_ui(raw, |egui_ui| match view {
            View::Gallery => {
                ui.style_once(egui_ui.ctx());
                let _ = gallery.show(egui_ui.ctx(), &mut ui.look, &ui.colours);
            }
            View::Settings => {
                ui.style_once(egui_ui.ctx());
                let _ = crate::settings::show(egui_ui.ctx(), &mut ui.prefs);
            }
            _ => ui.show(egui_ui, session, input),
        });
        if let Some(kept) = &mut self.textures {
            for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
                kept.extend(deltas.into_iter().map(|delta| (id, delta)));
            }
        }
        output.textures_delta.clear();
        output.shapes
    }

    /// `view` brought up from nothing open, and settled; its last frame's shapes.
    fn show(&mut self, view: View) -> Vec<ClippedShape> {
        let ui = &mut self.ui;
        ui.open = None;
        ui.selection.on = false;
        ui.transform.on = false;
        ui.studio.open = false;
        ui.actions_panel.closed();
        ui.layers.forget();
        ui.canvas_info = None;
        ui.gesture_controls.open = false;
        ui.pdf_alert = Default::default();
        if self.session.adjustment_shown().adjustment.is_some() {
            self.session.adjustment_end(false);
        }
        self.frame(View::Bare);
        let ui = &mut self.ui;
        match view {
            View::Bare | View::Gallery | View::Settings => {}
            View::Actions(tab) => {
                ui.open = Some(Popover::Actions);
                ui.actions_panel.show_tab(tab);
            }
            View::Adjustments => ui.open = Some(Popover::Adjustments),
            View::Brushes => ui.open = Some(Popover::Brushes),
            View::Layers => ui.open = Some(Popover::Layers),
            View::Colours(mode) => {
                ui.open = Some(Popover::Colour);
                ui.colours.mode = mode;
            }
            View::Selection => ui.selection.open(&self.session),
            View::Transform => {
                let _ = ui.transform.begin(&self.session);
            }
            View::Studio(page) => {
                ui.studio.begin(&self.ctx, &self.session, None);
                ui.studio.show_page(page);
            }
            View::Page(page) => {
                ui.open = Some(Popover::Actions);
                ui.actions_panel.show_page(page);
            }
            View::LayerOptions | View::LayerBlend => {
                ui.open = Some(Popover::Layers);
                let current = self.session.layers().into_iter().find(|l| l.current).map(|l| l.id);
                if let Some(id) = current {
                    if view == View::LayerOptions {
                        ui.layers.open_options(id);
                    } else {
                        ui.layers.open_blend(id);
                    }
                }
            }
            View::Adjust(a) => ui.start_adjustment(&self.session, a),
            View::CanvasInfo => {
                let (lapse, video) = (ui.time_lapse.info(), ui.time_lapse.settings());
                ui.canvas_info = Some(crate::canvas_info::CanvasInfo::new(&self.session, None, lapse, video));
            }
            View::Gestures => ui.gesture_controls.open = true,
            View::PdfQuestion => {
                // whole at once (it comes in by the clock)
                ui.pdf_alert.ask(crate::alert::pdf_quality());
                ui.pdf_alert.reopen();
            }
        }
        for _ in 0..4 {
            self.frame(view);
        }
        // what the last frame drew smaller or cut short, alone
        let _ = crate::look::take_fitted();
        self.frame(view)
    }

    /// `shapes` drawn as the window draws them, `outlined` in red; the picture.
    fn picture(&self, shapes: Vec<ClippedShape>, outlined: &[Rect]) -> Option<image::RgbaImage> {
        use procraft_gpu::wgpu;
        let textures = self.textures.as_ref()?;
        let scale = self.ctx.pixels_per_point();
        let size = [SCREEN.0 as u32, SCREEN.1 as u32];
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let gpu = &self.gpu;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fit walk"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        for (id, delta) in textures {
            renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
        }
        let jobs = self.ctx.tessellate(shapes, scale);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale };
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fit") });
        let uploads = renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fit walk"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
        let pixels = procraft_gpu::read_texture(gpu, &target, size[0], size[1]).ok()?;
        let mut picture = image::RgbaImage::from_raw(size[0], size[1], pixels)?;
        for r in outlined {
            let r = Rect::from_min_max(r.min * scale, r.max * scale).expand(1.0);
            let (x0, y0) = (r.left().max(0.0) as u32, r.top().max(0.0) as u32);
            let (x1, y1) = ((r.right() as u32).min(size[0] - 1), (r.bottom() as u32).min(size[1] - 1));
            for x in x0..=x1 {
                for y in [y0, y1] {
                    picture.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
                }
            }
            for y in y0..=y1 {
                for x in [x0, x1] {
                    picture.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
                }
            }
        }
        Some(picture)
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.gallery_dir);
    }
}

/// One problem found: where, in which language and at which size.
struct Found {
    view: String,
    language: String,
    scale: f32,
    problem: Problem,
}

/// The walk: every view, in every language (English first), at every size; the problems the
/// languages have that English hasn't at the same place, and how many pieces of text were looked
/// at.
fn walk(
    languages: &[String],
    pictures: &[(String, String, f32)],
    dump: Option<&std::path::Path>,
    english_dir: Option<&std::path::Path>,
) -> (Vec<Found>, usize) {
    let Ok(gpu) = procraft_gpu::Gpu::headless() else {
        println!("skipped: no GPU");
        return (Vec::new(), 0);
    };
    let views = views();
    // English's places that stray already, and how far: the design, not the words (another
    // language counts there only where it strays further)
    let mut english: HashMap<(String, u32, String), f32> = HashMap::new();
    let mut english_found = Vec::new();
    let mut english_texts = String::new();
    let (mut found, mut looked) = (Vec::new(), 0);
    let mut prints = String::new();
    // each language's text drawn smaller, and cut short (each piece once)
    let mut fitted: BTreeMap<String, (HashSet<String>, HashSet<String>)> = BTreeMap::new();
    for language in languages {
        procraft_core::configure_app_language(vec![language.clone()]);
        for scale in SCALES {
            let wanted: Vec<&String> =
                pictures.iter().filter(|(_, l, s)| l == language && *s == scale).map(|(v, _, _)| v).collect();
            let fingerprints = english_dir.is_some() && language == "en";
            let mut shown = Shown::open(&gpu, scale, fingerprints || dump.is_some() && !wanted.is_empty());
            for &view in &views {
                let shapes = shown.show(view);
                let fits = fitted.entry(language.clone()).or_default();
                for (words, cut) in crate::look::take_fitted() {
                    if cut {
                        fits.1.insert(words)
                    } else {
                        fits.0.insert(words)
                    };
                }
                let frame = fit_audit::read(&shown.ctx, &shapes);
                looked += frame.texts.len();
                let name = view.name();
                let problems = frame.problems(fit_audit::screen(shown.size));
                let key = |p: &Problem| (name.clone(), scale.to_bits(), p.place());
                let mut outlined = Vec::new();
                for problem in problems {
                    if language == "en" {
                        let by = english.entry(key(&problem)).or_insert(0.0);
                        *by = by.max(problem.by);
                        english_found.push(Found { view: name.clone(), language: language.clone(), scale, problem });
                        continue;
                    }
                    if english.get(&key(&problem)).is_some_and(|by| problem.by <= by + SLACK) {
                        continue;
                    }
                    outlined.push(problem.ink);
                    found.push(Found { view: name.clone(), language: language.clone(), scale, problem });
                }
                if fingerprints
                    && let Some(dir) = english_dir
                    && let Some(picture) = shown.picture(shapes.clone(), &[])
                {
                    // FNV-1a over the pixels
                    let print = picture
                        .as_raw()
                        .iter()
                        .fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
                    let _ = writeln!(prints, "{name}\t{}\t{print:016x}", (scale * 100.0) as u32);
                    for t in &frame.texts {
                        let r = t.ink;
                        let _ = writeln!(
                            english_texts,
                            "{name}\t{}\t{}\t{:.1} {:.1} {:.1} {:.1}",
                            (scale * 100.0) as u32,
                            t.words,
                            r.left(),
                            r.top(),
                            r.right(),
                            r.bottom()
                        );
                    }
                    if std::env::var_os("PROCRAFT_FIT_ENGLISH_PICTURES").is_some() {
                        let _ = picture.save(dir.join(format!("{name}-en-{}.png", (scale * 100.0) as u32)));
                    }
                }
                if let Some(dir) = dump
                    && wanted.contains(&&name)
                    && let Some(picture) = shown.picture(shapes, &outlined)
                {
                    let path = dir.join(format!("{name}-{language}-{}.png", (scale * 100.0) as u32));
                    let _ = picture.save(&path);
                    println!("drew {}", path.display());
                }
            }
        }
        if language == "en" {
            println!("English strays already at {} places (the design: not counted)", english.len());
            let (smaller, cut) = fitted.get(language).cloned().unwrap_or_default();
            println!("English text drawn smaller: {smaller:?}; cut short: {cut:?}");
            if let Some(dir) = english_dir {
                let _ = std::fs::write(dir.join("english.tsv"), &prints);
                let _ = std::fs::write(dir.join("english-text.tsv"), &english_texts);
                let _ = std::fs::write(dir.join("english-strays.tsv"), table(&english_found));
            }
        }
    }
    procraft_core::configure_app_language(vec!["en".to_owned()]);
    for (language, (smaller, cut)) in &fitted {
        println!("{language}: {} pieces of text drawn smaller, {} cut short {cut:?}", smaller.len(), cut.len());
    }
    (found, looked)
}

/// The `n` worst places found (each part of the interface once): view, language and size.
fn worst(found: &[Found], n: usize) -> Vec<(String, String, f32)> {
    let mut by: Vec<(f32, &Found)> = found.iter().map(|f| (f.problem.by, f)).collect();
    by.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut chosen: Vec<(String, String, f32)> = Vec::new();
    for (_, f) in by {
        if chosen.len() < n && !chosen.iter().any(|(view, _, _)| *view == f.view) {
            chosen.push((f.view.clone(), f.language.clone(), f.scale));
        }
    }
    chosen
}

/// `places` (view, language, size) drawn into `dir`, each problem outlined in red.
fn draw(places: &[(String, String, f32)], dir: &std::path::Path) {
    let Ok(gpu) = procraft_gpu::Gpu::headless() else { return };
    for (name, language, scale) in places {
        let Some(view) = views().into_iter().find(|v| v.name() == *name) else { continue };
        procraft_core::configure_app_language(vec![language.clone()]);
        let mut shown = Shown::open(&gpu, *scale, true);
        let shapes = shown.show(view);
        let problems = fit_audit::read(&shown.ctx, &shapes).problems(fit_audit::screen(shown.size));
        let outlined: Vec<Rect> = problems.iter().map(|p| p.ink).collect();
        if let Some(picture) = shown.picture(shapes, &outlined) {
            let path = dir.join(format!("{name}-{language}-{}.png", (scale * 100.0) as u32));
            let _ = picture.save(&path);
            println!("drew {}", path.display());
        }
    }
    procraft_core::configure_app_language(vec!["en".to_owned()]);
}

/// The languages walked: English, then each the app can be shown in (`only`'s, if given).
fn languages(only: Option<&str>) -> Vec<String> {
    let wanted: Option<Vec<&str>> = only.map(|o| o.split(',').map(str::trim).filter(|t| !t.is_empty()).collect());
    let mut tags = vec!["en".to_owned()];
    for choice in procraft_core::language_choices() {
        if choice.tag != "en" && wanted.as_ref().is_none_or(|w| w.contains(&choice.tag.as_str())) {
            tags.push(choice.tag);
        }
    }
    tags
}

/// The table of what was found: each place and language, how far over at its worst.
fn table(found: &[Found]) -> String {
    let mut worst: BTreeMap<(String, String, String), (f32, f32, String)> = BTreeMap::new();
    for f in found {
        let kind = match &f.problem.fault {
            fit_audit::Fault::OutOfBox(_) => "out of its box".to_owned(),
            fit_audit::Fault::Crosses(other) => format!("crosses \u{201c}{other}\u{201d}"),
            fit_audit::Fault::OverIcon => "over an icon".to_owned(),
            fit_audit::Fault::Cut => "cut".to_owned(),
        };
        let at = (f.view.clone(), f.language.clone(), format!("{} ({kind})", f.problem.words));
        let entry = worst.entry(at).or_insert((0.0, f.scale, String::new()));
        if f.problem.by > entry.0 {
            *entry = (f.problem.by, f.scale, kind);
        }
    }
    let mut lines: Vec<_> = worst.into_iter().collect();
    lines.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    let mut out = String::new();
    for ((view, language, words), (by, scale, _)) in lines {
        let _ = writeln!(out, "{view}\t{language}\t{:.0}%\t{by:.1}\t{words}", scale * 100.0);
    }
    out
}

/// The walk, in this process (run by [`every_piece_of_text_keeps_to_its_room_in_every_language`]
/// in a process of its own).
#[test]
#[ignore = "run in a process of its own by every_piece_of_text_keeps_to_its_room_in_every_language"]
fn fit_walk() {
    if std::env::var_os("PROCRAFT_FIT_WALK").is_none() {
        return;
    }
    let only = std::env::var("PROCRAFT_FIT_ONLY").ok();
    let languages = languages(only.as_deref());
    let dump = std::env::var_os("PROCRAFT_FIT_DUMP").map(PathBuf::from);
    let pictures: Vec<(String, String, f32)> = std::env::var("PROCRAFT_FIT_PICTURES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|p| {
            let mut parts = p.split(':');
            let (view, language, scale) = (parts.next()?, parts.next()?, parts.next()?);
            Some((view.to_owned(), language.to_owned(), scale.parse::<f32>().ok()? / 100.0))
        })
        .collect();
    let english = std::env::var_os("PROCRAFT_FIT_ENGLISH").map(PathBuf::from);
    let started = Instant::now();
    let (found, looked) = walk(&languages, &pictures, dump.as_deref(), english.as_deref());
    let table = table(&found);
    if let Ok(out) = std::env::var("PROCRAFT_FIT_OUT") {
        let mut all = String::new();
        for f in &found {
            let _ = writeln!(
                all,
                "{}\t{}\t{:.0}\t{:?}\t{:.1}\t{}\t{:?}",
                f.view,
                f.language,
                f.scale * 100.0,
                f.problem.place(),
                f.problem.by,
                f.problem.words,
                f.problem.ink
            );
        }
        let _ = std::fs::write(&out, all);
        let _ = std::fs::write(format!("{out}.table"), &table);
    }
    if let Some(dir) = dump.as_deref()
        && let Some(n) = std::env::var("PROCRAFT_FIT_WORST").ok().and_then(|n| n.parse::<usize>().ok())
    {
        let places = worst(&found, n);
        let named: Vec<String> =
            places.iter().map(|(v, l, s)| format!("{v}:{l}:{}", (s * 100.0).round() as u32)).collect();
        println!("worst: {}", named.join(","));
        draw(&places, dir);
    }
    let places: HashSet<(&str, &str)> = found.iter().map(|f| (f.view.as_str(), f.problem.words.as_str())).collect();
    println!(
        "walked {} languages x {} sizes x {} views in {:.0} s: {looked} pieces of text, {} problems, {} places",
        languages.len(),
        SCALES.len(),
        views().len(),
        started.elapsed().as_secs_f64(),
        found.len(),
        places.len()
    );
    for line in table.lines().take(60) {
        println!("  {line}");
    }
    assert!(found.is_empty(), "{} pieces of text run out of their room or cross others", found.len());
}

/// Every piece of text of every part of the interface walked, in every shipped language and at
/// 100, 125 and 150 %, keeps to its box, crosses no other text or icon and is cut by nothing.
#[test]
fn every_piece_of_text_keeps_to_its_room_in_every_language() {
    let Ok(me) = std::env::current_exe() else { return };
    let output = std::process::Command::new(me)
        .args(["--exact", "ui::fit_walk::fit_walk", "--ignored", "--nocapture", "--test-threads=1"])
        .env("PROCRAFT_FIT_WALK", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    println!("{said}");
    eprintln!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "the walk found text out of its room");
    assert!(said.contains("walked ") || said.contains("skipped: no GPU"), "the walk didn't run");
}
