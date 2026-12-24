//! The pictures on the plugin store's pages (`docs/plugin-store.md`): read one after the
//! other on a thread of their own once they are to show, so the words are there first, and one shown
//! over the whole window when it is clicked.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use egui::{Color32, Id, Key, Order, Rect, Sense, TextureHandle, Ui};
use procraft_core::PluginRegistry;

use super::store_moves::{self as moves, Along, Clock};

/// Where a picture shows: a plugin's page, the whole window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Size {
    Page,
    Window,
}

impl Size {
    /// The most pixels along a side it is read at.
    fn side(self) -> u32 {
        match self {
            Size::Page => 1600,
            Size::Window => 4096,
        }
    }
}

/// A picture asked for: its address, and where it is to show.
type Asked = (String, Size);

/// The pictures read (none: it can't be had), those asked for, and the one open over the window.
#[derive(Default)]
pub(crate) struct Pictures {
    pictures: HashMap<Asked, Option<TextureHandle>>,
    wanted: VecDeque<Asked>,
    reading: Option<Asked>,
    came: Arc<Mutex<Vec<Came>>>,
    /// A page left since: what was being read for it isn't kept.
    left: bool,
    opened: Option<String>,
    /// The one off its page, over the window: the one opened, and until it is back in its place once closed. Where that
    /// is, how far out it is, and the picture as it was last drawn.
    out: Option<(String, Rect)>,
    along: Along,
    shown: Option<TextureHandle>,
}

type Came = (Asked, Option<TextureHandle>);

/// A picture's place on the page: still coming, here, or nowhere (it can't be had).
pub(super) enum At {
    Coming,
    Here(TextureHandle),
    Missing,
}

/// The picture in `bytes` (a PNG, JPEG or WebP the core checked), its longer side at most `side`
/// pixels; none if it doesn't read.
fn decoded(bytes: &[u8], side: u32) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    if !matches!(reader.format()?, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > side { picture.thumbnail(side, side) } else { picture };
    let rgba = picture.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl Pictures {
    /// What came back, taken in, and the next one asked for through `registry`.
    pub fn poll(&mut self, ctx: &egui::Context, registry: impl FnOnce() -> Arc<PluginRegistry>) {
        for (key, picture) in std::mem::take(&mut *self.came.lock().unwrap_or_else(|e| e.into_inner())) {
            self.reading = None;
            if !std::mem::take(&mut self.left) {
                self.pictures.insert(key, picture);
            }
        }
        if self.reading.is_some() {
            return;
        }
        let Some(key) = self.wanted.pop_front() else { return };
        self.reading = Some(key.clone());
        self.left = false;
        let (registry, came, ctx) = (registry(), Arc::clone(&self.came), ctx.clone());
        std::thread::spawn(move || {
            // (a picture its reader panics on is one that can't be had: the rest still come)
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                registry.load_picture(key.0.clone()).and_then(|p| decoded(&p.bytes, key.1.side()))
            }))
            .unwrap_or(None);
            let name = "store picture"; // i18n: literal (a texture's name)
            let picture = read.map(|p| ctx.load_texture(name, p, egui::TextureOptions::LINEAR));
            came.lock().unwrap_or_else(|e| e.into_inner()).push((key, picture));
            ctx.request_repaint();
        });
    }

    /// The picture at `address` for a place of `size`, asked for if it isn't here.
    pub(super) fn at(&mut self, ctx: &egui::Context, address: &str, size: Size) -> At {
        let key = (address.to_owned(), size);
        match self.pictures.get(&key) {
            Some(Some(picture)) => At::Here(picture.clone()),
            Some(None) => At::Missing,
            None => {
                if self.reading.as_ref() != Some(&key) && !self.wanted.contains(&key) {
                    // the one opened before the rest of its page
                    if size == Size::Window {
                        self.wanted.push_front(key)
                    } else {
                        self.wanted.push_back(key)
                    }
                    ctx.request_repaint();
                }
                At::Coming
            }
        }
    }

    /// A plugin's page left: its pictures go.
    pub fn leave_page(&mut self) {
        self.opened = None;
        self.out = None;
        self.along = Along::default();
        self.left = self.reading.is_some();
        self.wanted.clear();
        self.pictures.clear();
    }

    /// The picture at `address` shown over the window, from its `place` on the page.
    pub(super) fn open(&mut self, address: &str, place: Rect) {
        self.opened = Some(address.to_owned());
        self.out = Some((address.to_owned(), place));
    }

    pub(super) fn close(&mut self) {
        self.opened = None;
        self.wanted.retain(|k| k.1 != Size::Window);
        self.pictures.retain(|k, _| k.1 != Size::Window);
    }

    /// Whether the picture at `address` is off its page, where it stands at `place` now.
    pub(super) fn lifted(&mut self, address: &str, place: Rect) -> bool {
        match &mut self.out {
            Some((out, at)) if out == address => {
                *at = place;
                true
            }
            _ => false,
        }
    }

    /// One is on its way out of its page, or back.
    pub(super) fn moving(&self) -> bool {
        self.along.moving()
    }

    /// One shows over the window.
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    /// Tests: the first picture of the page tapped, from the middle of the page.
    #[cfg(test)]
    pub fn open_shown(&mut self) {
        let shown = self.pictures.iter().find(|(key, picture)| key.1 == Size::Page && picture.is_some());
        let address = shown.map(|(key, _)| key.0.clone()).expect("a picture on the page");
        self.open(&address, Rect::from_min_size(egui::pos2(720.0, 480.0), egui::vec2(400.0, 250.0)));
    }

    /// Whether every picture asked for has come (tests).
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.reading.is_none() && self.wanted.is_empty()
    }

    /// The picture open, grown from its place on the page to as large as the window takes it, as an artwork is opened;
    /// a click or Escape returns it.
    pub(super) fn over(&mut self, ctx: &egui::Context, clock: Clock) {
        let open = self.opened.is_some();
        let along = self.along.toward(open, clock, (moves::PICTURE_OPEN, moves::PICTURE_CLOSE));
        if let Some(address) = self.opened.clone() {
            // (the page's own until it is read larger)
            self.shown = match self.at(ctx, &address, Size::Window) {
                At::Here(picture) => Some(picture),
                _ => self.pictures.get(&(address, Size::Page)).cloned().flatten(),
            };
        } else if along <= 0.0 {
            (self.out, self.shown) = (None, None);
            return;
        }
        let screen = ctx.content_rect();
        let mut close = open && ctx.input(|i| i.key_pressed(Key::Escape));
        let area = Id::unique("store picture"); // i18n: literal (an id)
        let area = egui::Area::new(area).fixed_pos(screen.min).order(Order::Foreground).fade_in(false);
        area.interactable(open).show(ctx, |ui| {
            let (area, response) = ui.allocate_exact_size(screen.size(), Sense::click());
            close |= open && response.clicked();
            ui.painter().rect_filled(area, 0, Color32::from_black_alpha((230.0 * along) as u8));
            if let Some(picture) = &self.shown {
                let room = area.shrink(40.0);
                let full = Rect::from_center_size(room.center(), fitted(picture.size_vec2(), room.size()));
                let from = self.out.as_ref().map_or(full, |(_, place)| *place);
                draw(ui, picture, moves::rect_between(from, full, along));
            }
        });
        if close {
            self.close();
        }
    }
}

/// `size` made to fit in `room`, keeping its shape; never larger than it is.
pub(super) fn fitted(size: egui::Vec2, room: egui::Vec2) -> egui::Vec2 {
    size * (room.x / size.x).min(room.y / size.y).min(1.0)
}

/// `picture` whole at `at`.
pub(super) fn draw(ui: &Ui, picture: &TextureHandle, at: Rect) {
    egui::Image::new((picture.id(), at.size())).paint_at(ui, at);
}

#[cfg(test)]
mod tests {
    use egui::vec2;

    use super::*;

    fn file(picture: &image::RgbaImage, format: image::ImageFormat) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::from(picture.clone()).into_rgb8().write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_reads_no_larger_than_its_place_and_only_as_a_png_jpeg_or_webp() {
        let picture = image::RgbaImage::from_pixel(1600, 1000, image::Rgba([200, 40, 40, 255]));
        for format in [image::ImageFormat::Png, image::ImageFormat::Jpeg, image::ImageFormat::WebP] {
            let bytes = file(&picture, format);
            assert_eq!(decoded(&bytes, 480).map(|p| p.size), Some([480, 300]), "{format:?}");
            assert_eq!(decoded(&bytes, 1600).map(|p| p.size), Some([1600, 1000]), "{format:?}");
            // cut short: none, or what there was, and never a crash
            let _ = decoded(&bytes[..bytes.len() / 2], 480);
        }
        for format in [image::ImageFormat::Bmp, image::ImageFormat::Gif] {
            assert!(decoded(&file(&picture, format), 480).is_none(), "{format:?}");
        }
        let wide = image::RgbaImage::new(4097, 1);
        assert!(decoded(&file(&wide, image::ImageFormat::Png), 480).is_none());
        assert!(decoded(b"<svg/>", 480).is_none());
    }

    #[test]
    fn a_picture_opened_grows_from_its_place_and_goes_back_into_it() {
        let ctx = egui::Context::default();
        let picture = egui::ColorImage::filled([800, 400], Color32::RED);
        let texture = ctx.load_texture("test", picture, egui::TextureOptions::LINEAR);
        let mut pictures = Pictures::default();
        for size in [Size::Page, Size::Window] {
            pictures.pictures.insert(("a".to_owned(), size), Some(texture.clone()));
        }
        let place = Rect::from_min_size(egui::pos2(500.0, 300.0), vec2(200.0, 100.0));
        // where it is drawn `now`, if it is
        let shown = |pictures: &mut Pictures, now: f64| {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 800.0));
            let raw = egui::RawInput { screen_rect: Some(screen), time: Some(now), ..Default::default() };
            let mut output = ctx.clone().run_ui(raw, |ui| pictures.over(ui.ctx(), Clock { now, still: false }));
            output.textures_delta.clear();
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
                egui::Shape::Mesh(m) if m.texture_id == texture.id() => Some(m.calc_bounds()),
                _ => None,
            })
        };
        assert_eq!(shown(&mut pictures, 1.0), None);
        assert!(!pictures.lifted("a", place));
        pictures.open("a", place);
        // (egui only measures what comes up in its first frame)
        shown(&mut pictures, 1.1);
        assert!(shown(&mut pictures, 1.1).is_some_and(|r| (r.min - place.min).length() < 1.0));
        let half = shown(&mut pictures, 1.3).unwrap();
        assert!(half.width() > 220.0 && half.width() < 780.0, "{half:?}");
        assert_eq!(
            shown(&mut pictures, 1.6).unwrap(),
            Rect::from_center_size(egui::pos2(600.0, 400.0), vec2(800.0, 400.0))
        );
        // closed: off its page till it is back in its place
        pictures.close();
        shown(&mut pictures, 2.0);
        let half = shown(&mut pictures, 2.25).unwrap();
        assert!(half.width() > 220.0 && half.width() < 780.0, "{half:?}");
        assert!(!pictures.is_open() && pictures.lifted("a", place));
        assert_eq!(shown(&mut pictures, 2.6), None);
        assert!(!pictures.lifted("a", place));
    }

    #[test]
    fn a_picture_fits_its_room_in_its_own_shape_never_larger_than_it_is() {
        assert_eq!(fitted(vec2(1600.0, 1000.0), vec2(400.0, 400.0)), vec2(400.0, 250.0));
        assert_eq!(fitted(vec2(500.0, 1000.0), vec2(400.0, 400.0)), vec2(200.0, 400.0));
        assert_eq!(fitted(vec2(32.0, 32.0), vec2(400.0, 400.0)), vec2(32.0, 32.0));
    }
}
