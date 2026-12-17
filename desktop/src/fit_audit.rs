//! Tests' reading of a frame of the interface: each piece of text it drew, where its ink is, and
//! whether it runs out of the box it sits in, crosses other text or an icon, or is cut by what it is
//! clipped to.

use egui::epaint::{ClippedShape, Shape, TextureId};
use egui::{Rect, pos2};

/// A piece of text a frame drew: its words, its ink's rect (points) and what clips it, in the
/// order it was drawn.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub words: String,
    pub ink: Rect,
    pub clip: Rect,
    pub order: usize,
}

/// Something filled a frame drew (a panel, a row, a button), or an icon or picture.
#[derive(Clone, Copy, Debug)]
struct Plate {
    rect: Rect,
    clip: Rect,
    order: usize,
    /// It hides what is under it.
    opaque: bool,
    /// An icon or small picture: text must keep off it.
    mark: bool,
    /// Where its ink is: an icon's glyph inside its frame.
    ink: Rect,
}

/// What a frame drew, as far as text and what it sits on go.
#[derive(Default)]
pub struct Frame {
    pub texts: Vec<Drawn>,
    plates: Vec<Plate>,
}

/// How a piece of text fails its room.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Out of the box under it by this much.
    OutOfBox(Rect),
    /// Its ink crosses another's.
    Crosses(String),
    /// It crosses an icon or picture.
    OverIcon,
    /// It is cut across by its clip (or the window).
    Cut,
}

/// A piece of text failing its room, and by how far (points).
#[derive(Clone, Debug)]
pub struct Problem {
    pub words: String,
    pub ink: Rect,
    pub fault: Fault,
    pub by: f32,
}

impl Problem {
    /// The place it is at, for telling problems of the same place apart from others (a grid of 4
    /// points; the box's rect for one out of its box).
    pub fn place(&self) -> String {
        let r = match &self.fault {
            Fault::OutOfBox(room) => *room,
            _ => self.ink,
        };
        let g = |v: f32| (v / 4.0).round() as i32;
        let kind = match &self.fault {
            Fault::OutOfBox(_) => "box",
            Fault::Crosses(_) => "cross",
            Fault::OverIcon => "icon",
            Fault::Cut => "cut",
        };
        format!("{kind}@{},{} {}x{}", g(r.left()), g(r.top()), g(r.width()), g(r.height()))
    }
}

/// How much text may stray before it counts (points): anti-aliasing, and fonts' ink reaching a
/// hair past their boxes.
const SLACK: f32 = 1.0;

/// Reads a frame's shapes (`ctx` names the textures).
pub fn read(ctx: &egui::Context, shapes: &[ClippedShape]) -> Frame {
    let names = ctx.tex_manager();
    let names = names.read();
    let name = |id: TextureId| names.meta(id).map(|m| m.name.clone()).unwrap_or_default();
    let mut frame = Frame::default();
    let mut order = 0;
    for clipped in shapes {
        let t = clipped.transform_after_tessellation;
        let mut add = |shape: &Shape, frame: &mut Frame| {
            order += 1;
            one(shape, clipped.clip_rect, &|r| t.mul_rect(r), order, &name, frame);
        };
        add(&clipped.shape, &mut frame);
    }
    frame
}

fn one(
    shape: &Shape,
    clip: Rect,
    place: &dyn Fn(Rect) -> Rect,
    order: usize,
    name: &dyn Fn(TextureId) -> String,
    frame: &mut Frame,
) {
    let plate =
        |rect: Rect, opaque: bool, mark: bool| Plate { rect: place(rect), clip, order, opaque, mark, ink: place(rect) };
    match shape {
        Shape::Vec(shapes) => {
            for s in shapes {
                one(s, clip, place, order, name, frame);
            }
        }
        Shape::Text(t) => {
            let words = t.galley.job.text.trim().to_owned();
            let alpha = |c: egui::Color32| match t.override_text_color {
                Some(over) => over.a(),
                None if c == egui::Color32::PLACEHOLDER => t.fallback_color.a(),
                None => c.a(),
            };
            let faded = t.opacity_factor < 0.5 || t.galley.job.sections.iter().all(|s| alpha(s.format.color) < 128);
            if !words.is_empty() && !faded && t.angle == 0.0 {
                frame.texts.push(Drawn { words, ink: place(t.visual_bounding_rect()), clip, order });
            }
        }
        Shape::Mesh(mesh) => {
            if mesh.vertices.is_empty() {
                return;
            }
            let rect = mesh.calc_bounds();
            let faded = mesh.vertices.iter().all(|v| v.color.a() < 128);
            if mesh.texture_id == TextureId::default() {
                if !faded {
                    frame.plates.push(plate(rect, true, false));
                }
                return;
            }
            let named = name(mesh.texture_id);
            if named == "shaped_interface_text" {
                if let Some((words, ink)) = crate::look::shaped_words(mesh.texture_id)
                    && !faded
                    && ink.is_positive()
                {
                    let ink = ink.translate(rect.min.to_vec2());
                    frame.texts.push(Drawn { words, ink: place(ink), clip, order });
                }
                return;
            }
            if faded {
                return;
            }
            // icons (their frames up to 64 across) and small pictures are marks; bigger ones
            // panels and pictures under text
            let mark = rect.width().max(rect.height()) <= 64.0;
            // an icon's glyph where it is known, else the middle of its frame
            let glyph = match crate::look::icon_ink(mesh.texture_id) {
                Some(part) => {
                    Rect::from_min_max(rect.lerp_inside(part.min.to_vec2()), rect.lerp_inside(part.max.to_vec2()))
                }
                None => rect.shrink2(rect.size() * 0.2),
            };
            frame.plates.push(Plate { ink: place(glyph), ..plate(rect, !mark, mark) });
        }
        Shape::Rect(r) => {
            let filled = r.fill.a() > 0;
            if filled || r.stroke.width > 0.0 && r.stroke.color.a() > 0 {
                frame.plates.push(plate(r.rect, r.fill.a() >= 200, false));
            }
        }
        Shape::Circle(c) if c.fill.a() > 0 => {
            frame.plates.push(plate(Rect::from_center_size(c.center, egui::Vec2::splat(c.radius * 2.0)), false, false));
        }
        Shape::Ellipse(e) if e.fill.a() > 0 => {
            frame.plates.push(plate(Rect::from_center_size(e.center, e.radius * 2.0), false, false));
        }
        Shape::Path(p) if p.closed && p.fill.a() > 0 && p.points.len() > 2 => {
            frame.plates.push(plate(Rect::from_points(&p.points), p.fill.a() >= 200, false));
        }
        _ => {}
    }
}

impl Frame {
    /// Whether an opaque plate drawn after `order` and before `until` covers most of `rect`.
    fn hidden(&self, rect: Rect, order: usize, until: usize) -> bool {
        self.plates.iter().any(|p| {
            p.opaque && p.order > order && p.order < until && {
                let over = p.rect.intersect(p.clip).intersect(rect);
                over.is_positive() && over.area() >= rect.area() * 0.5
            }
        })
    }

    /// The texts that show (not under something drawn over them).
    fn shown(&self) -> Vec<&Drawn> {
        self.texts
            .iter()
            .filter(|t| {
                let seen = t.ink.intersect(t.clip);
                seen.is_positive() && !self.hidden(t.ink, t.order, usize::MAX)
            })
            .collect()
    }

    /// Each piece of text that runs out of its box, crosses another or an icon, or is cut across,
    /// in `screen`.
    pub fn problems(&self, screen: Rect) -> Vec<Problem> {
        let shown = self.shown();
        let mut problems = Vec::new();
        for (i, t) in shown.iter().enumerate() {
            let problem = |fault, by| Problem { words: t.words.clone(), ink: t.ink, fault, by };
            // cut across (sideways) by its clip or the window: a list's rows scrolled out of
            // sight above or below are not
            let room = t.clip.intersect(screen);
            let side = (room.left() - t.ink.left()).max(t.ink.right() - room.right());
            if side > SLACK && t.ink.center().y > room.top() && t.ink.center().y < room.bottom() {
                problems.push(problem(Fault::Cut, side));
                continue;
            }
            // partly scrolled out of its list above or below: not looked at further
            if t.ink.top() < t.clip.top() - SLACK || t.ink.bottom() > t.clip.bottom() + SLACK {
                continue;
            }
            // out of the box under it: the smallest plate drawn before it, under its middle, at
            // least as tall as its ink (lines and dots under text are not its box)
            let middle = t.ink.center();
            let under = self
                .plates
                .iter()
                .filter(|p| {
                    !p.mark
                        && p.order < t.order
                        && p.rect.contains(middle)
                        && p.rect.height() + SLACK >= t.ink.height()
                        && !self.hidden(p.rect, p.order, t.order)
                })
                .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
            if let Some(b) = under {
                let r = b.rect;
                let out = [
                    r.left() - t.ink.left(),
                    t.ink.right() - r.right(),
                    r.top() - t.ink.top(),
                    t.ink.bottom() - r.bottom(),
                ]
                .into_iter()
                .fold(0.0_f32, f32::max);
                if out > SLACK {
                    problems.push(problem(Fault::OutOfBox(r), out));
                    continue;
                }
            }
            // over another piece of text that shows, or an icon; lines one over the other only by
            // more than a fifth of the shorter's ink (a script's marks above and below reach into
            // the next line's box, between the other's, without meeting them)
            let crossing = shown.iter().skip(i + 1).find_map(|o| {
                let over = t.ink.intersect(o.ink).intersect(t.clip).intersect(o.clip);
                let (early, late) = if t.order < o.order { (t, o) } else { (o, t) };
                let by = over.width().min(over.height());
                let stacked = t.ink.center().y < o.ink.top() || o.ink.center().y < t.ink.top();
                let allowed = if stacked { SLACK.max(0.2 * t.ink.height().min(o.ink.height())) } else { SLACK };
                (by > allowed && !self.hidden(over, early.order, late.order)).then(|| (o.words.clone(), by))
            });
            if let Some((other, by)) = crossing {
                problems.push(problem(Fault::Crosses(other), by));
                continue;
            }
            // an icon's glyph (its frame has room round it)
            let icon = self.plates.iter().find_map(|p| {
                let over = t.ink.intersect(p.ink).intersect(t.clip).intersect(p.clip);
                let by = over.width().min(over.height());
                let (early, late) = if t.order < p.order { (t.order, p.order) } else { (p.order, t.order) };
                (p.mark && by > 2.0 * SLACK && !self.hidden(over, early, late)).then_some(by)
            });
            if let Some(by) = icon {
                problems.push(problem(Fault::OverIcon, by));
            }
        }
        problems
    }
}

/// The window's rect for a frame `size` points across.
pub fn screen(size: egui::Vec2) -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), size)
}
