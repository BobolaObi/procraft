//! A panel a plugin draws itself (`Plugins::drawn_panel`), and the card a panel of its page shows
//! (`web_card`: no web view here). Floating where its panels of rows do,
//! its title and Done, then its picture painted op by op with egui's painter, in its points;
//! touches on the picture told back to the plugin in its points.

use std::collections::HashMap;

use egui::{Align2, Color32, Id, Order, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use procraft_core::{DrawnAlign, DrawnOp, DrawnPanel, DrawnPointer, DrawnRect, Plugins};

use crate::look::{Look, Weight, argb, pc, text};
use crate::panel::{self, PANEL_TITLE};

/// The margin about the panel, as its panels of rows have.
const MARGIN: f32 = 12.0;
/// The bar with its title and Done, and the margin about its picture.
const BAR: f32 = 52.0;
const INSET: f32 = 10.0;
/// The most points a path is filled through exactly when it isn't convex (beyond: as a fan).
const MOST_CUT: usize = 1024;

/// What the drawn panel keeps between frames: its images, decoded once by plugin and path, and the
/// touch on it.
#[derive(Default)]
pub struct Drawn {
    images: HashMap<String, Option<egui::TextureHandle>>,
    /// Where the touch on it last was, in its points, while one is down.
    touch: Option<Pos2>,
    /// Since when no panel shows.
    gone: Option<std::time::Instant>,
}

impl Drawn {
    /// The drawn panel showing, if one does: painted, and its touches and size told to its plugin.
    /// Whether Done was tapped.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, plugins: &Plugins, backdrops: &mut Vec<f32>) -> bool {
        let Some(drawn) = plugins.drawn_panel() else {
            // (its pictures stay while the panel fades out)
            if self.gone.get_or_insert_with(std::time::Instant::now).elapsed() >= crate::window_fade::FADE {
                self.images.clear();
            }
            self.touch = None;
            return false;
        };
        self.gone = None;
        let screen = ctx.content_rect();
        let k = panel::part_scale(ctx, procraft_core::InterfacePart::Floating);
        let top = screen.top() + panel::bar_shown(ctx) + MARGIN;
        // as big as it asked, kept to the window; the plugin draws for the size it shows at
        let most =
            vec2(screen.width() / k - 2.0 * MARGIN - 2.0 * INSET, (screen.bottom() - top) / k - MARGIN - BAR - INSET);
        let size = vec2(drawn.width.min(most.x), drawn.height.min(most.y)).max(vec2(1.0, 1.0));
        plugins.drawn_panel_size(size.x, size.y);
        let outer = vec2(size.x + 2.0 * INSET, BAR + size.y + INSET);
        let rect = Rect::from_min_size(pos2(screen.right() - MARGIN - outer.x * k, top), outer);
        let mut done = false;
        let area = Id::unique("drawn panel");
        let to_window = crate::chrome::scaled_from(rect.min, k);
        ctx.set_transform_layer(egui::LayerId::new(Order::Foreground, area), to_window);
        let measured = to_window.inverse().mul_rect(screen);
        egui::Area::new(area).fixed_pos(rect.min).order(Order::Foreground).constrain_to(measured).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click());
            panel::floating_frame(ui, look, "drawn panel frame", rect, k, backdrops);
            let painter = ui.painter().clone();
            let title_at = pos2(rect.left() + 24.0, rect.top() + 22.5);
            text(&painter, title_at, Align2::LEFT_TOP, &drawn.title, 22.0, Weight::Bold, argb(PANEL_TITLE));
            let done_at = pos2(rect.right() - 24.0, rect.top() + 33.0);
            let tapped = text(
                &painter,
                done_at,
                Align2::RIGHT_CENTER,
                procraft_core::tr("Done"),
                17.0,
                Weight::Regular,
                argb(pc::ACCENT),
            );
            if ui.interact(tapped.expand(8.0), ui.scope_id().with("drawn panel done"), Sense::click()).clicked() {
                done = true;
            }
            let picture = Rect::from_min_size(pos2(rect.left() + INSET, rect.top() + BAR), size);
            let touched = ui.interact(picture, ui.scope_id().with("drawn panel picture"), Sense::click_and_drag());
            self.touched(plugins, &touched, picture.min);
            self.paint(ctx, plugins, &drawn, &painter.with_clip_rect(picture), picture.min);
        });
        if done {
            self.cancel(plugins);
        }
        done
    }

    /// A touch on its picture told, in its points: down as it starts, each move, up as it lifts.
    fn touched(&mut self, plugins: &Plugins, response: &egui::Response, origin: Pos2) {
        let at = response.interact_pointer_pos().map(|p| (p - origin).to_pos2());
        match (response.is_pointer_button_down_on(), at, self.touch) {
            (true, Some(at), None) => {
                plugins.drawn_panel_pointer(DrawnPointer::Down, at.x, at.y, None);
                self.touch = Some(at);
            }
            (true, Some(at), Some(was)) if at != was => {
                plugins.drawn_panel_pointer(DrawnPointer::Move, at.x, at.y, None);
                self.touch = Some(at);
            }
            (false, _, Some(was)) => {
                plugins.drawn_panel_pointer(DrawnPointer::Up, was.x, was.y, None);
                self.touch = None;
            }
            _ => {}
        }
    }

    /// A touch on it going elsewhere (it closed): told.
    fn cancel(&mut self, plugins: &Plugins) {
        if let Some(was) = self.touch.take() {
            plugins.drawn_panel_pointer(DrawnPointer::Cancel, was.x, was.y, None);
        }
    }

    /// Its picture painted in order from `origin`, each clip holding for the ops after it.
    fn paint(&mut self, ctx: &egui::Context, plugins: &Plugins, drawn: &DrawnPanel, whole: &Painter, origin: Pos2) {
        let at = |x: f32, y: f32| origin + vec2(x, y);
        let area = |r: &DrawnRect| Rect::from_min_size(at(r.x, r.y), vec2(r.width, r.height));
        let mut painter = whole.clone();
        for op in &drawn.ops {
            match op {
                DrawnOp::Rect { rect, radius, fill, stroke, width } => {
                    let fill = fill.map_or(Color32::TRANSPARENT, colour);
                    let stroke = stroke.map_or(Stroke::NONE, |c| Stroke::new(*width, colour(c)));
                    painter.rect(area(rect), *radius, fill, stroke, StrokeKind::Middle);
                }
                DrawnOp::Line { x1, y1, x2, y2, colour: c, width } => {
                    painter.line_segment([at(*x1, *y1), at(*x2, *y2)], Stroke::new(*width, colour(*c)));
                }
                DrawnOp::Path { points, closed, fill, stroke, width } => {
                    let points: Vec<Pos2> = points.as_chunks::<2>().0.iter().map(|[x, y]| at(*x, *y)).collect();
                    if let (Some(fill), true) = (fill, points.len() >= 3) {
                        painter.add(filled(&points, colour(*fill)));
                    }
                    if let Some(c) = stroke {
                        let stroke = Stroke::new(*width, colour(*c));
                        let shape = if *closed {
                            egui::Shape::closed_line(points, stroke)
                        } else {
                            egui::Shape::line(points, stroke)
                        };
                        painter.add(shape);
                    }
                }
                DrawnOp::Text { x, y, text, size, colour: c, align } => {
                    let galley = painter.layout_no_wrap(text.clone(), Weight::Regular.font(*size), colour(*c));
                    // on its baseline at its point
                    let baseline = galley.rows.first().map_or(0.0, |row| {
                        row.pos.y + row.row.glyphs.first().map_or(row.row.height() * 0.8, |g| g.pos.y)
                    });
                    let shift = match align {
                        DrawnAlign::Start => 0.0,
                        DrawnAlign::Middle => galley.size().x / 2.0,
                        DrawnAlign::End => galley.size().x,
                    };
                    painter.galley(at(*x - shift, *y - baseline), galley, colour(*c));
                }
                DrawnOp::Image { asset, rect } => {
                    if let Some(texture) = self.image(ctx, plugins, &drawn.plugin, asset) {
                        let whole_texture = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        painter.image(texture.id(), area(rect), whole_texture, Color32::WHITE);
                    }
                }
                DrawnOp::Clip { rect } => {
                    painter = match rect {
                        Some(rect) => whole.with_clip_rect(area(rect)),
                        None => whole.clone(),
                    };
                }
            }
        }
    }

    /// Image `asset` of plugin `plugin`, decoded once and kept (none if it has none, or it
    /// doesn't decode).
    fn image(
        &mut self,
        ctx: &egui::Context,
        plugins: &Plugins,
        plugin: &str,
        asset: &str,
    ) -> Option<egui::TextureHandle> {
        let key = format!("{plugin}/{asset}");
        self.images
            .entry(key.clone())
            .or_insert_with(|| {
                let bytes = plugins.drawn_panel_image(asset.to_owned())?;
                let decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
                let size = [decoded.width() as usize, decoded.height() as usize];
                let picture = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw());
                Some(ctx.load_texture(format!("drawn {key}"), picture, egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

/// What the desktop shows for a panel a plugin makes of its own page (`Plugins::web_panel`): its
/// page in the system's web view under the panel's title, with Done; where none starts, a card
/// saying it needs one. Whether Done was tapped.
pub fn web_card(
    ctx: &egui::Context,
    look: &mut Look,
    plugins: &std::sync::Arc<Plugins>,
    backdrops: &mut Vec<f32>,
    view: &mut crate::web_view::WebView,
) -> bool {
    let Some(web) = plugins.web_panel() else {
        view.hide();
        return false;
    };
    let screen = ctx.content_rect();
    let k = panel::part_scale(ctx, procraft_core::InterfacePart::Floating);
    let top = screen.top() + panel::bar_shown(ctx) + MARGIN;
    // its page in the system's web view, under the panel's bar, where one starts
    let page = vec2(web.width.clamp(80.0, 1200.0), web.height.clamp(60.0, 1200.0));
    let at = pos2(screen.right() - MARGIN - page.x * k, top);
    let inside = Rect::from_min_size(pos2(at.x, at.y + BAR * k), page * k);
    let px = f64::from(ctx.pixels_per_point());
    let place = [inside.left(), inside.top(), inside.width(), inside.height()].map(|v| f64::from(v) * px);
    let viewed = view.show(plugins, &web, place);
    if viewed {
        // what the page does comes in between frames (and GTK is turned with them)
        let every = if cfg!(target_os = "linux") { 16 } else { 50 };
        ctx.request_repaint_after(std::time::Duration::from_millis(every));
    }
    let outer = if viewed { vec2(page.x, BAR + page.y) } else { vec2(320.0, BAR + 64.0) };
    let rect = Rect::from_min_size(pos2(screen.right() - MARGIN - outer.x * k, top), outer);
    let mut done = false;
    let area = Id::unique("web panel card");
    let to_window = crate::chrome::scaled_from(rect.min, k);
    ctx.set_transform_layer(egui::LayerId::new(Order::Foreground, area), to_window);
    let measured = to_window.inverse().mul_rect(screen);
    egui::Area::new(area).fixed_pos(rect.min).order(Order::Foreground).constrain_to(measured).show(ctx, |ui| {
        ui.allocate_rect(rect, Sense::click());
        panel::floating_frame(ui, look, "web panel card frame", rect, k, backdrops);
        let painter = ui.painter().clone();
        let title_at = pos2(rect.left() + 24.0, rect.top() + 22.5);
        text(&painter, title_at, Align2::LEFT_TOP, &web.title, 22.0, Weight::Bold, argb(PANEL_TITLE));
        let done_at = pos2(rect.right() - 24.0, rect.top() + 33.0);
        let tapped = text(
            &painter,
            done_at,
            Align2::RIGHT_CENTER,
            procraft_core::tr("Done"),
            17.0,
            Weight::Regular,
            argb(pc::ACCENT),
        );
        if ui.interact(tapped.expand(8.0), ui.scope_id().with("web panel done"), Sense::click()).clicked() {
            done = true;
        }
        if !viewed {
            let said_at = pos2(rect.left() + 24.0, rect.top() + BAR + 22.0);
            let said = procraft_core::tr("This panel needs a web view");
            text(&painter, said_at, Align2::LEFT_CENTER, said, 17.0, Weight::Regular, argb(PANEL_TITLE));
        }
    });
    done
}

/// A drawn panel's colour, 0xRRGGBBAA.
fn colour(rgba: u32) -> Color32 {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The inside of the polygon through `points` filled (as the other painters fill it, whether it
/// is convex or not): cut into triangles by their ears.
fn filled(points: &[Pos2], fill: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for p in points {
        mesh.colored_vertex(*p, fill);
    }
    for [a, b, c] in triangles(points) {
        mesh.add_triangle(a, b, c);
    }
    egui::Shape::mesh(mesh)
}

/// Twice the signed area of triangle `a`, `b`, `c` (positive turning one way).
fn turn(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// The polygon through `points` cut into triangles (indices into them): by its ears, or as a fan
/// from its first point if it has too many points or crosses itself so no ear is found.
pub(crate) fn triangles(points: &[Pos2]) -> Vec<[u32; 3]> {
    let n = points.len();
    let fan = || (1..n.saturating_sub(1)).map(|i| [0, i as u32, i as u32 + 1]).collect::<Vec<_>>();
    if !(3..=MOST_CUT).contains(&n) {
        return fan();
    }
    let point = |i: usize| points.get(i).copied().unwrap_or(Pos2::ZERO);
    // the way it winds, so an ear turns the same way
    let area: f32 = (0..n).map(|i| turn(Pos2::ZERO, point(i), point((i + 1) % n))).sum();
    let way = if area < 0.0 { -1.0 } else { 1.0 };
    let mut left: Vec<usize> = (0..n).collect();
    let mut cut = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let corner = |i: usize| left.get(i % m).copied().unwrap_or(0);
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (corner(i + m - 1), corner(i), corner(i + 1));
            let (pa, pb, pc) = (point(a), point(b), point(c));
            if turn(pa, pb, pc) * way <= 0.0 {
                return false;
            }
            // no other corner inside it
            !left.iter().any(|&j| {
                let pj = point(j);
                j != a
                    && j != b
                    && j != c
                    && turn(pa, pb, pj) * way >= 0.0
                    && turn(pb, pc, pj) * way >= 0.0
                    && turn(pc, pa, pj) * way >= 0.0
            })
        });
        let Some(i) = ear else { return fan() };
        cut.push([corner(i + m - 1) as u32, corner(i) as u32, corner(i + 1) as u32]);
        left.remove(i);
    }
    if let [a, b, c] = left.as_slice() {
        cut.push([*a as u32, *b as u32, *c as u32]);
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_of(points: &[Pos2], cut: &[[u32; 3]]) -> f32 {
        cut.iter()
            .map(|[a, b, c]| turn(points[*a as usize], points[*b as usize], points[*c as usize]).abs() / 2.0)
            .sum()
    }

    #[test]
    fn a_path_that_isn_t_convex_is_filled_inside_and_nowhere_else() {
        // an L: 3 by 3 less a 2 by 2 corner, area 5
        let l = [(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)].map(|(x, y)| pos2(x, y));
        let cut = triangles(&l);
        assert_eq!(cut.len(), 4);
        assert!((area_of(&l, &cut) - 5.0).abs() < 1e-4, "{cut:?}");
        // either way round
        let mut back = l;
        back.reverse();
        assert!((area_of(&back, &triangles(&back)) - 5.0).abs() < 1e-4);
        // a convex one, and too few points
        let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)].map(|(x, y)| pos2(x, y));
        assert!((area_of(&square, &triangles(&square)) - 4.0).abs() < 1e-4);
        assert!(triangles(&square[..2]).is_empty());
        assert_eq!(colour(0x3366_99cc), Color32::from_rgba_unmultiplied(0x33, 0x66, 0x99, 0xcc));
    }
}
