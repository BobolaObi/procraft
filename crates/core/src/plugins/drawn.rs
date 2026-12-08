//! Drawn panels as the interfaces paint them (`docs/plugins/v2.md`, Interface): the picture a
//! version 2 plugin answered a `draw` message with (`craft_plugin_host::draw`), as records each
//! painter (Compose, egui, SwiftUI) draws in order, and touches on it told back to the plugin.

use craft_plugin_host::draw;

use super::Plugins;

/// A rectangle on a drawn panel: its top left, width and height, in points.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct DrawnRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where text sits about its point: starting there, centred on it, or ending there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DrawnAlign {
    Start,
    Middle,
    End,
}

/// One thing a drawn panel's picture draws, in order. Colours are 0xRRGGBBAA; sizes in points.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum DrawnOp {
    /// A rectangle, its corners rounded by `radius` (0: square), filled, outlined `width` wide, or
    /// both (fill first).
    Rect { rect: DrawnRect, radius: f32, fill: Option<u32>, stroke: Option<u32>, width: f32 },
    /// A line `width` wide, its ends square.
    Line { x1: f32, y1: f32, x2: f32, y2: f32, colour: u32, width: f32 },
    /// Straight lines through `points` (x then y of each), closed back to the first if `closed`;
    /// filled, outlined `width` wide, or both (fill first).
    Path { points: Vec<f32>, closed: bool, fill: Option<u32>, stroke: Option<u32>, width: f32 },
    /// `text` on its baseline at (`x`, `y`), `size` points high, placed about it by `align`.
    Text { x: f32, y: f32, text: String, size: f32, colour: u32, align: DrawnAlign },
    /// One of the plugin's assets ([`Plugins::drawn_panel_image`]: a picture file) drawn into
    /// `rect`, stretched to it.
    Image { asset: String, rect: DrawnRect },
    /// What follows drawn only inside `rect` (none: the whole panel again), until the next clip.
    Clip { rect: Option<DrawnRect> },
}

/// A drawn panel a version 2 plugin shows, as the interface paints it: under a bar with its title
/// and Done, as a panel of rows shows, `width` by `height` points.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DrawnPanel {
    /// The plugin whose it is: the images its picture draws are this plugin's.
    pub plugin: String,
    pub id: String,
    /// Its title; empty for none.
    pub title: String,
    pub width: f32,
    pub height: f32,
    /// Its picture: the last good one the plugin drew (none before its first; the panel shows
    /// empty until then).
    pub ops: Vec<DrawnOp>,
}

/// What a touch on a drawn panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DrawnPointer {
    Down,
    Move,
    Up,
    /// The touch went to something else (a gesture took it, the panel closed).
    Cancel,
}

fn rect(r: draw::Rect) -> DrawnRect {
    DrawnRect { x: r.x, y: r.y, width: r.width, height: r.height }
}

fn op(op: &draw::Op) -> DrawnOp {
    match op {
        draw::Op::Rect { rect: r, radius, paint } => DrawnOp::Rect {
            rect: rect(*r),
            radius: *radius,
            fill: paint.fill.map(|c| c.0),
            stroke: paint.stroke.map(|c| c.0),
            width: paint.width,
        },
        draw::Op::Line { from, to, colour, width } => {
            DrawnOp::Line { x1: from[0], y1: from[1], x2: to[0], y2: to[1], colour: colour.0, width: *width }
        }
        draw::Op::Path { points, closed, paint } => DrawnOp::Path {
            points: points.iter().flatten().copied().collect(),
            closed: *closed,
            fill: paint.fill.map(|c| c.0),
            stroke: paint.stroke.map(|c| c.0),
            width: paint.width,
        },
        draw::Op::Text { at, text, size, colour, align } => DrawnOp::Text {
            x: at[0],
            y: at[1],
            text: text.clone(),
            size: *size,
            colour: colour.0,
            align: match align {
                draw::Align::Start => DrawnAlign::Start,
                draw::Align::Middle => DrawnAlign::Middle,
                draw::Align::End => DrawnAlign::End,
            },
        },
        draw::Op::Image { asset, rect: r } => DrawnOp::Image { asset: asset.clone(), rect: rect(*r) },
        draw::Op::Clip(r) => DrawnOp::Clip { rect: r.map(rect) },
    }
}

#[uniffi::export]
impl Plugins {
    /// The drawn panel a version 2 plugin shows (`ui.draw_panel`), if one does and no other panel
    /// is open. Read again as the app is woken: a new picture, a new size or title.
    pub fn drawn_panel(&self) -> Option<DrawnPanel> {
        if self.open_panel().is_some() {
            return None;
        }
        let host = self.v2_panel_host()?;
        let registry = host.registry();
        let drawn = registry.drawn.as_ref()?;
        let ops = drawn.drawing.picture().map(|picture| picture.iter().map(op).collect()).unwrap_or_default();
        Some(DrawnPanel {
            plugin: host.id.clone(),
            id: drawn.asked.id.clone(),
            title: drawn.asked.title.clone().unwrap_or_default(),
            width: drawn.width,
            height: drawn.height,
            ops,
        })
    }

    /// A touch on the drawn panel showing, at (`x`, `y`) in its points from its top left, with the
    /// pen's `pressure` (0 to 1) if it has one: told to its plugin as a `pointer` message (moves
    /// waiting folded into the latest). False if no drawn panel shows.
    pub fn drawn_panel_pointer(&self, pointer: DrawnPointer, x: f32, y: f32, pressure: Option<f32>) -> bool {
        let Some(host) = self.v2_panel_host() else { return false };
        let Some(id) = host.registry().drawn.as_ref().map(|d| d.asked.id.clone()) else { return false };
        if !(x.is_finite() && y.is_finite()) {
            return false;
        }
        let kind = match pointer {
            DrawnPointer::Down => draw::Pointer::Down,
            DrawnPointer::Move => draw::Pointer::Move,
            DrawnPointer::Up => draw::Pointer::Up,
            DrawnPointer::Cancel => draw::Pointer::Cancel,
        };
        let message = draw::pointer_message(&id, kind, [x, y], pressure);
        if pointer == DrawnPointer::Move {
            host.post_move(message);
        } else {
            host.post(message);
        }
        true
    }

    /// The size the interface shows the drawn panel at, in points (kept within the sizes a drawn
    /// panel may be): a new one asks its plugin for a picture at it.
    pub fn drawn_panel_size(&self, width: f32, height: f32) {
        let Some(host) = self.v2_panel_host() else { return };
        if !(width.is_finite() && height.is_finite()) {
            return;
        }
        let (width, height) = (
            width.clamp(draw::SMALLEST_PANEL, draw::LARGEST_PANEL),
            height.clamp(draw::SMALLEST_PANEL, draw::LARGEST_PANEL),
        );
        let message = {
            let mut registry = host.registry();
            let Some(drawn) = registry.drawn.as_mut() else { return };
            if (drawn.width - width).abs() < 0.5 && (drawn.height - height).abs() < 0.5 {
                return;
            }
            (drawn.width, drawn.height) = (width, height);
            drawn.ask()
        };
        if let Some(message) = message {
            host.post(message);
        }
    }

    /// One of the assets of the plugin whose drawn panel shows (an image its picture draws), as
    /// its package holds it, for the interface to decode once and keep by its path; none if it has
    /// no such asset or no drawn panel shows.
    pub fn drawn_panel_image(&self, asset: String) -> Option<Vec<u8>> {
        let host = self.v2_panel_host()?;
        host.registry().drawn.as_ref()?;
        let store = host.store.as_deref()?;
        crate::plugin_v2::read_asset(store, &host.id, &host.version, &asset)
    }
}
