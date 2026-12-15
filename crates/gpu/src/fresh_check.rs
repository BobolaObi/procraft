//! Whether a GPU's new textures come out as they are written (see `stale.rs`): checked as a device
//! is made, where new textures aren't cleared as they are made already.
//!
//! On an Adreno 610's OpenGL ES (an OPPO CPH2727, 2026-12) the Water Pen left square blocks of
//! white, blue, black and yellow over and beside its strokes, though the check of smudge windows
//! (`canvas/window_check.rs`) had found them sound. Paint laid in place keeps each tile of its layer
//! it reaches as it was, copied whole into a new texture (so wgpu doesn't clear it first), and puts
//! tiles back as its tip laid in place comes off each frame and as it goes back over its end. The
//! blocks look like those of #386, #485 and a GeForce GT 710's: a copy into a new texture that left
//! parts of it holding what its memory held before, here where the layer was clear (the PC's
//! drivers write all of such a copy: it shows there only as a test makes it, see `stale.rs`). Adreno
//! GPUs on OpenGL ES clear each new texture as it is made, by their name (`stale::starts_stale`).
//!
//! So where new textures aren't cleared (tablets and phones), a few are tried as the device is
//! made: made where others were just filled with a loud colour and let go, so that they may well
//! take those's memory, they are given a picture with clear parts whole, copied from a texture into
//! some and uploaded into the others, and read back. A texel that isn't as written has every new
//! texture cleared as it is made from then on, as on a computer. A check that can't be made does
//! the same (for that run).
//!
//! Whether memory let go is taken again at once is the driver's to say, so a check may find nothing
//! on a GPU that a later one catches: what it finds wrong is kept between runs, in the app's own
//! folder beside the canvases' kept pipelines (see `kept.rs`), for the GPU and driver it was found
//! on, and a later start clears new textures there without checking. A check that finds them as
//! written is made again at the next start. A driver updated has it checked again.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::{Gpu, GpuError};

/// The side of the check's textures: a thin brush's tiles' (`canvas/smudge.rs`).
const SIDE: u32 = 256;
/// How many textures the picture is copied into, and how many it is uploaded into; twice as many
/// are filled and let go first.
const EACH: usize = 2;
/// The format of the check's textures: the layers' and their tiles'.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// What the textures let go first are filled with: what a stale texel would read.
const LOUD: wgpu::Color = wgpu::Color { r: 0.1, g: 0.9, b: 0.3, a: 0.8 };
/// The file in the app's own folder that the GPUs found so are kept in (see the module's note): a
/// line each, its [`kept_key`].
const KEPT_FILE: &str = "fresh_textures.txt";
/// How many GPUs and drivers the file keeps, the latest first.
const KEPT_MOST: usize = 8;

/// What the check found: how many texels of the copies and of the uploads (each [`SIDE`] squared
/// times [`EACH`]) didn't come out as written.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreshFound {
    pub copied: usize,
    pub uploaded: usize,
}

impl FreshFound {
    /// Whether all of them came out as written.
    pub fn as_written(self) -> bool {
        self.copied == 0 && self.uploaded == 0
    }
}

impl Gpu {
    /// Has this device's new textures cleared as they are made where they come out holding what
    /// their memory held, as found now or by an earlier run kept in `kept_in` (see the module's
    /// note): as a device is made, where they aren't cleared already.
    pub(crate) fn settle_fresh_textures(&self, kept_in: Option<&Path>) {
        if self.stale_textures() == crate::StaleTextures::Cleared {
            return;
        }
        let key = kept_key(&self.adapter.get_info());
        let file = kept_in.map(|dir| dir.join(KEPT_FILE));
        if file.as_deref().is_some_and(|file| kept(file, &key)) {
            log::info!(
                "new textures are cleared as they are made on this GPU, as an earlier run found them holding what \
                 their memory held (not checked again)"
            );
            self.clear_new_textures_from_now();
            return;
        }
        let started = Instant::now();
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.check_fresh_textures()));
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let all = SIDE as usize * SIDE as usize * EACH;
        match found {
            Ok(Ok(found)) if found.as_written() => {
                log::info!(
                    "new textures come out as written on this GPU, copied into and uploaded (checked in {ms:.1} ms)"
                );
            }
            Ok(Ok(FreshFound { copied, uploaded })) => {
                log::warn!(
                    "new textures come out holding what their memory held on this GPU ({copied} of {all} texels copied \
                     in, {uploaded} of {all} uploaded): each is cleared as it is made (checked in {ms:.1} ms)"
                );
                self.clear_new_textures_from_now();
                if let Some(file) = file
                    && let Err(e) = keep(&file, &key)
                {
                    log::warn!("what the new textures' check found couldn't be kept for later runs: {e}");
                }
            }
            Ok(Err(e)) => {
                log::warn!(
                    "new textures couldn't be checked on this GPU: {e}: each is cleared as it is made (in {ms:.1} ms)"
                );
                self.clear_new_textures_from_now();
            }
            Err(panic) => {
                log::warn!(
                    "new textures couldn't be checked on this GPU (it panicked: {}): each is cleared as it is made (in \
                     {ms:.1} ms)",
                    crate::panic_message(panic.as_ref())
                );
                self.clear_new_textures_from_now();
            }
        }
    }

    /// [`Gpu::settle_fresh_textures`] with what is found kept in `dir` (none: not kept). For tests.
    #[doc(hidden)]
    pub fn settle_fresh_textures_in(&self, dir: Option<PathBuf>) {
        self.settle_fresh_textures(dir.as_deref());
    }

    /// Checks now whether this device's new textures come out as written (see the module's note),
    /// on any GPU, as it makes them now (for tests: cleared or not, made as a stale GPU's or not),
    /// without keeping what it finds or clearing them.
    #[doc(hidden)]
    pub fn check_fresh_textures(&self) -> Result<FreshFound, GpuError> {
        let device = &self.device;
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let size = wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 };
        // (as the canvas makes its layers and their tiles)
        let desc = |label| wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let cleared = |encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, colour| {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fresh textures' check"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(colour), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
        };
        let picture = picture();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIDE * 4), rows_per_image: None };
        let given = || -> Result<(Vec<wgpu::Texture>, Vec<wgpu::Texture>), GpuError> {
            // memory filled and let go, for the new textures to take
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fresh textures' check") });
            let filled: Vec<wgpu::Texture> =
                (0..2 * EACH).map(|_| self.texture(&desc("fresh textures' check filled"))).collect();
            for texture in &filled {
                cleared(&mut encoder, texture, LOUD);
            }
            // the picture, cleared by drawing first: what an upload into it leaves out stays clear
            let source = self.texture(&desc("fresh textures' check picture"));
            cleared(&mut encoder, &source, wgpu::Color::TRANSPARENT);
            self.queue.submit([encoder.finish()]);
            drop(filled);
            self.wait()?;
            self.write_texture(source.as_image_copy(), &picture, layout, size);
            // new textures given the picture whole: copied into some, uploaded into the others
            let made = |label| (0..EACH).map(|_| self.texture(&desc(label))).collect::<Vec<_>>();
            let (copied, uploaded) = (made("fresh textures' check copy"), made("fresh textures' check upload"));
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fresh textures' check") });
            for texture in &copied {
                self.copy_texture_to_texture(&mut encoder, source.as_image_copy(), texture.as_image_copy(), size);
            }
            self.queue.submit([encoder.finish()]);
            for texture in &uploaded {
                self.write_texture(texture.as_image_copy(), &picture, layout, size);
            }
            Ok((copied, uploaded))
        };
        let given = given();
        let internal = pollster::block_on(internal.pop());
        let invalid = pollster::block_on(invalid.pop());
        let memory = pollster::block_on(memory.pop());
        if let Some(e) = internal.or(invalid).or(memory) {
            return Err(GpuError::Failed(e.to_string()));
        }
        let (copied, uploaded) = given?;
        // all read back in one wait
        let reads: Vec<_> = copied.iter().chain(&uploaded).map(|t| crate::start_reading(self, t, SIDE, SIDE)).collect();
        let mut off = Vec::with_capacity(reads.len());
        for read in reads {
            let pixels = read.pixels()?;
            if pixels.len() != picture.len() {
                return Err(GpuError::Readback(format!("{} bytes read back of {}", pixels.len(), picture.len())));
            }
            let texels = pixels.as_chunks::<4>().0.iter().zip(picture.as_chunks::<4>().0);
            off.push(texels.filter(|(a, b)| a != b).count());
        }
        let (copies, uploads) = off.split_at(EACH.min(off.len()));
        Ok(FreshFound { copied: copies.iter().sum(), uploaded: uploads.iter().sum() })
    }
}

/// The check's picture, rows top to bottom: squares of 16 pixels, every other one clear and the
/// others each texel a colour of its own (none clear, none the loud colour).
fn picture() -> Vec<u8> {
    let side = SIDE as usize;
    let mut rgba = vec![0u8; side * side * 4];
    for (i, texel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % side, i / side);
        if (x / 16 + y / 16) % 2 == 1 {
            *texel = [(x % 251) as u8 | 1, (y % 241) as u8 | 1, ((x + y) % 239) as u8 | 1, 255];
        }
    }
    rgba
}

/// What a GPU found so is kept under between runs (see the module's note): its backend, name,
/// maker and model, and driver, as `info` tells them. One line.
fn kept_key(info: &wgpu::AdapterInfo) -> String {
    format!(
        "{:?} {} {:04x}:{:04x} {} {}",
        info.backend, info.name, info.vendor, info.device, info.driver, info.driver_info
    )
    .replace(['\n', '\r', '\t'], " ")
}

/// Whether `file` keeps `key` (a file that can't be read keeps nothing).
fn kept(file: &Path, key: &str) -> bool {
    std::fs::read_to_string(file).is_ok_and(|text| text.lines().any(|line| line == key))
}

/// Keeps `key` in `file`, first, the others after it (to [`KEPT_MOST`] in all): written whole, into
/// a file beside it then put in its place.
fn keep(file: &Path, key: &str) -> std::io::Result<()> {
    let was = std::fs::read_to_string(file).unwrap_or_default();
    let others = was.lines().filter(|line| *line != key && !line.trim().is_empty());
    let lines: Vec<&str> = std::iter::once(key).chain(others).take(KEPT_MOST).collect();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = file.as_os_str().to_owned();
    name.push(".new");
    let beside = PathBuf::from(name);
    std::fs::write(&beside, lines.join("\n") + "\n").and_then(|()| std::fs::rename(&beside, file)).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use procraft_engine::document::{Document, LayerId};
    use procraft_engine::geom::Vec2;
    use procraft_engine::stroke::Stamp;

    use super::{EACH, KEPT_FILE, SIDE, kept_key};
    use crate::{Canvas, Gpu, STALE, StaleTextures, StrokeStyle, StrokeTool};

    /// The texels of the check's picture that are clear: those a copy as a stale GPU's driver makes
    /// it leaves holding what the memory held.
    const CLEAR: usize = SIDE as usize * SIDE as usize / 2 * EACH;

    /// A folder of the test's own, empty.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-fresh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// This GPU's new textures come out as written, copied into and uploaded, without the clear
    /// (on every backend the PC has, OpenGL's included with `WGPU_BACKEND=gl`), and the check is
    /// quick; made as a GPU's whose driver leaves the clear parts of what is put into them holding
    /// what the memory held (Intel's on Direct3D 12, as the Adreno 610's on OpenGL ES did), it finds
    /// every such texel of the copies and of the uploads; and cleared as they are made, none.
    #[test]
    fn the_check_finds_new_textures_as_written_here_and_every_texel_left_stale_where_they_are() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let backend = gpu.backend();
        gpu.emulate_stale_textures(StaleTextures::Fresh);
        let started = std::time::Instant::now();
        let found = gpu.check_fresh_textures().unwrap();
        let ms = started.elapsed().as_secs_f64() * 1e3;
        eprintln!("as this GPU makes them ({backend:?}): {found:?} in {ms:.1} ms");
        assert!(found.as_written(), "{found:?} on {backend:?}");
        assert!(ms < 2000.0, "{ms}");
        gpu.emulate_stale_textures(StaleTextures::Left);
        let left = gpu.check_fresh_textures().unwrap();
        assert_eq!((left.copied, left.uploaded), (CLEAR, CLEAR), "{backend:?}");
        gpu.emulate_stale_textures(StaleTextures::Fresh);
        gpu.emulate_stale_textures(StaleTextures::Cleared);
        assert!(gpu.check_fresh_textures().unwrap().as_written(), "{backend:?}");
        gpu.emulate_stale_textures(StaleTextures::Fresh);
        assert_eq!(gpu.errors(), 0);
    }

    /// As a device is made: where its new textures come out as written, they are left to wgpu's
    /// own clear and nothing is kept, so the next start checks again; where they come out stale,
    /// each is cleared as it is made from then on and the GPU and driver are kept, so a later start
    /// clears them without checking (whatever a check then would find, as memory isn't always taken
    /// again); kept for another GPU or driver, it is checked. A device already clearing its new
    /// textures isn't checked.
    #[test]
    fn a_device_whose_new_textures_come_out_stale_clears_them_from_then_on_and_on_later_starts() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let dir = folder("kept");
        let file = dir.join(KEPT_FILE);
        // as written: nothing kept
        gpu.emulate_stale_textures(StaleTextures::Fresh);
        gpu.settle_fresh_textures_in(Some(dir.clone()));
        assert_eq!(gpu.stale_textures(), StaleTextures::Fresh);
        assert!(!file.exists(), "a sound finding kept");
        // another GPU's finding kept
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "Vulkan Another GPU 0000:0000 driver 1.0\n").unwrap();
        gpu.settle_fresh_textures_in(Some(dir.clone()));
        assert_eq!(gpu.stale_textures(), StaleTextures::Fresh, "taken for another GPU's");
        // stale: cleared from then on, and kept first
        gpu.emulate_stale_textures(StaleTextures::Left);
        gpu.settle_fresh_textures_in(Some(dir.clone()));
        assert_eq!(gpu.stale_textures(), StaleTextures::Cleared);
        assert!(gpu.check_fresh_textures().unwrap().as_written(), "cleared, nothing is left stale");
        let key = kept_key(&gpu.adapter.get_info());
        let kept = std::fs::read_to_string(&file).unwrap();
        assert_eq!(kept.lines().collect::<Vec<_>>(), [key.as_str(), "Vulkan Another GPU 0000:0000 driver 1.0"]);
        // a later start: cleared without checking, though a check would find nothing now
        let later = Gpu::headless().unwrap();
        later.emulate_stale_textures(StaleTextures::Fresh);
        later.settle_fresh_textures_in(Some(dir.clone()));
        assert_eq!(later.stale_textures(), StaleTextures::Cleared);
        // found again: kept once
        super::keep(&file, &key).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
        // already clearing: not checked, nothing changes
        let clearing = Gpu::headless().unwrap();
        clearing.emulate_stale_textures(StaleTextures::Cleared);
        let _ = std::fs::remove_dir_all(&dir);
        clearing.settle_fresh_textures_in(Some(dir.clone()));
        assert_eq!(clearing.stale_textures(), StaleTextures::Cleared);
        assert!(!file.exists());
        for gpu in [&gpu, &later, &clearing] {
            gpu.emulate_stale_textures(StaleTextures::Fresh);
            assert_eq!(gpu.errors(), 0);
        }
    }

    /// Adreno GPUs on OpenGL ES have their new textures cleared as they are made, as an Adreno
    /// 610's left blocks of what the memory held in the Water Pen's strokes; never on Vulkan, nor
    /// another maker's GPU on OpenGL ES by its name (its device's check tells).
    #[test]
    fn new_textures_start_stale_on_adrenos_with_opengl_es() {
        let gpu = |name: &str, backend| wgpu::AdapterInfo {
            name: name.into(),
            vendor: 0x5143,
            ..wgpu::AdapterInfo::new(wgpu::DeviceType::IntegratedGpu, backend)
        };
        for name in ["Adreno (TM) 610", "Adreno (TM) 619", "Adreno (TM) 750", "Adreno (TM) 830", "Adreno 506"] {
            assert!(crate::starts_stale(&gpu(name, wgpu::Backend::Gl)), "{name}");
            assert!(!crate::starts_stale(&gpu(name, wgpu::Backend::Vulkan)), "{name} on Vulkan");
        }
        for name in ["Mali-G52 MC2", "PowerVR B-Series BXM-8-256", "PowerVR Rogue GE8320", "Samsung Xclipse 940"] {
            assert!(!crate::starts_stale(&gpu(name, wgpu::Backend::Gl)), "{name}");
        }
    }

    /// The canvas the wet strokes go on (see below): three layers, the middle one painted on, a
    /// picture of squares of 64 pixels, every other one clear; and that layer.
    fn wet_canvas(gpu: &Gpu) -> (Document, Canvas, LayerId) {
        let (width, height) = (1100u32, 700u32);
        let mut doc = Document::new(width, height);
        let below = doc.current();
        let middle = doc.add_layer();
        let above = doc.add_layer();
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        canvas.fill_layer(below, [200, 190, 170]);
        let w = width as usize;
        let mut picture = vec![0u8; w * height as usize * 4];
        for (i, px) in picture.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            if (x / 64 + y / 64) % 2 == 0 {
                *px = [(x / 5 % 256) as u8, (y / 3 % 256) as u8, 90, 255];
            }
        }
        canvas.put_layer(middle, picture);
        let mut corner = vec![0u8; 100 * 100 * 4];
        corner.as_chunks_mut::<4>().0.fill([20, 40, 160, 200]);
        canvas.put_layer_region(above, 950, 20, 100, 100, corner);
        canvas.render_finished(gpu, &mut doc);
        (doc, canvas, middle)
    }

    /// Two strokes of wet paint as the Water Pen lays it (a big brush, wet, laid as it goes and
    /// mixing with what is there) across `layer`, frame by frame with their tips laid in place and
    /// taken off, then the second undone: the layer after each stroke and after the undo.
    fn wet_strokes(gpu: &Gpu, doc: &mut Document, canvas: &mut Canvas, layer: LayerId) -> Vec<Vec<u8>> {
        let water = StrokeStyle {
            wet_pull: Some(0.96),
            dilution: 0.45,
            load: 0.54,
            attack: 0.2,
            ..StrokeStyle::new(StrokeTool::Paint, [0.25, 0.7, 0.85], 1.0)
        };
        let stamp = |k: usize, y: f32| {
            let t = k as f32;
            Stamp {
                time_ms: k as f64 * 4.0,
                distance: t * 9.0,
                ..Stamp::round(Vec2::new(80.0 + t * 9.0, y + (t * 0.09).sin() * 90.0), 62.0, 0.8)
            }
        };
        let mut out = Vec::new();
        for y in [250.0, 450.0] {
            let stamps: Vec<Stamp> = (0..104).map(|k| stamp(k, y)).collect();
            canvas.begin_stroke(layer, water);
            for (frame, lot) in stamps.chunks(8).enumerate() {
                canvas.add_stamps(lot);
                // (its tip as far ahead as a pen's smoothing holds the input back, and its end)
                let next = (frame + 1) * 8;
                let ahead = stamps.get(next..(next + 12).min(stamps.len())).unwrap_or_default();
                canvas.set_in_place_tip(ahead, &[]);
                canvas.render_finished(gpu, doc);
            }
            canvas.end_stroke();
            canvas.render_finished(gpu, doc);
            out.push(canvas.read_layer(gpu, layer).unwrap());
        }
        canvas.undo();
        canvas.render_finished(gpu, doc);
        out.push(canvas.read_layer(gpu, layer).unwrap());
        out
    }

    /// How many pixels of `pictures` hold [`STALE`], as a texel left stale reads where a test makes
    /// textures so.
    fn stale_pixels(pictures: &[Vec<u8>]) -> usize {
        pictures.iter().map(|p| p.as_chunks::<4>().0.iter().filter(|px| **px == STALE).count()).sum()
    }

    /// The Water Pen's strokes over a picture with clear parts, on a GPU whose new textures keep
    /// what their memory held wherever what is copied into them whole is clear (the Adreno 610's
    /// OpenGL ES, as a test makes any GPU's), come out as on any other once the check made as the
    /// device is made has found them so: each new texture is then cleared as it is made, and the
    /// tiles a stroke keeps of its layer (copied whole as it reaches them, put back as its tip laid
    /// in place comes off each frame, as it goes back over its end and as it is undone) hold the
    /// layer as it was. Left so (as the app had it), the layer comes out with blocks of the memory's
    /// colour over and beside the strokes, as on the phone (in 0.0.9).
    #[test]
    fn wet_strokes_over_clear_parts_come_out_as_laid_once_new_textures_are_found_stale() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let backend = gpu.backend();
        let lay = |how: StaleTextures, checked: bool| {
            gpu.emulate_stale_textures(StaleTextures::Fresh);
            let (mut doc, mut canvas, layer) = wet_canvas(&gpu);
            gpu.emulate_stale_textures(how);
            if checked {
                gpu.settle_fresh_textures_in(None);
            }
            let found = gpu.stale_textures();
            let pictures = wet_strokes(&gpu, &mut doc, &mut canvas, layer);
            assert!(canvas.stamps_queued() > 0);
            (pictures, found)
        };
        let (fresh, _) = lay(StaleTextures::Fresh, false);
        let (left, _) = lay(StaleTextures::Left, false);
        let (checked, found) = lay(StaleTextures::Left, true);
        gpu.emulate_stale_textures(StaleTextures::Fresh);
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
        let differing = |a: &[Vec<u8>], b: &[Vec<u8>]| -> Vec<(usize, usize, u8)> {
            a.iter()
                .zip(b)
                .map(|(a, b)| {
                    let off = a.iter().zip(b).filter(|(x, y)| x != y);
                    off.fold((0, 0u8), |(n, most), (x, y)| (n + 1, most.max(x.abs_diff(*y))))
                })
                .enumerate()
                .map(|(k, (n, most))| (k, n, most))
                .collect()
        };
        let (stale_left, stale_checked) = (stale_pixels(&left), stale_pixels(&checked));
        eprintln!(
            "{backend:?}: left stale {stale_left} pixels of the memory's colour, {:?} channels apart (picture, \
             count, most); checked {stale_checked}, {:?}",
            differing(&fresh, &left),
            differing(&fresh, &checked)
        );
        // (the strokes reach tiles they keep and put back: left stale, those show)
        assert!(stale_left > 1000, "the strokes put back no tile left stale: {stale_left}");
        assert_eq!(stale_checked, 0, "pixels of the memory's colour once the check found new textures stale");
        for (k, count, most) in differing(&fresh, &checked) {
            assert!(count <= fresh[k].len() / 1000 && most <= 2, "picture {k}: {count} channels apart, by {most}");
        }
        assert_eq!(found, StaleTextures::Cleared, "the check found new textures stale");
    }
}
