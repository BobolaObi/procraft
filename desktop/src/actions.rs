//! The Actions panel, as the Android app's (ui/ActionsPanel.kt): seven tabs (Add, Canvas, Share,
//! Video, Prefs, Help, Plugins; on a model, 3D in Video's place) of grouped rows or, on Plugins, the
//! plugins' list, and the pages they open (Advanced cursor, Pressure and Smoothing, Pen buttons; the
//! plugin store). Rows the desktop can't do yet show dimmed, as the Android app's own rows still to
//! come do. Share writes the artwork to a file.

use procraft_core::tr;

use crate::scroll::ScrollArea;
use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::emath::TSTransform;
use egui::{
    Align2, Color32, ColorImage, Id, Order, Painter, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};
use procraft_core::{
    CanvasSession, ColourWheelSide, PanelRow, PluginAction, PluginColour, PluginControl, PluginInfo, PluginPanel,
    PluginSlider, PluginSource, Plugins, SizeDrag, colour_wheel_place, plugin_colour_rgb, plugin_colour_within,
    plugin_slider_along, plugin_slider_at, plugin_slider_choice, plugin_slider_choices, plugin_slider_chosen,
    plugin_slider_on_knob, plugin_slider_shown,
};

use crate::alert::{Alert, Answer};
use crate::animated_export::Animated;
use crate::colours::SWATCH_EDGE;
use crate::compact_colours::{CompactColours, Picked};
use crate::files::Format;
use crate::icons;
use crate::look::{Look, Themed, Weight, argb, cubic_bezier, highlight, mix, pc, text, text_in, wrapped};
use crate::menu::{Glass, Menu};
use crate::panel::{self, PANEL_TITLE};
use crate::prefs::{CursorShows, CursorStyle, Prefs, RAPID_UNDO_MAX_S, RAPID_UNDO_MIN_S};

use folds::{FOOT_HEIGHT, Folds, Foot, card_foot};

mod folds;
mod store_moves;
mod store_pages;
mod store_pictures;
pub(crate) use store_pages::StoreUi;

const ACTIONS_WIDTH: f32 = 390.0;
const TAB_IDLE: Themed = Themed(0xFFA3A3A3, 0xFF404040);
const ACTIONS_GROUP: Themed = Themed(0x420C0C0C, 0xFFE8E8E8);
const ACTIONS_SEPARATOR: Themed = Themed(0x06FFFFFF, 0xFFE2E2E2);
const ACTIONS_ROW: Themed = Themed(0xFFA8A8A8, 0xFF393939);
const ACTIONS_DISABLED: Themed = Themed(0xFF5E5E5E, 0xFFABABAB);
const SWITCH_FIXED: Themed = Themed(0xFF404040, 0xFFD2D2D2);
const SWITCH_FIXED_KNOB: Themed = Themed(0xFF525252, 0xFFE9E9E9);
const SLIDE_LABEL: Themed = Themed(0xFFC1C1C1, 0xFF3D3D3D);
const SLIDE_VALUE: Themed = Themed(0xFFEDEDED, 0xFF3D3D3D);
const SLIDE_TRACK: Themed = Themed(0xFF414141, 0xFFBEBEBE);
const CURSOR_HEADING: Themed = Themed(0xFFB5B5B5, 0xFF404040);
/// Brush scaling's menu: its fill and rim, a radio's ring.
const CHOICE_MENU: Glass =
    Glass { fill: Themed(0xFF5A5C5B, 0xFFF0F0F0), edge: Some(0x33FFFFFF), frost: false, corner: 26.0, shadow: false };
const RADIO_RING: Themed = Themed(0xFF606060, 0xFFB0B0B0);
const ROW_HEIGHT: f32 = 44.0;
const CHOICE_HEIGHT: f32 = 42.0;
const SLIDE_HEIGHT: f32 = 63.0;
const GROUP_GAP: f32 = 20.0;
const HEADING_HEIGHT: f32 = 45.0;
/// A card on the Plugins page: above its description, over its problem's words, under it,
/// how far in, and its tag; and the page with nothing on it.
const PLUGIN_HEAD: f32 = 40.0;
const PLUGIN_PROBLEM_GAP: f32 = 5.0;
const PLUGIN_FOOT: f32 = 12.0;
/// The space over the line on a card saying the plugin was taken off the plugin list.
const PLUGIN_NOTE_GAP: f32 = 6.0;
const PLUGINS_EMPTY: f32 = 60.0;
const PLUGIN_INSET: f32 = 16.0;
/// The panel ends this far above the window's bottom edge, and its rows scroll past this tall.
const BOTTOM_MARGIN: f32 = 25.0;
const MOST_ROWS: f32 = 760.0;
/// A row with a private action: how far a swipe to the left slides it open, that action's button
/// and its look, and how long it takes to settle open or closed (seconds).
const PRIVATE_SLIDE: f32 = 248.0;
const PRIVATE_WIDTH: f32 = 245.0;
const PRIVATE_FILL: u32 = 0xFF454545;
const PRIVATE_INK: u32 = 0xFFA8A8A8;
const PRIVATE_SETTLE_S: f32 = 0.3;
/// A page pushed in or going back, and the rows fading out and in as the tab changes (seconds).
const PAGE_SLIDE_S: f32 = 0.45;
const TAB_OUT_S: f32 = 0.1;
const TAB_IN_S: f32 = 0.2;

/// What a row does. Those the panel does itself (a page, a menu, a setting) never reach the app;
/// [`Act::Prefs`] tells it a setting changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    TipAttachment,
    InsertFile,
    InsertPhoto,
    /// Insert a file or a photo, or Paste, swiped open: what they bring goes on a private layer.
    InsertPrivateFile,
    InsertPrivatePhoto,
    PastePrivate,
    /// On a model: its 2D texture shown flat, strokes reaching through it, the lighting studio.
    ModelFlat,
    PaintThrough,
    LightingStudio,
    AddText,
    Flip {
        horizontal: bool,
    },
    Share(Format),
    AnimatedExport(Animated),
    /// A model's turntable as an animation.
    ModelAnimated(Animated),
    About,
    Licences,
    AdvancedSettings,
    /// Both runs' logs written as one file and shown in the file manager, to send on.
    ShareLog,
    /// The keyboard shortcuts' list.
    Shortcuts,
    /// A plugin file to pick and ask about.
    ImportPlugin,
    /// A plugin's action tapped on its card: [`ActionsPanel::take_plugin_action`] says which.
    PluginAction,
    /// A file a plugin makes of the artwork's layers, by its place in [`Showing::plugin_exports`].
    PluginExport(u8),
    /// A row a plugin put in the Canvas tab, by its place among [`Showing::plugin_controls`] and
    /// then [`Showing::plugin_actions`]: a switch flipped, a setting named at every step moved to
    /// the next, an action run.
    PluginPlaced(u8),
    /// Edit Layout, while a plugin lets the bars move: their handles show.
    EditLayout,
    GestureControls,
    CanvasInfo,
    AnimationAssist,
    PageAssist,
    TimeLapseReplay,
    TimeLapseRecording,
    ExportTimeLapse,
    Reference,
    DrawingGuide,
    EditGuide,
    Crop,
    Cut,
    Copy,
    CopyCanvas,
    Paste,
    SideBar,
    Prefs,
    Page(Page),
    ScalingMenu,
    LightInterface,
    RightHanded,
    BrushCursor,
    ProjectCanvas,
    ResetInput,
}

/// The panel's pages: the tabs, or one a tab opened (Prefs' pages; the Plugins tab's store).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Tabs,
    Pressure,
    Cursor,
    /// What the pen's side buttons do.
    PenButtons,
}

impl Page {
    /// How deep the page is: a deeper one pushes in, a shallower one goes back.
    fn depth(self) -> u8 {
        match self {
            Page::Tabs => 0,
            Page::Pressure | Page::Cursor | Page::PenButtons => 1,
        }
    }
}

/// The settings a slider row sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Slid {
    RapidUndo,
    SelectionVisibility,
    Stabilization,
    MotionFiltering,
    MotionExpression,
    /// A plugin's slider in the Canvas tab, by its place in [`Showing::plugin_controls`].
    Plugin(u8),
}

enum Row {
    /// A button row, dimmed without anything to do; its value on the right.
    Button(&'static str, Option<&'static str>, Option<Act>),
    /// A button row a swipe to the left slides open, a second button coming in from the right
    /// that does it privately: the two labels and what each does (none: dimmed).
    Private(&'static str, &'static str, Option<Act>, Option<Act>),
    /// A switch row, on or off; what a tap does, or none where the desktop can't change it yet
    /// (shown dimmed, as it is).
    Switch(&'static str, bool, Option<Act>),
    /// A slider row this tall: its name, the value as shown, where it is (0..1), and what it sets.
    Slide(&'static str, String, f32, f32, Slid),
    Heading(&'static str),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Heading(_) => HEADING_HEIGHT,
            Row::Slide(.., tall, _) => *tall,
            _ => ROW_HEIGHT,
        }
    }
}

/// The groups of a model's tab `tab` (Add, Canvas, Share or 3D).
fn model_groups(tab: usize, showing: &Showing) -> Vec<Vec<Row>> {
    use Row::{Button, Heading, Switch};
    // showing the 2D texture, the rest is for the model
    let shown = !showing.model_flat;
    match tab {
        0 => vec![
            vec![
                Button(tr("Insert a file"), None, Some(Act::InsertFile)),
                Button(tr("Insert a photo"), None, Some(Act::InsertPhoto)),
                Button(tr("Take a photo"), None, None),
            ],
            vec![
                Button(tr("Cut"), None, Some(Act::Cut)),
                Button(tr("Copy"), None, Some(Act::Copy)),
                Button(tr("Copy canvas"), None, Some(Act::CopyCanvas)),
                Button(tr("Paste"), None, showing.can_paste.then_some(Act::Paste)),
            ],
        ],
        1 => vec![
            vec![Switch(tr("Reference"), showing.reference, Some(Act::Reference))],
            vec![Button(tr("Canvas information"), None, Some(Act::CanvasInfo))],
        ],
        2 => vec![
            vec![
                Heading(tr("Share Model")),
                // ours comes back whole in another copy of the app; the other package holds no
                // model yet
                Button(tr("ProCraft"), None, Some(Act::Share(Format::ModelArtwork))),
                Button("Procreate", None, None), // i18n: literal (a file format's name)
                Button(tr("USDZ"), None, Some(Act::Share(Format::ModelUsdz))),
                Button(tr("OBJ"), None, Some(Act::Share(Format::ModelObj))),
            ],
            vec![
                Heading(tr("Share Image")),
                Button(tr("JPEG"), None, Some(Act::Share(Format::ModelJpeg))),
                Button(tr("PNG"), None, Some(Act::Share(Format::ModelRender))),
                Button(tr("TIFF"), None, Some(Act::Share(Format::ModelTiff))),
                Button(tr("Animated GIF"), None, Some(Act::ModelAnimated(Animated::Gif))),
                Button(tr("Animated PNG"), None, Some(Act::ModelAnimated(Animated::Png))),
                Button(tr("Animated MP4"), None, Some(Act::ModelAnimated(Animated::Mp4))),
                Button(tr("Animated HEVC"), None, Some(Act::ModelAnimated(Animated::Hevc))),
            ],
            vec![Heading(tr("Share Textures")), Button(tr("PNG"), None, Some(Act::Share(Format::ModelTextures)))],
        ],
        _ => vec![
            vec![
                Switch(tr("Show 2D texture"), showing.model_flat, Some(Act::ModelFlat)),
                Switch(tr("Paint through mesh"), showing.paint_through, shown.then_some(Act::PaintThrough)),
                Button(tr("Edit lighting & environment"), None, shown.then_some(Act::LightingStudio)),
            ],
            vec![Button(tr("View in AR"), None, None)],
        ],
    }
}

/// What a tap in a group did.
#[derive(Clone, Copy)]
enum Tapped {
    Act(Act),
    Slid(Slid, f32),
}

/// The tabs across the panel, in order: Plugins last, after Help.
const TABS: [(&str, &icons::Icon); 7] = [
    (procraft_core::message!("Add"), &icons::TAB_ADD),
    (procraft_core::message!("Canvas"), &icons::TAB_CANVAS),
    (procraft_core::message!("Share"), &icons::TAB_SHARE),
    (procraft_core::message!("Video"), &icons::TAB_VIDEO),
    (procraft_core::message!("Prefs"), &icons::TAB_PREFS),
    (procraft_core::message!("Help"), &icons::TAB_HELP),
    (procraft_core::message!("Plugins"), &icons::TAB_PLUGINS),
];

/// On a model, its own tab takes Video's place.
const MODEL_TABS: [(&str, &icons::Icon); 7] = [
    (procraft_core::message!("Add"), &icons::TAB_ADD),
    (procraft_core::message!("Canvas"), &icons::TAB_CANVAS),
    (procraft_core::message!("Share"), &icons::TAB_SHARE),
    (procraft_core::message!("3D"), &icons::TAB3_D),
    (procraft_core::message!("Prefs"), &icons::TAB_PREFS),
    (procraft_core::message!("Help"), &icons::TAB_HELP),
    (procraft_core::message!("Plugins"), &icons::TAB_PLUGINS),
];

/// The Plugins tab's place in the row (the last): its list of plugins in place of rows, the store
/// reached from it.
pub(crate) const PLUGINS_TAB: usize = 6;

/// The tab row: from 10 in, 374 wide (the six tabs it had, 54 wide and 10 apart, as measured), the
/// panel keeping its width; its tabs share it evenly, so seven are narrower. Their icons keep their
/// size.
const TABS_LEFT: f32 = 10.0;
const TABS_WIDTH: f32 = 374.0;
/// Room kept each side of a tab's name, so names never touch.
/// The least room kept between a row's label and what is beside it (its value, its switch).
const LABEL_GAP: f32 = 12.0;
const TAB_LABEL_INSET: f32 = 2.0;
/// A tab's name: 12, smaller where it doesn't fit its tab as all text is (see
/// [`crate::look::text_in`]).
const TAB_LABEL_MOST: f32 = 12.0;

/// The room a tab's name has, of `count` tabs.
fn tab_label_room(count: usize) -> f32 {
    TABS_WIDTH / count.max(1) as f32 - 2.0 * TAB_LABEL_INSET
}

/// What the rows show besides the settings: something to paste, and Animation or Page Assist,
/// Reference, the drawing guide and the side bar on.
#[derive(Default)]
pub struct Showing {
    pub can_paste: bool,
    pub animation: bool,
    pub pages: bool,
    pub time_lapse: bool,
    /// Something has been recorded (Replay and Export need it).
    pub time_lapse_recorded: bool,
    pub reference: bool,
    pub guide: bool,
    pub side_bar: bool,
    /// The artwork paints on a model: whether its 2D texture shows flat, and strokes reach
    /// through it.
    pub model: bool,
    pub model_flat: bool,
    pub paint_through: bool,
    /// The artwork is a plugin's: Share Image offers SVG too.
    pub svg: bool,
    /// What Share Image calls the files plugins make of the artwork's layers of kinds they add.
    pub plugin_exports: Vec<String>,
    /// The controls and actions plugins put in the Canvas tab, after its own rows.
    pub plugin_controls: Vec<PluginControl>,
    pub plugin_actions: Vec<PluginAction>,
    /// A plugin lets the bars move: Edit Layout follows those rows.
    pub edit_layout: bool,
}

/// The rows of what plugins put in the Canvas tab: each control as its card shows it, then each
/// action; none for none.
fn plugin_placed_rows(showing: &Showing) -> Vec<Row> {
    let controls = showing.plugin_controls.iter().map(|control| match control {
        PluginControl::Switch { control } => Row::Switch(kept_label(&control.label), control.on, None),
        PluginControl::Slider { control } if !plugin_slider_choices(control.clone()).is_empty() => {
            let shown = plugin_slider_shown(control.clone(), control.value);
            Row::Button(kept_label(&control.label), Some(kept_label(&shown)), None)
        }
        PluginControl::Slider { control } => Row::Slide(
            kept_label(&control.label),
            plugin_slider_shown(control.clone(), control.value),
            plugin_slider_along(control.clone(), control.value),
            SLIDE_HEIGHT,
            Slid::Plugin(0),
        ),
        PluginControl::File { control } => Row::Button(kept_label(&control.label), None, None),
        PluginControl::Texture { control } => Row::Button(kept_label(&control.label), None, None),
        PluginControl::Folder { control } => Row::Button(kept_label(&control.label), None, None),
        PluginControl::Colour { control } => Row::Button(kept_label(&control.label), None, None),
    });
    let actions = showing.plugin_actions.iter().map(|action| Row::Button(kept_label(&action.label), None, None));
    // each by its place, as far as a number counts
    controls
        .chain(actions)
        .take(usize::from(u8::MAX))
        .enumerate()
        .map(|(i, row)| {
            let at = Act::PluginPlaced(i as u8);
            match row {
                Row::Switch(label, on, _) => Row::Switch(label, on, Some(at)),
                Row::Slide(label, shown, along, tall, _) => {
                    Row::Slide(label, shown, along, tall, Slid::Plugin(i as u8))
                }
                Row::Button(label, value, _) => Row::Button(label, value, Some(at)),
                other => other,
            }
        })
        .collect()
}

/// `label` for as long as the app runs, each once: a row's words are kept so.
fn kept_label(label: &str) -> &'static str {
    static KEPT: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = kept.iter().find(|k| **k == label) {
        return found;
    }
    let leaked: &'static str = Box::leak(label.to_owned().into_boxed_str());
    kept.push(leaked);
    leaked
}

/// The groups of rows of tab `tab`.
fn groups(tab: usize, showing: &Showing, prefs: &Prefs) -> Vec<Vec<Row>> {
    use Row::{Button, Heading, Private, Slide, Switch};
    if showing.model && tab <= 3 {
        return model_groups(tab, showing);
    }
    match tab {
        0 => vec![
            vec![
                // swiped to the left, the first three and Paste put what they bring on a private
                // layer
                Private(
                    tr("Insert a file"),
                    tr("Insert a private file"),
                    Some(Act::InsertFile),
                    Some(Act::InsertPrivateFile),
                ),
                Private(
                    tr("Insert a photo"),
                    tr("Insert a private photo"),
                    Some(Act::InsertPhoto),
                    Some(Act::InsertPrivatePhoto),
                ),
                Private(tr("Take a photo"), tr("Take a private photo"), None, None),
                Button(tr("Add text"), None, Some(Act::AddText)),
            ],
            vec![
                Button(tr("Cut"), None, Some(Act::Cut)),
                Button(tr("Copy"), None, Some(Act::Copy)),
                Button(tr("Copy canvas"), None, Some(Act::CopyCanvas)),
                Private(
                    tr("Paste"),
                    tr("Paste Private"),
                    showing.can_paste.then_some(Act::Paste),
                    showing.can_paste.then_some(Act::PastePrivate),
                ),
            ],
        ],
        1 => vec![
            vec![Button(tr("Crop & Resize"), None, Some(Act::Crop))],
            vec![
                Switch(tr("Animation Assist"), showing.animation, Some(Act::AnimationAssist)),
                Switch(tr("Page Assist"), showing.pages, Some(Act::PageAssist)),
                Switch(tr("Drawing Guide"), showing.guide, Some(Act::DrawingGuide)),
                // greyed until the guide is on
                Button(tr("Edit Drawing Guide"), None, showing.guide.then_some(Act::EditGuide)),
            ],
            vec![Switch(tr("Reference"), showing.reference, Some(Act::Reference))],
            vec![
                Button(tr("Flip horizontal"), None, Some(Act::Flip { horizontal: true })),
                Button(tr("Flip vertical"), None, Some(Act::Flip { horizontal: false })),
            ],
            vec![Button(tr("Canvas information"), None, Some(Act::CanvasInfo))],
        ]
        .into_iter()
        // what plugins put here
        .chain(Some(plugin_placed_rows(showing)).filter(|rows| !rows.is_empty()))
        // and Edit Layout, while a plugin lets the bars move
        .chain(showing.edit_layout.then(|| vec![Button(tr(tr("Edit Layout")), None, Some(Act::EditLayout))]))
        .collect(),
        2 => vec![
            vec![
                Heading(tr("Share Image")),
                Button(tr("ProCraft"), None, Some(Act::Share(Format::Procraft))),
                Button("Procreate", None, Some(Act::Share(Format::Package))), // i18n: literal (a file format's name)
                Button(tr("PSD"), None, Some(Act::Share(Format::Psd))),
                Button(tr("PDF"), None, Some(Act::Share(Format::Pdf))),
                Button(tr("JPEG"), None, Some(Act::Share(Format::Jpeg))),
                Button(tr("PNG"), None, Some(Act::Share(Format::Png))),
                Button(tr("TIFF"), None, Some(Act::Share(Format::Tiff))),
            ]
            .into_iter()
            .chain(showing.svg.then_some(Button(tr("SVG"), None, Some(Act::Share(Format::Svg)))))
            // files plugins make of the artwork's layers, under their own names
            .chain(
                showing
                    .plugin_exports
                    .iter()
                    .enumerate()
                    .take(usize::from(u8::MAX))
                    .map(|(i, label)| Button(kept_label(label), None, Some(Act::PluginExport(i as u8)))),
            )
            .collect(),
            vec![
                Heading(tr("Share Layers")),
                Button(tr("PDF"), None, Some(Act::Share(Format::LayersPdf))),
                Button(tr("PNG Files"), None, Some(Act::Share(Format::LayerPngs))),
                Button(tr("Animated GIF"), None, Some(Act::AnimatedExport(Animated::Gif))),
                Button(tr("Animated PNG"), None, Some(Act::AnimatedExport(Animated::Png))),
                Button(tr("Animated MP4"), None, Some(Act::AnimatedExport(Animated::Mp4))),
                Button(tr("Animated HEVC"), None, Some(Act::AnimatedExport(Animated::Hevc))),
            ],
        ],
        3 => vec![
            vec![
                Button(tr("Time-lapse Replay"), None, showing.time_lapse_recorded.then_some(Act::TimeLapseReplay)),
                Switch(tr("Time-lapse Recording"), showing.time_lapse, Some(Act::TimeLapseRecording)),
            ],
            vec![Button(
                tr("Export time-lapse video"),
                None,
                showing.time_lapse_recorded.then_some(Act::ExportTimeLapse),
            )],
        ],
        4 => {
            let delay = prefs.rapid_undo_delay;
            let visibility = prefs.selection_visibility;
            vec![
                vec![
                    Switch(tr("Light interface"), prefs.light_interface, Some(Act::LightInterface)),
                    Switch(tr("Right-hand interface"), prefs.right_handed, Some(Act::RightHanded)),
                    Button(
                        tr("Brush scaling"),
                        Some(if prefs.brush_on_screen { "Screen" } else { "Canvas" }),
                        Some(Act::ScalingMenu),
                    ),
                    Switch(tr("Project canvas"), prefs.project_canvas, Some(Act::ProjectCanvas)),
                    Switch(tr("Brush cursor"), prefs.brush_cursor, Some(Act::BrushCursor)),
                    Button(tr("Advanced cursor settings"), None, Some(Act::Page(Page::Cursor))),
                ],
                vec![
                    Button(tr(tr("Pen buttons")), None, Some(Act::Page(Page::PenButtons))),
                    Button(tr("Pressure and Smoothing"), None, Some(Act::Page(Page::Pressure))),
                    Button(tr(tr("Gesture controls")), None, Some(Act::GestureControls)),
                ],
                vec![
                    Slide(
                        tr("Rapid undo delay"),
                        format!("{delay:.2}s"),
                        (delay - RAPID_UNDO_MIN_S) / (RAPID_UNDO_MAX_S - RAPID_UNDO_MIN_S),
                        SLIDE_HEIGHT,
                        Slid::RapidUndo,
                    ),
                    Slide(
                        tr("Selection mask visibility"),
                        format!("{:.1}%", visibility * 100.0),
                        visibility,
                        SLIDE_HEIGHT,
                        Slid::SelectionVisibility,
                    ),
                ],
                vec![Switch(tr("Size & Opacity sidebar"), showing.side_bar, Some(Act::SideBar))],
            ]
        }
        // the plugins' list, not rows
        PLUGINS_TAB => Vec::new(),
        _ => vec![
            vec![
                Button(tr("About ProCraft"), None, Some(Act::About)),
                Button(tr("Licences"), None, Some(Act::Licences)),
            ],
            vec![
                Button(tr("Keyboard shortcuts"), None, Some(Act::Shortcuts)),
                Button(tr("Advanced settings"), None, Some(Act::AdvancedSettings)),
                Button(tr("Share log"), None, Some(Act::ShareLog)),
            ],
        ],
    }
}

/// How tall the Plugins tab's list is (to its end, past what shows): Restricted mode, the store's
/// card, the heading, then a card each.
fn plugins_list_height(ctx: &egui::Context, prefs: &Prefs, store: &StoreUi, folds: &Folds) -> f32 {
    let painter = ctx.layer_painter(egui::LayerId::background());
    let all = prefs.plugins.plugins();
    let restricted_on = prefs.plugins.restricted();
    let searching = !store.installed_query.trim().is_empty();
    let list: Vec<&PluginInfo> = all.iter().filter(|p| store.matches(p)).collect();
    let cards: f32 = list
        .iter()
        .map(|p| plugin_height(&painter, p, ACTIONS_WIDTH - 24.0, &store.extra(p, restricted_on), folds))
        .sum();
    let gaps = GROUP_GAP * list.len().saturating_sub(1) as f32;
    let rows = if list.is_empty() && !searching { PLUGINS_EMPTY } else { cards + gaps };
    let restricted = restricted_height(&painter, restricted_on, ACTIONS_WIDTH - 24.0);
    let search = if store_pages::plugin_search_shows(all.len(), &store.installed_query) {
        store_pages::PLUGIN_SEARCH_HEIGHT
    } else {
        0.0
    };
    let head =
        restricted + GROUP_GAP + store_pages::browse_height(store.update_all_shows(restricted_on)) + GROUP_GAP + search;
    head + rows + 13.0
}

/// Pressure and Smoothing's sliders.
fn smoothing_rows(prefs: &Prefs) -> Vec<Row> {
    let percent = |v: f32| if v <= 0.0 { tr("None").to_owned() } else { format!("{:.1}%", v * 100.0) };
    vec![
        Row::Slide(tr("Stabilization"), percent(prefs.stabilization), prefs.stabilization, 64.0, Slid::Stabilization),
        Row::Slide(
            tr("Motion Filtering"),
            percent(prefs.motion_filtering),
            prefs.motion_filtering,
            64.0,
            Slid::MotionFiltering,
        ),
        Row::Slide(
            tr("Motion Filtering Expression"),
            percent(prefs.motion_expression),
            prefs.motion_expression,
            64.0,
            Slid::MotionExpression,
        ),
    ]
}

/// A group's height: its heading, its rows and the lines between them (none between sliders).
fn group_height(rows: &[Row]) -> f32 {
    let mut height = 0.0;
    let mut last: Option<&Row> = None;
    for row in rows {
        if let Row::Heading(_) = row {
            height += HEADING_HEIGHT;
            continue;
        }
        if last.is_some_and(|l| !(matches!(l, Row::Slide(..)) && matches!(row, Row::Slide(..)))) {
            height += 1.0;
        }
        height += row.height();
        last = Some(row);
    }
    height
}

/// A choice group's height: its rows and the lines between those beside no chosen one.
fn choices_height(n: usize, chosen: usize) -> f32 {
    let lines = (1..n).filter(|&i| i != chosen && i - 1 != chosen).count();
    CHOICE_HEIGHT * n as f32 + lines as f32
}

#[derive(Default)]
pub struct Actions {
    /// The tab open (kept between runs in the settings).
    tab: Option<usize>,
    /// The tab whose rows show, and since when they change: the old rows fade out, then the new
    /// ones fade in.
    shown_tab: Option<usize>,
    tab_fade: Option<(Instant, usize)>,
    page: Page,
    /// The page last shown, and a page pushed in or going back: the page it leaves, since when,
    /// and whether it went forward.
    last_page: Page,
    page_move: Option<(Page, Instant, bool)>,
    /// Brush scaling's menu, and the row it hangs from.
    scaling: Menu,
    scaling_row: Option<Rect>,
    /// Pressure and Smoothing's curve.
    curve: crate::curve::CurveEditor,
    /// The artwork paints on a model: its tabs have 3D in Video's place.
    model_tabs: bool,
    /// The rows with a private action swiped (by group and row), until the tab changes or the
    /// panel closes.
    swipes: Swipes,
    /// A plugin's or plugin's slider under the pointer: its key, and where it has gone.
    plugin_moved: Option<(String, f32)>,
    /// The key of a plugin's action tapped, for the app to run.
    plugin_action: Option<String>,
    /// Pen buttons: the button whose choices are listed (true: the second), or none.
    pen_picking: Option<bool>,
    /// A plugin's choice menu, and the setting it picks for.
    plugin_menu: Menu,
    plugin_choice: Option<PluginChoice>,
    /// A plugin's texture row clicked: the control's key, for the Textures sheet (interface 15).
    /// Or its colour row: the colour, and the swatch's place in the window, for its wheel.
    asked: Asked,
    /// Which plugins' settings are unfolded on their cards.
    folds: Folds,
    /// A plugin's colour being picked on the wheel (interface 25).
    colouring: Option<Colouring>,
    /// Remove tapped on a plugin's card: the question it asks, and the plugin's id.
    removing: Alert,
    /// Restricted mode being turned off: the warning it asks first.
    restricting: Alert,
    remove_what: Option<String>,
    /// A press on a plugin card's head, followed until let go.
    card_press: Option<CardPress>,
    /// Where each card was last drawn, by its place on the page, for a lifted card to land.
    card_rects: Vec<(usize, Rect)>,
    /// The plugin store: Browse and a plugin's page.
    pub(crate) store: StoreUi,
}

/// A press on a plugin card's head, followed until let go: whose card (its place and id), where and
/// when it went down, where on the card it took hold, where the pointer is now, whether it was held
/// still long enough to lift the card, and whether it moved first (then the list has it, to scroll).
#[derive(Clone)]
struct CardPress {
    card: usize,
    id: String,
    origin: Pos2,
    since: Instant,
    grab: egui::Vec2,
    last: Pos2,
    lifted: bool,
    spent: bool,
}

/// A plugin's setting whose every step has a name, as a row that opens a menu of them: the
/// setting, the row it hangs from, and whether the row was just clicked.
#[derive(Clone)]
struct PluginChoice {
    slider: PluginSlider,
    row: Rect,
    clicked: bool,
}

/// What a card's rows were clicked for, for what opens over the panel: a texture control's key, or a
/// colour with its swatch as the window shows it.
#[derive(Default)]
struct Asked {
    texture: Option<String>,
    colour: Option<(PluginColour, Rect)>,
    /// The slider the pointer holds that shows what it sets as it goes, or floats while it is held
    /// ([`Actions::hold_slider`]).
    hold: Option<HeldSlide>,
    /// The press on a slider's row, until it lets go.
    press: Option<SlidePress>,
    /// The slider whose knob was last clicked, and when: a click there again soon after is a
    /// double-click.
    knob: Option<(String, f64)>,
    /// A double-click just took a slider back to what it starts at: what that sizes is there at once.
    reset: bool,
}

/// A press on the row of the slider kept under `key`.
struct SlidePress {
    key: String,
    /// Where it began, if that is on the knob and it has not moved since: it sets nothing yet.
    knob: Option<Pos2>,
    /// Where it began, if that is beside the knob.
    beside: Option<Pos2>,
    /// It holds the slider, or did: that is let go once, however long the press goes on.
    spent: bool,
}

/// What a press on a slider's row does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pressed {
    /// The slider goes there (0 to 1 along its track).
    To(f32),
    /// Back to what it starts at.
    Reset,
}

impl Asked {
    /// What the pointer does on the row at `cell` of `slider`, its knob now `along`: a press sends the
    /// knob there and holds it, one on the knob itself nothing until it moves, and a second click on
    /// the knob takes it back to what it starts at, if it says so.
    fn pressed(
        &mut self,
        ui: &Ui,
        cell: Rect,
        id: (usize, usize),
        slider: &PluginSlider,
        along: f32,
    ) -> Option<Pressed> {
        let response = slide_response(ui, cell, id);
        if !response.is_pointer_button_down_on() && !response.clicked() {
            return None;
        }
        let at = response.interact_pointer_pos()?;
        let (soon, slack) =
            ui.ctx().options(|o| (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
        if self.press.as_ref().is_none_or(|p| p.key != slider.key) {
            let reach = if ui.input(egui::InputState::any_touches) { KNOB_TOUCH } else { KNOB_CLICK };
            let on = at - cell.min;
            let on_knob = plugin_slider_on_knob(on.x, on.y, cell.width(), along, reach);
            let (knob, beside) = if on_knob { (Some(at), None) } else { (None, Some(at)) };
            self.press = Some(SlidePress { key: slider.key.clone(), knob, beside, spent: false });
        }
        let press = self.press.as_mut()?;
        if press.knob.is_some_and(|from| from.distance(at) > slack) {
            press.knob = None;
        }
        if press.knob.is_none() {
            self.knob = None;
            return Some(Pressed::To(slide_along(cell, at)));
        }
        if !response.clicked() {
            return None;
        }
        let now = ui.input(|i| i.time);
        let again = self.knob.take().is_some_and(|(key, then)| key == slider.key && now - then <= soon);
        if again {
            return slider.resets_to.map(|_| Pressed::Reset);
        }
        self.knob = Some((slider.key.clone(), now));
        None
    }
}

/// How near its middle a finger, and the mouse, take a slider's knob.
const KNOB_TOUCH: f32 = 16.0;
const KNOB_CLICK: f32 = 10.0;

/// A slider's row as the pointer took it: until it lets go the value goes by where the pointer is on
/// that, whatever it sets moves (the interface's size, its own row with it). One that lifts is
/// meanwhile in a small floating window over everything, where and as big as its row was, and then
/// goes back into its row; any other stays in its row.
struct HeldSlide {
    slider: PluginSlider,
    /// The row as it was laid out, its way to the window's points then, and the size of those.
    cell: Rect,
    to_window: TSTransform,
    zoom: f32,
    /// Where the row is laid out by now (the window's points), for the slider to go back into.
    home: Rect,
    /// Where the press began, and where the row was laid out as it first moved: a click alone lifts
    /// nothing. Both as at 100 %, for the interface may be on its way to another size by then.
    pressed: Option<Pos2>,
    from: Option<Rect>,
    /// Where the pointer has the slider, and the value last set.
    value: f32,
    told: f32,
    /// What the interface's size goes by, if that is what the slider sets, and how big it shows: no
    /// plugin is told until the slider is let go.
    size: Option<(Arc<SizeDrag>, f32)>,
    /// Let go, to keep what it is at or to go back; and that done.
    let_go: Option<bool>,
    over: bool,
    /// How far out of its row the slider is (0 to 1).
    lift: f32,
    /// Once it was first shown.
    ground: Option<Ground>,
}

/// What a held slider's window is filled with: what its row lies on, so that it is the same colour out of
/// it.
struct Ground {
    /// The card's fill on the panel's, with nothing to show through that.
    fill: Color32,
    /// What the canvas shows through them, on its way since then.
    coming: Option<(mpsc::Receiver<Option<ColorImage>>, Instant)>,
    picture: Option<egui::TextureHandle>,
}

impl Ground {
    /// What a card lies on at `at` (points), over `session`'s canvas if there is one.
    fn at(ctx: &egui::Context, session: Option<&Arc<CanvasSession>>, at: Rect) -> Ground {
        let (frost, card) = (panel::frost_now(ctx), argb(ACTIONS_GROUP));
        let fill = panel::laid_over(card, panel::opaque(frost));
        let coming = session.filter(|_| frost.a() < 255).and_then(|s| Self::behind(ctx, s.clone(), at, frost, card));
        Ground { fill, coming, picture: None }
    }

    /// What `session`'s canvas shows there through `card` on `frost`, on its way.
    fn behind(
        ctx: &egui::Context,
        session: Arc<CanvasSession>,
        at: Rect,
        frost: Color32,
        card: Color32,
    ) -> Option<(mpsc::Receiver<Option<ColorImage>>, Instant)> {
        let at = at * ctx.pixels_per_point();
        let (left, top) = (at.left().floor(), at.top().floor());
        let (wide, tall) = ((at.right().ceil() - left) as u32, (at.bottom().ceil() - top) as u32);
        let (send, coming) = mpsc::channel();
        // off the window's thread: the canvas is read once the GPU has drawn it
        let name = "behind a slider".to_owned(); // i18n: literal
        let read = std::thread::Builder::new().name(name).spawn(move || {
            let picture = session.behind(left as i32, top as i32, wide, tall).map(|behind| {
                let lit =
                    |p: &[u8; 4]| panel::laid_over(card, panel::laid_over(frost, Color32::from_rgb(p[0], p[1], p[2])));
                let pixels = behind.pixels.as_chunks::<4>().0.iter().map(lit).collect();
                ColorImage::new([behind.width as usize, behind.height as usize], pixels)
            });
            let _ = send.send(picture);
        });
        read.is_ok().then(|| (coming, Instant::now()))
    }

    /// Whether it is there, or was waited for long enough.
    fn ready(&mut self, ctx: &egui::Context) -> bool {
        let Some((coming, since)) = &self.coming else { return true };
        match coming.try_recv() {
            Ok(picture) => {
                self.picture = picture.map(|p| ctx.load_texture("held slider", p, egui::TextureOptions::LINEAR)); // i18n: literal
                self.coming = None;
                true
            }
            Err(_) => since.elapsed() > GROUND_WAIT,
        }
    }
}

/// The room round a held slider in its window, and how near the screen's edges that comes.
const HELD_ROOM: f32 = 8.0;
const HELD_INSET: f32 = 4.0;
/// How long a slider takes out of its row into its window, and back (s).
const HELD_LIFT_S: f32 = 0.15;
/// The longest it waits in its row for what is behind that to be read.
const GROUND_WAIT: Duration = Duration::from_millis(60);

/// The window of a slider whose row is at `row`: round it, moved as little as has it whole in
/// `screen`.
fn held_window(row: Rect, screen: Rect) -> Rect {
    let window = row.expand(HELD_ROOM);
    let room = screen.shrink(HELD_INSET);
    let shift = |from: f32, to: f32, least: f32, most: f32| {
        if to - from > most - least { 0.0 } else { (least - from).max(0.0) - (to - most).max(0.0) }
    };
    window.translate(vec2(
        shift(window.left(), window.right(), room.left(), room.right()),
        shift(window.top(), window.bottom(), room.top(), room.bottom()),
    ))
}

/// From points `zoom` big to those at 100 %.
fn at_full(zoom: f32) -> TSTransform {
    TSTransform::from_scaling(zoom)
}

impl HeldSlide {
    /// `slider`'s row at `cell` taken, `along` it (0..1), in the interface as `plugins` have it.
    fn new(
        ctx: &egui::Context,
        plugins: &procraft_core::Plugins,
        slider: PluginSlider,
        cell: Rect,
        along: f32,
        pressed: Option<Pos2>,
    ) -> HeldSlide {
        let (to_window, zoom) = (panel::to_window(ctx), ctx.zoom_factor());
        let window = ctx.content_rect().size() * zoom;
        let size = plugins.size_drag(slider.clone(), window.x, window.y).map(|drag| {
            let shown = drag.shown(0.0);
            (drag, shown)
        });
        let (told, home) = (slider.value, to_window.mul_rect(cell));
        let mut held = HeldSlide {
            slider,
            cell,
            to_window,
            zoom,
            home,
            pressed: pressed.map(|at| at_full(zoom).mul_pos(to_window.mul_pos(at))),
            from: pressed.is_none().then(|| at_full(zoom).mul_rect(home)),
            value: told,
            told,
            size,
            let_go: None,
            over: false,
            lift: 0.0,
            ground: None,
        };
        held.value = held.value_at(along);
        held
    }

    /// The value `along` (0..1) the track: one that sizes the interface on no step.
    fn value_at(&self, along: f32) -> f32 {
        self.size
            .as_ref()
            .map_or_else(|| plugin_slider_at(self.slider.clone(), along), |(drag, _)| drag.value_at(along))
    }

    /// From the row as laid out to the window's points while those are `zoom` big.
    fn place(&self, zoom: f32) -> TSTransform {
        TSTransform::from_scaling(self.zoom / zoom) * self.to_window
    }

    /// The value with the pointer at `at` (points `zoom` big).
    fn at(&self, at: Pos2, zoom: f32) -> f32 {
        self.value_at(slide_along(self.cell, self.place(zoom).inverse() * at))
    }

    /// Whether it is dragged out of its row, or on its way back into it.
    fn floats(&self) -> bool {
        self.slider.lifts && self.from.is_some()
    }

    /// Where the slider goes now: back to what it had if it was taken away.
    fn goal(&self) -> f32 {
        if self.let_go == Some(false) { self.slider.value } else { self.value }
    }

    /// `seconds` on: what it sets follows it, told to `plugins` as the slider is let go if it is the
    /// interface's size, else as it changes. Out of its row once its window is `ready`. Whether to keep
    /// what changed, if anything did.
    fn go(&mut self, plugins: &procraft_core::Plugins, seconds: f32, ready: bool) -> Option<bool> {
        let goal = self.goal();
        let mut changed = None;
        if !self.over {
            let there = match &mut self.size {
                Some((drag, shown)) => {
                    drag.aim(goal);
                    *shown = drag.shown(seconds);
                    drag.there()
                }
                None => {
                    // (any but a live one only as it is let go)
                    if goal != self.told && (self.slider.live || self.let_go == Some(true)) {
                        self.told = goal;
                        plugins.set_slider(self.slider.key.clone(), goal);
                        changed = Some(false);
                    }
                    true
                }
            };
            if let Some(keep) = self.let_go.filter(|_| there) {
                self.over = true;
                if self.size.is_some() {
                    changed = keep.then(|| plugins.set_size(self.slider.key.clone(), goal).is_some());
                } else {
                    changed = Some(keep);
                }
            }
        }
        let by = if self.floats() && (self.lift > 0.0 || ready) {
            seconds.clamp(0.0, 1.0 / 30.0) / HELD_LIFT_S
        } else {
            0.0
        };
        self.lift = if self.over { self.lift - by } else { self.lift + by }.clamp(0.0, 1.0);
        changed
    }

    /// Back in its row: over.
    fn back(&self) -> bool {
        self.over && self.lift <= 0.0
    }

    /// Whether it goes on by itself: following the pointer, or on its way out of its row or back.
    fn moving(&self) -> bool {
        self.over
            || self.let_go.is_some()
            || (self.floats() && self.lift < 1.0)
            || self.size.as_ref().is_some_and(|(drag, _)| !drag.there())
    }

    /// The slider in its window, if it lifts, the interface's points `ctx`'s zoom big.
    fn show(&self, ctx: &egui::Context) {
        let place = self.place(ctx.zoom_factor());
        let out = 1.0 - (1.0 - self.lift) * (1.0 - self.lift);
        let window = held_window(self.cell, place.inverse().mul_rect(ctx.content_rect()));
        let there = window.min + Vec2::splat(HELD_ROOM) - self.cell.min;
        // between its row, where that is by now, and its window; as big as the row there
        let from = self.from.filter(|_| !self.over).map(|from| at_full(ctx.zoom_factor()).inverse().mul_rect(from));
        let home = place.inverse().mul_rect(from.unwrap_or(self.home));
        let scale = 1.0 + (home.width() / self.cell.width() - 1.0) * (1.0 - out);
        let min = home.min + (self.cell.min + there - home.min) * out;
        let shown = place
            * TSTransform::from_translation(min.to_vec2())
            * TSTransform::from_scaling(scale)
            * TSTransform::from_translation(-self.cell.min.to_vec2());
        let layer = egui::LayerId::new(Order::Tooltip, Id::unique("held slider")); // i18n: literal
        ctx.set_transform_layer(layer, shown);
        let painter = ctx.layer_painter(layer).with_clip_rect(Rect::EVERYTHING);
        let own = window.translate(-there);
        let grown = Rect::from_min_max(
            self.cell.min + (own.min - self.cell.min) * out,
            self.cell.max + (own.max - self.cell.max) * out,
        );
        if let Some(ground) = &self.ground {
            panel::window_look(&painter, grown, ground.fill, ground.picture.as_ref().map(|p| p.id()), out);
        }
        let goal = self.goal();
        let (told, along) =
            (plugin_slider_shown(self.slider.clone(), goal), plugin_slider_along(self.slider.clone(), goal));
        slide_look(&painter, self.cell, &self.slider.label, &told, along);
    }
}

/// A plugin's colour on the app's own colour wheel: which, its swatch in the window, and the wheel.
struct Colouring {
    colour: PluginColour,
    swatch: Rect,
    wheel: CompactColours,
}

/// Where a colour wheel `size` big opens for the swatch at `swatch` in window `screen`
/// ([`procraft_core::colour_wheel_place`]): its place, its arrow's tip (off it for none) and whether the
/// arrow is under it. The side is the one its tallest page fits, so it stays as the page changes.
fn wheel_place(swatch: Rect, size: egui::Vec2, screen: Rect) -> (Rect, f32, bool) {
    let at = swatch.translate(-screen.min.to_vec2());
    let tallest = crate::compact_colours::TALLEST;
    let place =
        colour_wheel_place(at.center().x, at.top(), at.bottom(), size.x, tallest, screen.width(), screen.height());
    let left = screen.left() + place.left;
    let rect = |top: f32| Rect::from_min_size(pos2(left, top), size);
    match place.side {
        ColourWheelSide::Above => (rect(swatch.top() - size.y), left + place.tip, true),
        ColourWheelSide::Below => (rect(swatch.bottom()), left + place.tip, false),
        ColourWheelSide::Over => (rect(screen.top() + place.top), f32::NEG_INFINITY, true),
    }
}

type Swipes = HashMap<(usize, usize), Swipe>;

/// A private row's slide: under a drag, where it is; otherwise settling from `from` towards open
/// or closed since `since` (seconds).
#[derive(Clone, Copy, Debug, Default)]
struct Swipe {
    dragging: Option<f32>,
    from: f32,
    open: bool,
    since: f64,
}

impl Swipe {
    /// How far it is slid open at `now` (0 closed, [`PRIVATE_SLIDE`] open).
    fn at(&self, now: f64) -> f32 {
        if let Some(d) = self.dragging {
            return d;
        }
        let to = if self.open { PRIVATE_SLIDE } else { 0.0 };
        let k = ((now - self.since) as f32 / PRIVATE_SETTLE_S).clamp(0.0, 1.0);
        self.from + (to - self.from) * crate::look::spring(PRIVATE_SETTLE_S, 0.8, 0.2, k)
    }

    /// Settling open or closed from where it is.
    fn settle(&mut self, open: bool, now: f64) {
        self.from = self.at(now);
        self.dragging = None;
        self.open = open;
        self.since = now;
    }
}

impl Actions {
    /// Row `i` of what plugins put in the Canvas tab ([`Act::PluginPlaced`]) tapped: a switch flipped
    /// or a named setting moved to its next name (a setting changed), or an action to run.
    fn plugin_placed(&mut self, showing: &Showing, prefs: &mut Prefs, i: u8) -> Option<Act> {
        let i = usize::from(i);
        let Some(control) = showing.plugin_controls.get(i) else {
            let action = showing.plugin_actions.get(i.checked_sub(showing.plugin_controls.len())?)?;
            self.plugin_action = Some(action.key.clone());
            return Some(Act::PluginAction);
        };
        let changed = match control {
            PluginControl::Switch { control } => prefs.plugins.set_switch(control.key.clone(), !control.on),
            PluginControl::Slider { control } => {
                let count = plugin_slider_choices(control.clone()).len().max(1) as u32;
                let next = (plugin_slider_chosen(control.clone(), control.value) + 1) % count;
                let to = plugin_slider_choice(control.clone(), next);
                prefs.plugins.set_slider(control.key.clone(), to).is_some()
            }
            PluginControl::File { .. }
            | PluginControl::Texture { .. }
            | PluginControl::Folder { .. }
            | PluginControl::Colour { .. } => false,
        };
        changed.then_some(Act::Prefs)
    }

    /// The key of the plugin action last tapped, once ([`Act::PluginAction`]).
    pub fn take_plugin_action(&mut self) -> Option<String> {
        self.plugin_action.take()
    }

    /// The key of the texture control whose row was last clicked, once: its Textures sheet opens.
    pub fn take_textures_asked(&mut self) -> Option<String> {
        self.asked.texture.take()
    }

    /// The slider held, once a frame after the panel: in its window over everything where it was
    /// taken, if it lifts, and what the pointer sets it to. Whether to keep what changed, if anything did: only as
    /// it is let go. A touch taken away has it go back to where it was.
    /// `session`: the canvas under the panel, if there is one.
    pub fn hold_slider(
        &mut self,
        ctx: &egui::Context,
        prefs: &Prefs,
        session: Option<&Arc<CanvasSession>>,
    ) -> Option<bool> {
        if self.asked.hold.as_ref().is_some_and(HeldSlide::back) {
            self.asked.hold = None;
        }
        let held = self.asked.hold.as_mut()?;
        let (zoom, slack) = (ctx.zoom_factor(), ctx.options(|o| o.input_options.max_click_dist));
        // (where the pointer is by this frame's events alone: an earlier one's were in the points then)
        let (at, down, cancelled, seconds) = ctx.input(|i| {
            let at = i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerMoved(at) | egui::Event::PointerButton { pos: at, .. } => Some(*at),
                _ => None,
            });
            let cancel = |e: &egui::Event| matches!(e, egui::Event::Touch { phase: egui::TouchPhase::Cancel, .. });
            (at, i.pointer.any_down(), i.events.iter().any(cancel), i.unstable_dt)
        });
        // (its row was drawn this frame if it leaves that only now)
        let out = held.floats();
        if held.let_go.is_none() {
            if let Some(at) = at.filter(|_| !cancelled) {
                let on = at_full(zoom).mul_pos(panel::to_window(ctx).mul_pos(at));
                if held.from.is_none() && held.pressed.is_none_or(|from| from.distance(on) > slack) {
                    held.from = Some(at_full(zoom).mul_rect(held.home));
                }
                held.value = held.at(at, zoom);
            }
            if cancelled || !down {
                held.let_go = Some(!cancelled);
            }
        }
        let row = held.place(zoom).mul_rect(held.cell.expand(HELD_ROOM));
        let ready = held.slider.lifts && held.ground.get_or_insert_with(|| Ground::at(ctx, session, row)).ready(ctx);
        let changed = held.go(&prefs.plugins, seconds, ready);
        if changed.is_some() || held.moving() {
            ctx.request_repaint();
        }
        if out {
            held.show(ctx);
        }
        changed
    }

    /// Whether a slider was just taken back to what it starts at; said once.
    pub fn take_reset(&mut self) -> bool {
        std::mem::take(&mut self.asked.reset)
    }

    /// How big the interface, or a part of it, shows while a slider that sizes it is held, or on its
    /// way to where that was let go.
    pub fn held_size(&self) -> Option<(Option<procraft_core::InterfacePart>, f32)> {
        let held = self.asked.hold.as_ref().filter(|h| !h.over)?;
        held.size.as_ref().map(|(drag, shown)| (drag.part(), *shown))
    }

    /// The colour wheel over everything while a plugin's colour is picked: a colour row just clicked
    /// opens it, a drag sets the colour as it goes, a click off it or Escape closes it. Palettes and
    /// Harmony as the Colours panel has them (`palettes`, `harmony`, on a canvas in P3 if `p3`). True
    /// when the colour changed.
    pub fn colour_wheel(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        prefs: &mut Prefs,
        (palettes, harmony, p3): (&procraft_core::Palettes, crate::colours::HarmonyKind, bool),
    ) -> bool {
        if let Some((colour, swatch)) = self.asked.colour.take() {
            let rgb = plugin_colour_rgb(colour.clone());
            let mut wheel = CompactColours::new(rgb, 0.0);
            // as its sliders have it, so a grey or black keeps its hue
            wheel.hsv = [colour.hue.value / 360.0, colour.saturation.value, colour.brightness.value];
            wheel.before = Some(wheel.hsv);
            self.colouring = Some(Colouring { colour, swatch, wheel });
        }
        let Some(open) = self.colouring.as_mut() else { return false };
        let (rect, tip, below) = wheel_place(open.swatch, open.wheel.size(), ctx.content_rect());
        open.wheel.arrow_below = below;
        let picked = open.wheel.show(ctx, look, rect, tip, palettes, harmony, p3);
        match picked {
            Some(Picked::Colour(_)) => {
                // no further than its sliders go
                let [h, s, b] = open.wheel.hsv;
                if let [h, s, b] = plugin_colour_within(open.colour.clone(), h, s, b)[..] {
                    open.wheel.hsv = [h, s, b];
                }
                let [h, s, b] = open.wheel.hsv;
                !prefs.plugins.set_colour(open.colour.key.clone(), h, s, b).is_empty()
            }
            picked => {
                if picked == Some(Picked::Closed) || crate::ui::escape(ctx) {
                    self.colouring = None;
                }
                false
            }
        }
    }

    /// The colour wheel's hex keypad takes the keys.
    pub fn takes_keys(&self) -> bool {
        self.colouring.as_ref().is_some_and(|c| c.wheel.takes_keys())
    }

    /// Shows the panel hanging from `button`; returns where it is (points) and what a row asked. A setting changed in `prefs` returns
    /// [`Act::Prefs`].
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        button: Rect,
        showing: &Showing,
        prefs: &mut Prefs,
        backdrops: &mut Vec<f32>,
    ) -> (Rect, Option<Act>) {
        let screen = panel::screen(ctx);
        let (left, arrow_x) = panel::place(ctx, ACTIONS_WIDTH, button.center().x);
        let top = screen.top() + pc::BAR_HEIGHT;
        let tab = *self.tab.get_or_insert(prefs.actions_tab);
        let rows_alpha = self.tab_fade(ctx, tab);
        let shown_tab = self.shown_tab.unwrap_or(tab);
        let groups = groups(shown_tab, showing, prefs);
        // the Plugins tab: its list in place of rows
        let plugin_rows = (shown_tab == PLUGINS_TAB).then(|| plugins_list_height(ctx, prefs, &self.store, &self.folds));
        self.model_tabs = showing.model;
        let header = 12.0 + 44.0;
        let content_of = |page: Page| {
            panel::ARROW_HEIGHT
                + match page {
                    Page::Tabs => match plugin_rows {
                        Some(rows) => 22.0 + 34.0 + 60.0 + 20.0 + rows.min(MOST_ROWS),
                        None => {
                            let rows: f32 = groups.iter().map(|g| group_height(g)).sum::<f32>()
                                + GROUP_GAP * (groups.len().saturating_sub(1)) as f32;
                            22.0 + 34.0 + 60.0 + 20.0 + rows.min(MOST_ROWS) + 11.0
                        }
                    },
                    Page::Cursor => {
                        let heading = 21.0 + 8.0;
                        header
                            + 8.0
                            + 6.0
                            + heading
                            + choices_height(3, prefs.cursor_shows as usize)
                            + 28.0
                            + heading
                            + choices_height(3, prefs.cursor_style as usize)
                            + 13.0
                    }
                    Page::Pressure => {
                        let curve = ACTIONS_WIDTH - 24.0 - 14.0;
                        let rows = 20.0
                            + group_height(&smoothing_rows(prefs))
                            + 16.0
                            + ROW_HEIGHT
                            + 24.0
                            + 19.0
                            + curve
                            + 27.0
                            + ROW_HEIGHT
                            + 13.0;
                        header + rows.min(MOST_ROWS)
                    }
                    Page::PenButtons => {
                        let rows = match self.pen_picking {
                            Some(_) => {
                                let plugins = prefs.plugins.actions_in(procraft_core::PluginPlace::Pen).len();
                                let n = procraft_core::pen_button_choices().len() + plugins;
                                8.0 + choices_height(n, 0) + 13.0
                            }
                            None => 8.0 + 2.0 * (6.0 + 21.0 + 8.0 + CHOICE_HEIGHT) + 13.0,
                        };
                        header + rows.min(MOST_ROWS)
                    }
                }
        };
        // a page pushed in slides in from the right as the one it covers slides off to the left;
        // going back, the page goes at once as the one under it slides back in; the panel's
        // height follows
        let moving = self.page_move.map(|(from, since, forward)| {
            let t = since.elapsed().as_secs_f32() / PAGE_SLIDE_S;
            (from, cubic_bezier(0.25, 0.1, 0.25, 1.0, t), forward, t >= 1.0)
        });
        let content = match moving {
            Some((from, e, _, _)) => content_of(from) + (content_of(self.page) - content_of(from)) * e,
            None => content_of(self.page),
        };
        if moving.is_some_and(|m| m.3) {
            self.page_move = None;
        } else if moving.is_some() {
            ctx.request_repaint();
        }
        let height = content.min(screen.bottom() - BOTTOM_MARGIN - top);
        let rect = Rect::from_min_size(pos2(left, top), vec2(ACTIONS_WIDTH, height));
        let rect = panel::hung_rect(ctx, rect, content, BOTTOM_MARGIN);
        let mut tapped = None;
        let page = self.page;
        panel::area(ctx, Id::unique("actions panel"), rect).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click());
            panel::frame(ui, look, "actions frame", rect, arrow_x, backdrops);
            let body = panel::body_in(ui.ctx(), rect);
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                let width = body.width();
                let (shift, leaving) = match moving {
                    Some((from, e, true, false)) => (width * (1.0 - e), Some((from, -width * e))),
                    Some((_, e, false, false)) => (-width * (1.0 - e), None),
                    _ => (0.0, None),
                };
                // the page it leaves, only seen
                if let Some((from, dx)) = leaving {
                    let _ = self.page_view(ui, look, from, body.translate(vec2(dx, 0.0)), &groups, prefs, rows_alpha);
                }
                tapped = self.page_view(ui, look, page, body.translate(vec2(shift, 0.0)), &groups, prefs, rows_alpha);
                if leaving.is_some() || shift != 0.0 {
                    tapped = None;
                }
            });
        });
        // what the panel does itself
        let mut act = match tapped {
            Some(Tapped::Act(Act::Page(page))) => {
                self.page = page;
                self.pen_picking = None;
                None
            }
            Some(Tapped::Act(Act::ScalingMenu)) => {
                self.scaling.open();
                None
            }
            Some(Tapped::Act(Act::LightInterface)) => {
                prefs.light_interface = !prefs.light_interface;
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::TipAttachment)) => {
                prefs.tip_attached = !prefs.tip_attached;
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::RightHanded)) => {
                prefs.right_handed = !prefs.right_handed;
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::BrushCursor)) => {
                prefs.brush_cursor = !prefs.brush_cursor;
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::ProjectCanvas)) => {
                prefs.project_canvas = !prefs.project_canvas;
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::ResetInput)) => {
                prefs.reset_input();
                Some(Act::Prefs)
            }
            Some(Tapped::Act(Act::PluginPlaced(i))) => self.plugin_placed(showing, prefs, i),
            Some(Tapped::Act(a)) => Some(a),
            Some(Tapped::Slid(Slid::Plugin(i), at)) => {
                let slider = match showing.plugin_controls.get(usize::from(i)) {
                    Some(PluginControl::Slider { control }) => Some(control.clone()),
                    _ => None,
                };
                let to = slider.map(|s| (s.key.clone(), plugin_slider_at(s, at.clamp(0.0, 1.0))));
                to.and_then(|(key, to)| prefs.plugins.set_slider(key, to)).map(|_| Act::Prefs)
            }
            Some(Tapped::Slid(which, at)) => {
                let at = at.clamp(0.0, 1.0);
                match which {
                    Slid::RapidUndo => {
                        prefs.rapid_undo_delay = RAPID_UNDO_MIN_S + at * (RAPID_UNDO_MAX_S - RAPID_UNDO_MIN_S);
                    }
                    Slid::SelectionVisibility => prefs.selection_visibility = at,
                    Slid::Stabilization => prefs.stabilization = at,
                    Slid::MotionFiltering => prefs.motion_filtering = at,
                    Slid::MotionExpression => prefs.motion_expression = at,
                    Slid::Plugin(_) => {}
                }
                Some(Act::Prefs)
            }
            None => None,
        };
        // another tab, kept
        if let Some(tab) = self.tab.filter(|t| *t != prefs.actions_tab) {
            prefs.actions_tab = tab;
            act = act.or(Some(Act::Prefs));
        }
        if self.scaling_menu(ctx, look, prefs, backdrops) {
            act = Some(Act::Prefs);
        }
        // a plugin's menu goes with its tab
        if self.page != Page::Tabs || self.shown_tab != Some(PLUGINS_TAB) {
            self.plugin_menu.close();
        }
        if self.plugin_menu(ctx, look, prefs, backdrops) {
            act = Some(Act::Prefs);
        }
        if self.remove_question(ctx, look, prefs) {
            act = Some(Act::Prefs);
        }
        if self.restricted_question(ctx, look, prefs) {
            act = Some(Act::Prefs);
        }
        if self.page != Page::Pressure {
            self.curve.close();
        }
        if self.curve.menu(ctx, &mut prefs.curve) {
            act = Some(Act::Prefs);
        }
        // another page: it slides in
        if self.page != self.last_page {
            self.page_move = Some((self.last_page, Instant::now(), self.page.depth() > self.last_page.depth()));
            self.last_page = self.page;
            ctx.request_repaint();
        }
        (rect, act)
    }

    /// Page `page` of the panel in `body`, the tabs' rows shown `rows_alpha`.
    #[allow(clippy::too_many_arguments)]
    fn page_view(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        page: Page,
        body: Rect,
        groups: &[Vec<Row>],
        prefs: &mut Prefs,
        rows_alpha: f32,
    ) -> Option<Tapped> {
        match page {
            Page::Tabs => self.tabs(ui, look, body, groups, prefs, rows_alpha),
            Page::Cursor => self.cursor_page(ui, look, body, prefs),
            Page::Pressure => self.pressure_page(ui, look, body, prefs),
            Page::PenButtons => self.pen_buttons_page(ui, look, body, prefs),
        }
    }

    /// How much the rows show as the tab changes to `tab`: the old ones fade out (0.1 s), then
    /// the new ones fade in (0.2 s).
    fn tab_fade(&mut self, ctx: &egui::Context, tab: usize) -> f32 {
        let shown = *self.shown_tab.get_or_insert(tab);
        // another tab (also while the rows fade): they fade out from here
        if self.tab_fade.map_or(shown != tab, |(_, to)| to != tab) {
            self.tab_fade = Some((Instant::now(), tab));
        }
        let Some((since, _)) = self.tab_fade else { return 1.0 };
        ctx.request_repaint();
        let t = since.elapsed().as_secs_f32();
        let ease = |k: f32| cubic_bezier(0.42, 0.0, 0.58, 1.0, k);
        if t < TAB_OUT_S {
            return 1.0 - ease(t / TAB_OUT_S);
        }
        if self.shown_tab != Some(tab) {
            self.swipes.clear();
        }
        self.shown_tab = Some(tab);
        let k = (t - TAB_OUT_S) / TAB_IN_S;
        if k >= 1.0 {
            self.tab_fade = None;
            return 1.0;
        }
        ease(k)
    }

    /// One of its menus is open: a press elsewhere only closes it.
    pub fn modal(&self) -> bool {
        self.scaling.is_open()
            || self.plugin_menu.is_open()
            || self.colouring.is_some()
            || self.asked.colour.is_some()
            || self.asked.hold.is_some()
            || self.curve.menu_open()
            || self.removing.is_open()
            || self.restricting.is_open()
            || self.store.window_open()
    }

    /// Tests: the tab `tab` shown at once, on its first page.
    #[cfg(test)]
    pub(crate) fn show_tab(&mut self, tab: usize) {
        self.closed();
        self.tab = Some(tab);
        self.shown_tab = Some(tab);
    }

    /// Tests: Prefs' page `page` shown at once.
    #[cfg(test)]
    pub(crate) fn show_page(&mut self, page: Page) {
        self.show_tab(4);
        self.page = page;
        self.last_page = page;
    }

    /// The panel's pages go back to the tabs (as it closes).
    pub fn closed(&mut self) {
        self.page = Page::Tabs;
        self.last_page = Page::Tabs;
        self.page_move = None;
        self.tab_fade = None;
        self.shown_tab = self.tab;
        self.scaling.close();
        self.plugin_menu.close();
        self.colouring = None;
        self.asked = Asked::default();
        self.folds.close();
        self.curve.close();
        self.swipes.clear();
        self.card_press = None;
    }

    /// The tabs page: the title, the tabs, and the open tab's groups (the Plugins tab's: its list,
    /// and Import beside the title).
    fn tabs(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        body: Rect,
        groups: &[Vec<Row>],
        prefs: &mut Prefs,
        alpha: f32,
    ) -> Option<Tapped> {
        text(
            ui.painter(),
            pos2(body.left() + 24.0, body.top() + 22.0),
            Align2::LEFT_TOP,
            tr("Actions"),
            24.0,
            Weight::Bold,
            argb(PANEL_TITLE),
        );
        let plugins = self.shown_tab == Some(PLUGINS_TAB);
        let mut import = false;
        if plugins {
            // a plugin file brought in, at the title's right
            let button = Rect::from_min_size(pos2(body.right() - 12.0 - 72.0, body.top() + 22.0), vec2(72.0, 34.0));
            let at = pos2(button.right() - 4.0, button.center().y);
            let ink = argb(pc::ACCENT).gamma_multiply(alpha);
            text(ui.painter(), at, Align2::RIGHT_CENTER, tr("Import"), 17.0, Weight::Regular, ink);
            import = ui.interact(button, ui.scope_id().with("import plugin"), Sense::click()).clicked();
        }
        // the tabs share the row evenly; a tab lights up as soon as it is touched
        let tabs_top = body.top() + 22.0 + 34.0;
        let tabs = if self.model_tabs { &MODEL_TABS } else { &TABS };
        let slot = TABS_WIDTH / tabs.len() as f32;
        let room = tab_label_room(tabs.len());
        for (i, (label, icon)) in tabs.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(body.left() + TABS_LEFT + slot * i as f32, tabs_top), vec2(slot, 60.0));
            let response = ui.interact(cell, ui.scope_id().with(("tab", i)), Sense::click());
            if response.clicked() {
                self.tab = Some(i);
            }
            let lit = Some(i) == self.tab || response.is_pointer_button_down_on();
            // a 50 frame centred 24 down
            let tint = if lit { argb(pc::ACCENT) } else { argb(TAB_IDLE) };
            look.icon(ui, icon, pos2(cell.center().x, cell.top() + 24.0), 50.0, tint);
            let ink = if lit { argb(pc::TEXT) } else { argb(TAB_IDLE) };
            let at = pos2(cell.center().x, cell.top() + 41.0);
            text_in(ui.painter(), at, Align2::CENTER_TOP, tr(label), TAB_LABEL_MOST, Weight::Medium, ink, room);
        }
        if plugins {
            let list = Rect::from_min_max(
                pos2(body.left() + 12.0, tabs_top + 60.0 + 20.0),
                pos2(body.right() - 12.0, body.bottom()),
            );
            let tapped = ui
                .scope(|ui| {
                    ui.multiply_opacity(alpha);
                    self.plugins_list(ui, look, list, prefs)
                })
                .inner;
            return if import { Some(Tapped::Act(Act::ImportPlugin)) } else { tapped };
        }
        let list = Rect::from_min_max(
            pos2(body.left() + 12.0, tabs_top + 60.0 + 20.0),
            pos2(body.right() - 12.0, body.bottom() - 11.0),
        );
        let mut tapped = None;
        self.scaling_row = None;
        let shown_tab = self.shown_tab;
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ui.multiply_opacity(alpha);
            ScrollArea::vertical()
                .id_salt(("actions rows", shown_tab))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (g, group) in groups.iter().enumerate() {
                        if g > 0 {
                            ui.add_space(GROUP_GAP);
                        }
                        let (t, cells) = group_view(ui, group, g, &mut self.swipes);
                        tapped = tapped.or(t);
                        // Brush scaling's menu hangs beside its row
                        if let Some(at) = group
                            .iter()
                            .filter(|r| !matches!(r, Row::Heading(_)))
                            .position(|r| matches!(r, Row::Button(_, _, Some(Act::ScalingMenu))))
                        {
                            self.scaling_row = cells.get(at).copied();
                        }
                    }
                });
        });
        tapped
    }

    /// Brush scaling's menu, while open: relative to the canvas or to the screen, the chosen one
    /// marked; 254 wide, its left edge 54 in from the row's right end. True when one was picked.
    fn scaling_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        prefs: &mut Prefs,
        backdrops: &mut Vec<f32>,
    ) -> bool {
        let Some(row) = self.scaling_row else {
            self.scaling.close();
            return false;
        };
        let labels = [tr("Relative to canvas"), tr("Relative to screen")];
        let chosen = usize::from(prefs.brush_on_screen);
        let Some(picked) = choice_menu(&mut self.scaling, ctx, look, backdrops, "brush scaling", row, &labels, chosen)
        else {
            return false;
        };
        prefs.brush_on_screen = picked == 1;
        self.scaling.close();
        true
    }

    /// A plugin's choice menu, while open: its setting's names, the chosen one marked. True when
    /// one was picked.
    fn plugin_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        prefs: &mut Prefs,
        backdrops: &mut Vec<f32>,
    ) -> bool {
        let Some(choice) = self.plugin_choice.as_mut() else {
            self.plugin_menu.close();
            return false;
        };
        if std::mem::take(&mut choice.clicked) {
            self.plugin_menu.open();
        }
        let PluginChoice { slider, row, .. } = choice.clone();
        let names = plugin_slider_choices(slider.clone());
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen = plugin_slider_chosen(slider.clone(), slider.value) as usize;
        let Some(picked) =
            choice_menu(&mut self.plugin_menu, ctx, look, backdrops, "plugin choice", row, &labels, chosen)
        else {
            return false;
        };
        self.plugin_menu.close();
        prefs.plugins.set_slider(slider.key.clone(), plugin_slider_choice(slider, picked as u32)).is_some()
    }

    /// The question Remove on a plugin's card asks, while it is up: answered Remove, the plugin
    /// goes. True when it went.
    fn remove_question(&mut self, ctx: &egui::Context, look: &mut Look, prefs: &mut Prefs) -> bool {
        match self.removing.show(ctx, look) {
            Some(Answer::Action) => {
                let Some(id) = self.remove_what.take() else { return false };
                if prefs.plugins.remove(id.clone()).is_some() {
                    // the plugin store forgets where it came from
                    self.store.removed(&Arc::clone(&prefs.plugins), id);
                    return true;
                }
                crate::files::say(tr("This couldn't be removed."));
                false
            }
            Some(_) => {
                self.remove_what = None;
                false
            }
            None => false,
        }
    }

    /// The warning turning Restricted mode off asks, while it is up: answered Turn Off, plugins from
    /// outside the app may run. True when it was turned off.
    fn restricted_question(&mut self, ctx: &egui::Context, look: &mut Look, prefs: &mut Prefs) -> bool {
        match self.restricting.show(ctx, look) {
            Some(Answer::Action) => {
                prefs.plugins.set_restricted(false);
                true
            }
            _ => false,
        }
    }

    /// Asks before `plugin` goes, its name in the question.
    fn ask_remove(&mut self, plugin: &PluginInfo) {
        self.remove_what = Some(plugin.id.clone());
        let message = procraft_core::trf("\u{201c}{0}\u{201d} goes, and its settings with it.", &[("0", &plugin.name)]);
        self.removing.open(tr("Remove this plugin?"), &message, tr("Remove"), Some(&icons::TRASH));
    }

    /// Follows the press on a plugin card's head: moved first, it is left to the list; held still,
    /// the card lifts and follows the pointer and, let go over another card, takes its place.
    fn follow_card_press(&mut self, ctx: &egui::Context, prefs: &Prefs) {
        let Some(mut p) = self.card_press.take() else { return };
        let (at, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let at = at.map_or(p.last, |at| panel::in_panel(ctx, at));
        if down {
            if p.lifted {
                ctx.request_repaint();
            } else if !p.spent {
                if (at - p.origin).length() > crate::library::SLOP {
                    p.spent = true;
                } else if p.since.elapsed() >= crate::library::HOLD {
                    p.lifted = true;
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(crate::library::HOLD.saturating_sub(p.since.elapsed()));
                }
            }
            p.last = at;
            self.card_press = Some(p);
            return;
        }
        if !p.lifted {
            return;
        }
        if let Some(&(to, _)) = self.card_rects.iter().find(|(_, r)| r.contains(at))
            && to != p.card
            && let Some(words) = prefs.plugins.move_plugin(p.id, to as u32)
        {
            crate::files::say(&words);
        }
        ctx.request_repaint();
    }

    /// A page's header: the back chevron and its title. True when Back was tapped.
    fn page_header(&mut self, ui: &Ui, look: &mut Look, body: Rect, title: &str) -> bool {
        let back = Rect::from_min_size(pos2(body.left() + 8.0, body.top() + 12.0 + 5.0), vec2(44.0, 34.0));
        look.icon(ui, &icons::CHEVRON_LEFT, back.center(), 22.0, argb(PANEL_TITLE));
        let at = pos2(back.right(), body.top() + 12.0 + 22.0);
        let room = body.right() - 12.0 - at.x;
        text_in(ui.painter(), at, Align2::LEFT_CENTER, title, 22.0, Weight::Bold, argb(PANEL_TITLE), room);
        let tapped = ui.interact(back, ui.scope_id().with("back"), Sense::click()).clicked();
        if tapped {
            self.page = Page::Tabs;
            self.curve.close();
        }
        tapped
    }

    /// The Plugins tab's list in `list`: the plugins, a card each, drawn from what the list says of
    /// them. A slider's value goes in as it lets go, unless it is live: what it sets may move the
    /// slider.
    fn plugins_list(&mut self, ui: &mut Ui, look: &mut Look, list: Rect, prefs: &mut Prefs) -> Option<Tapped> {
        let shown = prefs.plugins.plugins();
        let mut changed = false;
        let mut remove = None;
        // a card held still lifts, and is dragged rather than the list
        let lifted = self.card_press.clone().filter(|p| p.lifted);
        let mut card_rects = Vec::new();
        let mut head_heights = Vec::new();
        // the search over the plugins: with words in it the plugins that don't match are left out,
        // and no card is lifted (its place is in the whole list)
        self.store.follow(&shown);
        self.folds.follow(&shown);
        let searching = !self.store.installed_query.trim().is_empty();
        let restricted_on = prefs.plugins.restricted();
        let show: Vec<bool> = shown.iter().map(|p| self.store.matches(p)).collect();
        let (mut store_click, mut update) = (None, None);
        let total = shown.len();
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("plugin cards")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .scroll_source(if lifted.is_some() {
                    egui::scroll_area::ScrollSource::NONE
                } else {
                    egui::scroll_area::ScrollSource::default()
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let (head_changed, clicked) = self.plugins_head(ui, look, prefs, total);
                    changed |= head_changed;
                    store_click = clicked;
                    // each card keeps its place in the list (`g`), which a lifted card lands by
                    for (g, plugin) in shown.iter().enumerate().filter(|(g, _)| show.get(*g) == Some(&true)) {
                        if !card_rects.is_empty() {
                            ui.add_space(GROUP_GAP);
                        }
                        // a lifted card is faint where it was
                        let faint = lifted.as_ref().is_some_and(|p| p.card == g);
                        let extra = self.store.extra(plugin, restricted_on);
                        let (card_changed, head, area) = ui
                            .scope(|ui| {
                                if faint {
                                    ui.multiply_opacity(0.3);
                                }
                                plugin_card(
                                    ui,
                                    look,
                                    &mut self.folds,
                                    plugin,
                                    g,
                                    &prefs.plugins,
                                    &mut self.plugin_moved,
                                    &mut self.plugin_action,
                                    &mut self.plugin_choice,
                                    &mut self.asked,
                                    &mut remove,
                                    &mut update,
                                    &extra,
                                )
                            })
                            .inner;
                        changed |= card_changed;
                        card_rects.push((g, area));
                        head_heights.push(head.rect.height());
                        if self.card_press.is_none()
                            && !searching
                            && head.is_pointer_button_down_on()
                            && let Some(p) = head.interact_pointer_pos()
                        {
                            self.card_press = Some(CardPress {
                                card: g,
                                id: plugin.id.clone(),
                                origin: p,
                                since: Instant::now(),
                                grab: p - area.min,
                                last: p,
                                lifted: false,
                                spent: false,
                            });
                        }
                    }
                    if shown.is_empty() && !searching {
                        let width = ui.available_width();
                        let (area, _) = ui.allocate_exact_size(vec2(width, PLUGINS_EMPTY), Sense::hover());
                        let words =
                            tr("No plugins installed yet. Browse the plugin store, or import a .craft-plugin file.");
                        let inside = width - 2.0 * PLUGIN_INSET;
                        let said = wrapped(ui.painter(), words, 15.0, Weight::Regular, argb(ACTIONS_ROW), inside);
                        crate::look::draw_layout(
                            ui.painter(),
                            area.min + vec2(PLUGIN_INSET, 8.0),
                            said,
                            argb(ACTIONS_ROW),
                        );
                    }
                    ui.add_space(13.0);
                });
            // the lifted card follows the pointer, over the list: its name and what it does
            let at_card = |g: usize| card_rects.iter().position(|(c, _)| *c == g);
            if let Some(p) = &lifted
                && let Some(at) = at_card(p.card)
                && let (Some(plugin), Some(&(_, area)), Some(&height)) =
                    (shown.get(p.card), card_rects.get(at), head_heights.get(at))
            {
                let at = Rect::from_min_size(p.last - p.grab, vec2(area.width(), height));
                let painter = ui.painter_at(list);
                painter.rect_filled(at, 22, argb(pc::ACCENT).gamma_multiply(0.9));
                let left = at.left() + PLUGIN_INSET;
                let name_at = pos2(left, at.top() + 12.0);
                let inside = at.width() - 2.0 * PLUGIN_INSET;
                let ink = Color32::WHITE;
                text_in(&painter, name_at, Align2::LEFT_TOP, &plugin.name, 17.0, Weight::SemiBold, ink, inside);
                let said = wrapped(&painter, &plugin.description, 14.0, Weight::Regular, Color32::WHITE, inside);
                crate::look::draw_layout(&painter, pos2(left, at.top() + PLUGIN_HEAD), said, Color32::WHITE);
            }
        });
        self.card_rects = card_rects;
        self.follow_card_press(ui.ctx(), prefs);
        if let Some(plugin) = remove {
            self.ask_remove(&plugin);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.asked.press = None;
            if let Some((key, value)) = self.plugin_moved.take() {
                changed |= prefs.plugins.set_slider(key, value).is_some();
            }
        }
        let plugins = Arc::clone(&prefs.plugins);
        match store_click {
            Some(0) => self.store.open_window(&plugins),
            Some(2) => self.store.update_all(ui.ctx(), &plugins),
            Some(_) => self.store.check_updates(ui.ctx(), &plugins),
            None => {}
        }
        if let Some(id) = update {
            self.store.update(ui.ctx(), &plugins, id);
        }
        if self.plugin_action.is_some() {
            return Some(Tapped::Act(Act::PluginAction));
        }
        changed.then_some(Tapped::Act(Act::Prefs))
    }

    /// The head of the Plugins tab: Restricted mode (on, it turns off only once its warning is
    /// answered), the plugin store's card, and the installed plugins' search. Whether a
    /// value changed, and which of the store's rows was clicked.
    fn plugins_head(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        prefs: &mut Prefs,
        installed: usize,
    ) -> (bool, Option<usize>) {
        let mut changed = false;
        if restricted_card(ui, &prefs.plugins) {
            if prefs.plugins.restricted() {
                let warning = prefs.plugins.full_access_warning();
                self.restricting.open(
                    procraft_core::tr("Turn off Restricted mode?"),
                    &warning,
                    procraft_core::tr("Turn Off"),
                    None,
                );
            } else {
                prefs.plugins.set_restricted(true);
                changed = true;
            }
        }
        ui.add_space(GROUP_GAP);
        self.store.poll();
        self.store.count_updates(&ui.ctx().clone(), &Arc::clone(&prefs.plugins));
        let clicked = store_pages::browse_card(ui, look, &self.store, prefs.plugins.restricted());
        ui.add_space(GROUP_GAP);
        // the search over the plugins installed: each word in a name or a description
        if store_pages::plugin_search_shows(installed, &self.store.installed_query) {
            let hint = tr("Search installed plugins");
            store_pages::search_box(ui, &mut self.store.installed_query, hint, "installed-search");
            ui.add_space(12.0);
        }
        (changed, clicked)
    }

    /// Pen buttons: what the pen's first and second side buttons do, a QuickMenu action each or, as
    /// they start, what Gesture controls say. A button's row tapped lists the choices, the one set
    /// blue; a choice tapped sets it and comes back.
    fn pen_buttons_page(&mut self, ui: &mut Ui, look: &mut Look, body: Rect, prefs: &mut Prefs) -> Option<Tapped> {
        let label = |a: Option<procraft_core::QuickAction>| {
            a.map_or(tr("Gesture controls").to_owned(), procraft_core::quick_action_label)
        };
        let title = match self.pen_picking {
            None => tr("Pen buttons"),
            Some(false) => tr("Pen button"),
            Some(true) => tr("Pen second button"),
        };
        // the plugins' actions a button can run, of those on: after the app's own, by their labels
        let plugin_actions = prefs.plugins.actions_in(procraft_core::PluginPlace::Pen);
        let plugin_set = |prefs: &Prefs, k: usize| {
            let key = prefs.pen_button_plugins.get(k).cloned().flatten()?;
            plugin_actions.iter().position(|a| a.key == key)
        };
        if self.page_header(ui, look, body, title) {
            // back from the choices to the buttons
            if self.pen_picking.take().is_some() {
                self.page = Page::PenButtons;
            }
            return None;
        }
        let (left, right) = (body.left() + 12.0, body.right() - 12.0);
        let top = body.top() + 12.0 + 44.0 + 8.0;
        let Some(second) = self.pen_picking else {
            let mut y = top;
            for (k, heading) in [tr("Pen button"), tr("Pen second button")].into_iter().enumerate() {
                y += 6.0;
                text_in(
                    ui.painter(),
                    pos2(left + 14.0, y),
                    Align2::LEFT_TOP,
                    heading,
                    17.0,
                    Weight::Bold,
                    argb(CURSOR_HEADING),
                    right - left - 28.0,
                );
                y += 21.0 + 8.0;
                let row = Rect::from_min_size(pos2(left, y), vec2(right - left, CHOICE_HEIGHT));
                let set = match plugin_set(prefs, k).and_then(|at| plugin_actions.get(at)) {
                    Some(action) => action.label.clone(),
                    None => label(prefs.pen_buttons.get(k).copied().flatten()),
                };
                // one row saying what it is set to, none of it blue
                if choice_group(ui, row, &[set.as_str()], 1, 10 + k).is_some() {
                    self.pen_picking = Some(k == 1);
                }
                y = row.bottom();
            }
            return None;
        };
        let choices = procraft_core::pen_button_choices();
        let mut labels: Vec<String> = choices.iter().map(|&a| label(a)).collect();
        labels.extend(plugin_actions.iter().map(|a| a.label.clone()));
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let at = usize::from(second);
        let set = prefs.pen_buttons.get(at).copied().flatten();
        let chosen = match plugin_set(prefs, at) {
            Some(k) => choices.len() + k,
            None => choices.iter().position(|&c| c == set).unwrap_or(0),
        };
        let list = Rect::from_min_max(pos2(left, top), pos2(right, body.bottom()));
        let mut picked = None;
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("pen button choices")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    let (group, _) = ui
                        .allocate_exact_size(vec2(right - left, choices_height(labels.len(), chosen)), Sense::hover());
                    picked = choice_group(ui, group, &labels, chosen, 20);
                    ui.add_space(13.0);
                });
        });
        let i = picked?;
        if prefs.pen_buttons.len() < 2 {
            prefs.pen_buttons.resize(2, None);
        }
        if prefs.pen_button_plugins.len() < 2 {
            prefs.pen_button_plugins.resize(2, None);
        }
        // a plugin's action in place of the app's, or the app's and none of a plugin's
        let plugin = i.checked_sub(choices.len()).and_then(|k| plugin_actions.get(k)).map(|a| a.key.clone());
        if let Some(slot) = prefs.pen_buttons.get_mut(at) {
            *slot = choices.get(i).copied().flatten();
        }
        if let Some(slot) = prefs.pen_button_plugins.get_mut(at) {
            *slot = plugin;
        }
        self.pen_picking = None;
        Some(Tapped::Act(Act::Prefs))
    }

    /// Advanced cursor settings: when the brush cursor shows, and how it is drawn.
    fn cursor_page(&mut self, ui: &mut Ui, look: &mut Look, body: Rect, prefs: &mut Prefs) -> Option<Tapped> {
        if self.page_header(ui, look, body, tr("Advanced cursor")) {
            return None;
        }
        let (left, right) = (body.left() + 12.0, body.right() - 12.0);
        let mut y = body.top() + 12.0 + 44.0 + 8.0;
        let mut changed = false;
        for (k, heading) in [tr("Brush cursor visibility"), tr("Brush outline style")].into_iter().enumerate() {
            y += if k == 0 { 6.0 } else { 28.0 };
            let ink = argb(CURSOR_HEADING);
            let room = right - left - 28.0;
            text_in(ui.painter(), pos2(left + 14.0, y), Align2::LEFT_TOP, heading, 17.0, Weight::Bold, ink, room);
            y += 21.0 + 8.0;
            let (labels, chosen) = if k == 0 {
                ([tr("Show while hovering"), tr("Show while painting"), tr("Show both")], prefs.cursor_shows as usize)
            } else {
                ([tr("High contrast"), tr("Active color"), tr("Per brush")], prefs.cursor_style as usize)
            };
            let group = Rect::from_min_size(pos2(left, y), vec2(right - left, choices_height(3, chosen)));
            if let Some(i) = choice_group(ui, group, &labels, chosen, k) {
                if k == 0 {
                    prefs.cursor_shows = match i {
                        0 => CursorShows::Hovering,
                        1 => CursorShows::Painting,
                        _ => CursorShows::Both,
                    };
                } else {
                    prefs.cursor_style = match i {
                        0 => CursorStyle::Contrast,
                        1 => CursorStyle::Colour,
                        _ => CursorStyle::Brush,
                    };
                }
                changed = true;
            }
            y = group.bottom();
        }
        changed.then_some(Tapped::Act(Act::Prefs))
    }

    /// Pressure and Smoothing: the app's stabilization, motion filtering and its expression, Tip
    /// Attachment, the pressure curve every stroke goes through, and Reset all.
    fn pressure_page(&mut self, ui: &mut Ui, look: &mut Look, body: Rect, prefs: &mut Prefs) -> Option<Tapped> {
        if self.page_header(ui, look, body, tr("Pressure & Smoothing")) {
            return None;
        }
        let list = Rect::from_min_max(
            pos2(body.left() + 12.0, body.top() + 12.0 + 44.0),
            pos2(body.right() - 12.0, body.bottom()),
        );
        let mut tapped = None;
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("pressure rows")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    ui.add_space(20.0);
                    tapped = group_view(ui, &smoothing_rows(prefs), 0, &mut self.swipes).0;
                    ui.add_space(16.0);
                    // with no filtering it has nothing to do
                    let can = (prefs.motion_filtering > 0.0).then_some(Act::TipAttachment);
                    let tip = [Row::Switch(tr("Tip Attachment"), prefs.tip_attached, can)];
                    tapped = tapped.or(group_view(ui, &tip, 1, &mut self.swipes).0);
                    ui.add_space(24.0);
                    let (label, _) = ui.allocate_exact_size(vec2(width, 19.0), Sense::hover());
                    text_in(
                        ui.painter(),
                        pos2(label.left() + 13.0, label.center().y),
                        Align2::LEFT_CENTER,
                        tr("App Pressure Sensitivity"),
                        13.0,
                        Weight::SemiBold,
                        argb(SLIDE_LABEL),
                        label.width() - 26.0,
                    );
                    let (band, _) = ui.allocate_exact_size(vec2(width, width - 14.0), Sense::hover());
                    let square = band.shrink2(vec2(7.0, 0.0));
                    if self.curve.show(ui, square, &mut prefs.curve, &crate::curve::ACTIONS, "pressure") {
                        tapped = Some(Tapped::Act(Act::Prefs));
                    }
                    ui.add_space(27.0);
                    let reset = [Row::Button(tr("Reset all"), None, Some(Act::ResetInput))];
                    let (t, _) = group_view(ui, &reset, 2, &mut self.swipes);
                    tapped = tapped.or(t);
                    ui.add_space(13.0);
                });
        });
        tapped
    }
}

/// A feature's head on a card (interface 16): its padding above and below, its name's height, and
/// the room its words leave for its switch.
const FEATURE_PAD: f32 = 10.0;
const FEATURE_NAME: f32 = 21.0;
const FEATURE_ROOM: f32 = 16.0 + 8.0 + 63.0 + 12.0;

/// How tall `feature`'s head is on a card `width` wide.
fn feature_head_height(painter: &Painter, feature: &procraft_core::PluginFeature, width: f32) -> f32 {
    let said = if feature.description.is_empty() {
        0.0
    } else {
        4.0 + wrapped(painter, &feature.description, 14.0, Weight::Regular, Color32::WHITE, width - FEATURE_ROOM)
            .size()
            .y
    };
    2.0 * FEATURE_PAD + FEATURE_NAME + said
}

/// A colour row's round swatch, on its row `cell`.
fn colour_swatch(cell: Rect) -> Rect {
    const RADIUS: f32 = 14.0;
    Rect::from_center_size(pos2(cell.right() - 16.0 - RADIUS, cell.center().y), vec2(RADIUS, RADIUS) * 2.0)
}

/// How tall `control` is as a card's row, its line above it with it.
fn control_height(control: &PluginControl) -> f32 {
    match control {
        PluginControl::Switch { .. }
        | PluginControl::File { .. }
        | PluginControl::Texture { .. }
        | PluginControl::Folder { .. }
        | PluginControl::Colour { .. } => 1.0 + ROW_HEIGHT,
        PluginControl::Slider { control } if !plugin_slider_choices(control.clone()).is_empty() => 1.0 + ROW_HEIGHT,
        PluginControl::Slider { .. } => 1.0 + SLIDE_HEIGHT,
    }
}

/// How tall `plugin`'s card is, `width` wide, its settings as far unfolded as `folds` has them.
fn plugin_height(
    painter: &Painter,
    plugin: &PluginInfo,
    width: f32,
    extra: &store_pages::CardExtra,
    folds: &Folds,
) -> f32 {
    let inside = width - 2.0 * PLUGIN_INSET;
    let said = wrapped(painter, &plugin.description, 14.0, Weight::Regular, Color32::WHITE, inside);
    let note = extra
        .note
        .as_ref()
        .map_or(0.0, |n| PLUGIN_NOTE_GAP + wrapped(painter, n, 14.0, Weight::Regular, Color32::WHITE, inside).size().y);
    let problem =
        plugin.problem.as_ref().map_or(0.0, |p| PLUGIN_PROBLEM_GAP + problem_words(painter, p, inside).size().y);
    let update = if extra.update { ROW_HEIGHT + 2.0 } else { 0.0 };
    let open = folds.of(painter.ctx(), plugin);
    let settings = if open > 0.0 { open * settings_height(painter, plugin, width, folds) } else { 0.0 };
    PLUGIN_HEAD
        + said.size().y
        + store_pages::PLUGIN_BYLINE
        + note
        + problem
        + PLUGIN_FOOT
        + update
        + FOOT_HEIGHT
        + settings
}

/// What is the matter with a plugin, as its card says it, `inside` wide.
fn problem_words(painter: &Painter, problem: &str, inside: f32) -> crate::look::TextLayout {
    wrapped(painter, problem, 14.0, Weight::Medium, argb(SLIDE_VALUE), inside)
}

/// How tall what `plugin`'s gear unfolds is: its controls and what it does when tapped, all of it.
fn settings_height(painter: &Painter, plugin: &PluginInfo, width: f32, folds: &Folds) -> f32 {
    if plugin.features.is_empty() {
        let controls: f32 = plugin.controls.iter().map(control_height).sum();
        return controls + plugin.actions.len() as f32 * (1.0 + ROW_HEIGHT);
    }
    // its own controls at the top (a folder of the whole plugin's), then each feature
    let top: f32 = plugin.top.iter().map(control_height).sum();
    let feature = |f: &procraft_core::PluginFeature| {
        let (shown, under) = folds.under(painter.ctx(), f);
        1.0 + feature_head_height(painter, f, width) + shown * under_height(&under)
    };
    top + plugin.features.iter().map(feature).sum::<f32>()
}

/// How tall what comes under `feature` is, all of it.
fn under_height(feature: &procraft_core::PluginFeature) -> f32 {
    let rows: f32 = feature.controls.iter().map(control_height).sum();
    rows + feature.actions.len() as f32 * (1.0 + ROW_HEIGHT)
}

/// What Restricted mode's card says under its name, on (`on`) or off.
fn restricted_words(on: bool) -> &'static str {
    if on {
        procraft_core::tr("Community plugins are off. Turn off Restricted mode to use them.")
    } else {
        procraft_core::tr("Turn on Restricted mode to use the app without community plugins.")
    }
}

/// How tall Restricted mode's card is, `width` wide.
fn restricted_height(painter: &Painter, on: bool, width: f32) -> f32 {
    let said =
        wrapped(painter, restricted_words(on), 14.0, Weight::Regular, Color32::WHITE, width - 2.0 * PLUGIN_INSET);
    PLUGIN_HEAD + said.size().y + 12.0
}

/// Restricted mode's card at the top of the Plugins page: its switch, and what it means now. True
/// when it was clicked.
fn restricted_card(ui: &mut Ui, plugins: &Plugins) -> bool {
    let on = plugins.restricted();
    let width = ui.available_width();
    let inside = width - 2.0 * PLUGIN_INSET;
    let said = wrapped(ui.painter(), restricted_words(on), 14.0, Weight::Regular, argb(ACTIONS_ROW), inside);
    let (area, response) =
        ui.allocate_exact_size(vec2(width, restricted_height(ui.painter(), on, width)), Sense::click());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let left = area.left() + PLUGIN_INSET;
    text(
        &painter,
        pos2(left, area.top() + 12.0),
        Align2::LEFT_TOP,
        procraft_core::tr("Restricted mode"),
        17.0,
        Weight::SemiBold,
        argb(PANEL_TITLE),
    );
    crate::look::draw_layout(&painter, pos2(left, area.top() + PLUGIN_HEAD), said, argb(ACTIONS_ROW));
    crate::transform::switch(ui, pos2(area.right() - PLUGIN_INSET - 63.0, area.top() + 8.0), on, "restricted mode");
    response.clicked()
}

/// `plugin` as a card: its name and tag, what it does, what is the matter with it, its update if
/// one is known, its foot (its trash, its switch and its gear), and under that, as far unfolded as
/// `folds` has them, its controls whatever they are and its actions. A switch flips at once, a live
/// slider goes in as it moves, another leaves where it has gone in `moved`; a slider named at every
/// step is a row whose click leaves it in `choice` for its menu (as does its row while that is
/// open); an action tapped leaves its key in `action`, and the trash the plugin in `remove`, to be
/// asked about. While the plugin is off its settings are set all the same, its actions faint and doing
/// nothing. Returns whether a value changed, its head (its name and words, held to lift the
/// card) and where it is.
#[allow(clippy::too_many_arguments)]
fn plugin_card(
    ui: &mut Ui,
    look: &mut Look,
    folds: &mut Folds,
    plugin: &PluginInfo,
    g: usize,
    plugins: &Plugins,
    moved: &mut Option<(String, f32)>,
    action: &mut Option<String>,
    choice: &mut Option<PluginChoice>,
    asked: &mut Asked,
    remove: &mut Option<PluginInfo>,
    update: &mut Option<String>,
    extra: &store_pages::CardExtra,
) -> (bool, egui::Response, Rect) {
    let width = ui.available_width();
    let tall = plugin_height(ui.painter(), plugin, width, extra, folds);
    let (area, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let (left, name_y) = (area.left() + PLUGIN_INSET, area.top() + 12.0);
    let inside = width - 2.0 * PLUGIN_INSET;
    let (name_at, ink) = (pos2(left, name_y), argb(PANEL_TITLE));
    text_in(&painter, name_at, Align2::LEFT_TOP, &plugin.name, 17.0, Weight::SemiBold, ink, inside);
    let said = wrapped(&painter, &plugin.description, 14.0, Weight::Regular, argb(ACTIONS_ROW), inside);
    let said_height = said.size().y;
    crate::look::draw_layout(&painter, pos2(left, area.top() + PLUGIN_HEAD), said, argb(ACTIONS_ROW));
    let mut y = area.top() + PLUGIN_HEAD + said_height;
    // its version and author
    let (byline_at, ink) = (pos2(left, y + 2.0), argb(TAB_IDLE));
    text_in(&painter, byline_at, Align2::LEFT_TOP, &extra.byline, 13.0, Weight::Regular, ink, inside);
    y += store_pages::PLUGIN_BYLINE;
    // taken off the plugin list: it stays installed and usable
    if let Some(note) = &extra.note {
        let words = wrapped(&painter, note, 14.0, Weight::Regular, argb(SLIDE_VALUE), inside);
        let height = words.size().y;
        crate::look::draw_layout(&painter, pos2(left, y + PLUGIN_NOTE_GAP), words, argb(SLIDE_VALUE));
        y += PLUGIN_NOTE_GAP + height;
    }
    if let Some(problem) = &plugin.problem {
        let words = problem_words(&painter, problem, inside);
        let height = words.size().y;
        crate::look::draw_layout(&painter, pos2(left, y + PLUGIN_PROBLEM_GAP), words, argb(SLIDE_VALUE));
        y += PLUGIN_PROBLEM_GAP + height;
    }
    y += PLUGIN_FOOT;
    let head_rect = Rect::from_min_max(area.min, pos2(area.right(), y));
    let head = ui.interact(head_rect, ui.scope_id().with(("plugin head", g)), Sense::click());
    let line = |y: f32| Rect::from_min_size(pos2(area.left(), y), vec2(width, 1.0));
    let mut changed = false;
    // an update is known: downloaded to be offered on the import screen
    if extra.update {
        let (words, ink) =
            if extra.busy { (tr("Downloading…"), argb(ACTIONS_DISABLED)) } else { (tr("Update"), argb(pc::ACCENT)) };
        painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
        let id = ("plugin update", g); // i18n: literal
        if card_action(ui, &painter, area, y + 1.0, id, words, ink) && !extra.busy {
            *update = Some(plugin.id.clone());
        }
        y += 1.0 + ROW_HEIGHT;
        painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
        y += 1.0;
    }
    let foot = Rect::from_min_size(pos2(area.left(), y), vec2(width, FOOT_HEIGHT));
    match card_foot(ui, look, foot, g, plugin, folds.shows(plugin)) {
        Some(Foot::Remove) => *remove = Some(plugin.clone()),
        Some(Foot::Switch) => {
            if plugins.set_on(plugin.id.clone(), !plugin.on) {
                changed = true;
                folds.switched(&plugin.id, !plugin.on);
                ui.ctx().request_repaint();
            }
        }
        Some(Foot::Gear) => {
            folds.flip(plugin);
            ui.ctx().request_repaint();
        }
        None => {}
    }
    y += FOOT_HEIGHT;
    if area.bottom() - y < 0.5 {
        return (changed, head, area);
    }
    let acts = folds::acts(plugin);
    let ink = argb(pc::ACCENT).gamma_multiply(if acts { 1.0 } else { 0.4 });
    // what is unfolded, no further than the card goes meanwhile
    let id = ("plugin settings", g); // i18n: literal
    changed |= clipped(ui, id, Rect::from_min_max(pos2(area.left(), y), area.max), |ui| {
        let painter = ui.painter().clone();
        let mut changed = false;
        if plugin.features.is_empty() {
            for (i, control) in plugin.controls.iter().enumerate() {
                painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
                y += 1.0;
                changed |= card_control(ui, &painter, area, &mut y, (g, i), control, plugins, moved, choice, asked);
            }
            for (a, act) in plugin.actions.iter().enumerate() {
                painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
                let id = ("plugin action", g, a); // i18n: literal
                if card_action(ui, &painter, area, y + 1.0, id, &act.label, ink) && acts {
                    *action = Some(act.key.clone());
                }
                y += 1.0 + ROW_HEIGHT;
            }
            return changed;
        }
        // its own, under none of its features (a folder of the whole plugin's)
        for (i, control) in plugin.top.iter().enumerate() {
            painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
            y += 1.0;
            changed |= card_control(ui, &painter, area, &mut y, (g, 90 + i), control, plugins, moved, choice, asked);
        }
        // made of features: each a heading with its switch, what comes under it while it is on
        for (f, feature) in plugin.features.iter().enumerate() {
            painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
            y += 1.0;
            changed |= feature_head(ui, &painter, area, &mut y, (g, f), feature, plugins);
            let (shown, under) = folds.under(ui.ctx(), feature);
            if shown <= 0.0 {
                continue;
            }
            let end = y + shown * under_height(&under);
            let under_it = Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), end));
            let id = ("plugin feature rows", g, f); // i18n: literal
            changed |= clipped(ui, id, under_it, |ui| {
                let painter = ui.painter().clone();
                let mut changed = false;
                for (i, control) in under.controls.iter().enumerate() {
                    painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
                    y += 1.0;
                    let at = (g, (f + 1) * 100 + i);
                    changed |= card_control(ui, &painter, area, &mut y, at, control, plugins, moved, choice, asked);
                }
                for (a, act) in under.actions.iter().enumerate() {
                    painter.rect_filled(line(y), 0, argb(ACTIONS_SEPARATOR));
                    let id = ("plugin feature action", g, f, a); // i18n: literal
                    if card_action(ui, &painter, area, y + 1.0, id, &act.label, ink) && acts {
                        *action = Some(act.key.clone());
                    }
                    y += 1.0 + ROW_HEIGHT;
                }
                changed
            });
            y = end;
        }
        changed
    });
    (changed, head, area)
}

/// `show` with nothing of it seen or touched outside `within`, told apart by `id`.
fn clipped<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    within: Rect,
    show: impl FnOnce(&mut Ui) -> R,
) -> R {
    let clip = ui.clip_rect().intersect(within);
    // (what follows on the page goes by the card, which has room for it already)
    let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(within));
    ui.set_clip_rect(clip);
    show(&mut ui)
}

/// A card's row that does something when clicked, `words` in `ink`, at `y`: whether it was.
fn card_action(
    ui: &Ui,
    painter: &Painter,
    area: Rect,
    y: f32,
    id: impl std::hash::Hash + std::fmt::Debug,
    words: &str,
    ink: Color32,
) -> bool {
    let cell = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), ROW_HEIGHT));
    text(painter, pos2(cell.left() + 16.0, cell.center().y), Align2::LEFT_CENTER, words, 17.0, Weight::Regular, ink);
    ui.interact(cell, ui.scope_id().with(id), Sense::click()).clicked()
}

/// The head of a feature (`at`: its card's place and its own) at `y` (moved past it): its name, its
/// words and its switch. Whether it was flipped.
fn feature_head(
    ui: &Ui,
    painter: &Painter,
    area: Rect,
    y: &mut f32,
    (g, f): (usize, usize),
    feature: &procraft_core::PluginFeature,
    plugins: &Plugins,
) -> bool {
    let width = area.width();
    let tall = feature_head_height(painter, feature, width);
    let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, tall));
    let switch = &feature.control;
    let name_at = pos2(cell.left() + 16.0, cell.top() + FEATURE_PAD);
    text(painter, name_at, Align2::LEFT_TOP, &switch.label, 17.0, Weight::SemiBold, argb(PANEL_TITLE));
    if !feature.description.is_empty() {
        let inside = width - FEATURE_ROOM;
        let said = wrapped(painter, &feature.description, 14.0, Weight::Regular, argb(ACTIONS_ROW), inside);
        let at = pos2(cell.left() + 16.0, name_at.y + FEATURE_NAME + 4.0);
        crate::look::draw_layout(painter, at, said, argb(ACTIONS_ROW));
    }
    crate::transform::switch(ui, pos2(cell.right() - 8.0 - 63.0, cell.center().y - 14.0), switch.on, &switch.key);
    *y += tall;
    ui.interact(cell, ui.scope_id().with(("plugin feature", g, f)), Sense::click()).clicked() // i18n: literal
        && plugins.set_switch(switch.key.clone(), !switch.on)
}

/// One of a plugin card's controls, whatever it is, drawn at `y` (moved past it), `at` its card's
/// place and its own for what it is told, as [`plugin_card`] has it: whether a value changed.
#[allow(clippy::too_many_arguments)]
fn card_control(
    ui: &mut Ui,
    painter: &Painter,
    area: Rect,
    y: &mut f32,
    (g, i): (usize, usize),
    control: &PluginControl,
    plugins: &Plugins,
    moved: &mut Option<(String, f32)>,
    choice: &mut Option<PluginChoice>,
    asked: &mut Asked,
) -> bool {
    let width = area.width();
    let mut changed = false;
    match control {
        PluginControl::Switch { control } => {
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let switch_at = pos2(cell.right() - 8.0 - 63.0, cell.center().y - 14.0);
            crate::transform::switch(ui, switch_at, control.on, &control.key);
            if ui.interact(cell, ui.scope_id().with(("plugin switch", g, i)), Sense::click()).clicked() {
                changed |= plugins.set_switch(control.key.clone(), !control.on);
            }
            *y += ROW_HEIGHT;
        }
        PluginControl::Slider { control } if !plugin_slider_choices(control.clone()).is_empty() => {
            // its label, the one chosen in blue; a click opens a menu of them
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let right = pos2(cell.right() - 16.0, cell.center().y);
            let shown = plugin_slider_shown(control.clone(), control.value);
            text(painter, right, Align2::RIGHT_CENTER, &shown, 17.0, Weight::Regular, argb(pc::ACCENT));
            let clicked = ui.interact(cell, ui.scope_id().with(("plugin choice", g, i)), Sense::click()).clicked();
            if clicked || choice.as_ref().is_some_and(|c| c.slider.key == control.key) {
                let clicked = clicked || choice.as_ref().is_some_and(|c| c.clicked);
                *choice = Some(PluginChoice { slider: control.clone(), row: cell, clicked });
            }
            *y += ROW_HEIGHT;
        }
        PluginControl::Slider { control } => {
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, SLIDE_HEIGHT));
            // (done, or back in its row: shown here again from this frame on)
            if asked.hold.as_ref().is_some_and(HeldSlide::back) {
                asked.hold = None;
            }
            let goal = asked.hold.as_ref().filter(|h| h.slider.key == control.key).map(HeldSlide::goal);
            let gone = moved.as_ref().filter(|(key, _)| *key == control.key).map(|(_, value)| *value);
            let mut value = goal.or(gone).unwrap_or(control.value);
            let press = asked.pressed(ui, cell, (g, i), control, plugin_slider_along(control.clone(), value));
            let held = asked.hold.as_mut().filter(|h| h.slider.key == control.key);
            let busy = held.as_ref().is_some_and(|h| !h.over);
            let hold = held.map(|h| h.home = panel::to_window(ui.ctx()).mul_rect(cell)).is_some();
            match (press, control.resets_to) {
                (Some(Pressed::To(at)), _) if control.live || control.lifts => {
                    // (one still on its way back into its row may be taken again)
                    let down = ui.input(|i| i.pointer.any_down());
                    let spent = asked.press.as_ref().is_some_and(|p| p.spent);
                    if !spent && (!hold || (down && !busy)) {
                        // (dragged by its knob, it has moved already)
                        let pressed = asked.press.as_ref().and_then(|p| p.beside);
                        let mut taken = HeldSlide::new(ui.ctx(), plugins, control.clone(), cell, at, pressed);
                        // pressed and let go within a frame
                        taken.let_go = (!down).then_some(true);
                        value = taken.goal();
                        asked.hold = Some(taken);
                        if let Some(press) = &mut asked.press {
                            press.spent = true;
                        }
                    }
                }
                (Some(Pressed::To(at)), _) => {
                    *moved = Some((control.key.clone(), plugin_slider_at(control.clone(), at)));
                }
                // at once, its window gone if it was still on its way back
                (Some(Pressed::Reset), Some(start)) => {
                    asked.hold = None;
                    if plugins.set_slider(control.key.clone(), start).is_some() {
                        changed = true;
                        value = start;
                        asked.reset = true;
                    }
                }
                (Some(Pressed::Reset) | None, _) => {}
            }
            // one that lifts is shown in its window while it is held, not here
            if !asked.hold.as_ref().is_some_and(|h| h.floats() && h.slider.key == control.key) {
                let shown = plugin_slider_shown(control.clone(), value);
                slide_look(painter, cell, &control.label, &shown, plugin_slider_along(control.clone(), value));
            }
            *y += SLIDE_HEIGHT;
        }
        PluginControl::Colour { control } => {
            // its label, a round swatch of the colour; a click opens the colour wheel
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let swatch = colour_swatch(cell);
            let fill = crate::colours::srgb(crate::colours::of_hex(plugin_colour_rgb((**control).clone())));
            painter.circle(swatch.center(), swatch.width() / 2.0, fill, egui::Stroke::new(1.0, argb(SWATCH_EDGE)));
            if ui.interact(cell, ui.scope_id().with(("plugin colour", g, i)), Sense::click()).clicked() {
                // i18n: literal
                asked.colour = Some(((**control).clone(), crate::panel::to_window(ui.ctx()).mul_rect(swatch)));
            }
            *y += ROW_HEIGHT;
        }
        PluginControl::Texture { control } => {
            // its label, the texture chosen in blue; a click opens the Textures sheet
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let right = pos2(cell.right() - 16.0, cell.center().y);
            let shown = crate::textures::chosen_name(plugins, control);
            text(painter, right, Align2::RIGHT_CENTER, &shown, 17.0, Weight::Regular, argb(pc::ACCENT));
            if ui.interact(cell, ui.scope_id().with(("plugin texture", g, i)), Sense::click()).clicked() {
                asked.texture = Some(control.key.clone());
            }
            *y += ROW_HEIGHT;
        }
        PluginControl::Folder { control } => {
            // its label; the folder's name and Clear, or Choose; a click picks another
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let right = pos2(cell.right() - 16.0, cell.center().y);
            let clear = control.chosen.as_ref().map(|chosen| {
                let clear =
                    text(painter, right, Align2::RIGHT_CENTER, tr("Clear"), 17.0, Weight::Regular, argb(pc::ACCENT));
                let shown: String = if chosen.chars().count() > 28 {
                    chosen.chars().take(27).chain(['\u{2026}']).collect()
                } else {
                    chosen.clone()
                };
                let name_at = pos2(clear.left() - 12.0, cell.center().y);
                text(painter, name_at, Align2::RIGHT_CENTER, &shown, 15.0, Weight::Regular, argb(SLIDE_VALUE));
                clear
            });
            if clear.is_none() {
                text(painter, right, Align2::RIGHT_CENTER, tr("Choose"), 17.0, Weight::Regular, argb(pc::ACCENT));
            }
            let response = ui.interact(cell, ui.scope_id().with(("plugin folder", g, i)), Sense::click());
            if response.clicked() {
                let on_clear =
                    clear.zip(response.interact_pointer_pos()).is_some_and(|(c, at)| c.expand(8.0).contains(at));
                if on_clear {
                    changed |= plugins.clear_file(control.key.clone());
                } else if let Some((location, name)) = crate::files::pick_plugin_folder(&control.label) {
                    if plugins.set_folder(control.key.clone(), location, name) {
                        changed = true;
                    } else {
                        crate::files::say(tr("This folder couldn't be used."));
                    }
                }
            }
            *y += ROW_HEIGHT;
        }
        PluginControl::File { control } => {
            // its label; the name of what was picked and Clear, or Import; a click picks another
            let cell = Rect::from_min_size(pos2(area.left(), *y), vec2(width, ROW_HEIGHT));
            let at = pos2(cell.left() + 16.0, cell.center().y);
            text(painter, at, Align2::LEFT_CENTER, &control.label, 17.0, Weight::Regular, argb(ACTIONS_ROW));
            let right = pos2(cell.right() - 16.0, cell.center().y);
            let clear = control.chosen.as_ref().map(|chosen| {
                let clear =
                    text(painter, right, Align2::RIGHT_CENTER, tr("Clear"), 17.0, Weight::Regular, argb(pc::ACCENT));
                let shown: String = if chosen.chars().count() > 28 {
                    chosen.chars().take(27).chain(['\u{2026}']).collect()
                } else {
                    chosen.clone()
                };
                let name_at = pos2(clear.left() - 12.0, cell.center().y);
                text(painter, name_at, Align2::RIGHT_CENTER, &shown, 15.0, Weight::Regular, argb(SLIDE_VALUE));
                clear
            });
            if clear.is_none() {
                text(painter, right, Align2::RIGHT_CENTER, tr("Import"), 17.0, Weight::Regular, argb(pc::ACCENT));
            }
            let response = ui.interact(cell, ui.scope_id().with(("plugin file", g, i)), Sense::click());
            if response.clicked() {
                let on_clear =
                    clear.zip(response.interact_pointer_pos()).is_some_and(|(c, at)| c.expand(8.0).contains(at));
                if on_clear {
                    changed |= plugins.clear_file(control.key.clone());
                } else if control.accepts == procraft_core::PluginFileKind::Picture {
                    if let Some((bytes, name)) = crate::files::pick_control_picture(&control.label) {
                        if plugins.set_picture_file(control.key.clone(), name, bytes) {
                            changed = true;
                        } else {
                            crate::files::say(tr("This picture couldn't be used. Pick a PNG or a JPEG."));
                        }
                    }
                } else if let Some((bytes, name)) = crate::files::pick_sound(&control.label) {
                    if plugins.set_sound_file(control.key.clone(), name, bytes) {
                        changed = true;
                    } else {
                        crate::files::say(tr("This sound couldn't be used. On the computer, pick a WAV file."));
                    }
                }
            }
            *y += ROW_HEIGHT;
        }
    }
    changed
}

/// What a plugin's panel was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelTouch {
    /// Row `.0` touched with `.1` (a slider's, a switch's 1 or 0, a choice's place, 1 for a button).
    Touch(u32, f32),
    /// A row of the plugin's texture control kept under `.0` clicked: its Textures sheet opens.
    Textures(String),
    Close,
}

/// How wide a plugin's panel is, and how far in from the window's right and below the bar.
const PANEL_WIDTH: f32 = 340.0;
const PANEL_MARGIN: f32 = 12.0;

/// A slider value as its row shows it: whole with whole steps, else to two places, then its unit.
fn panel_value(value: f32, step: f32, unit: &str) -> String {
    let whole = step >= 1.0 && step.fract() == 0.0;
    if whole { format!("{}{unit}", value.round() as i64) } else { format!("{value:.2}{unit}") }
}

/// The height of `row` in a plugin's panel, `inside` wide.
/// How far apart a plugin panel's colours are, centre to centre.
const SWATCH_STEP: f32 = 30.0;

fn panel_row_height(painter: &Painter, row: &PanelRow, inside: f32) -> f32 {
    match row {
        PanelRow::Text { text } => {
            wrapped(painter, text, 15.0, Weight::Regular, Color32::WHITE, inside - 32.0).size().y + 22.0
        }
        PanelRow::Slider { .. } => SLIDE_HEIGHT,
        // its label, then its brushes under it
        PanelRow::Brushes { .. } => BRUSHES_ROW_HEIGHT,
        // its label, then its buttons under it, on as many lines as they take
        PanelRow::Buttons { buttons, .. } => {
            let lines = button_places(painter, buttons, inside).last().map_or(0.0, |r| r.bottom());
            BUTTONS_TOP + lines + 12.0
        }
        _ => ROW_HEIGHT,
    }
}

/// A plugin panel's row of small buttons: how far below its top they start (its label above them),
/// how tall each is, how far apart, and how much wider than its words.
const BUTTONS_TOP: f32 = 38.0;
const BUTTON_HEIGHT: f32 = 32.0;
const BUTTON_GAP: f32 = 8.0;
const BUTTON_PAD: f32 = 12.0;

/// Where a row's `buttons` go in a card `inside` wide, from its left edge and the buttons' top: side by
/// side, on to another line where one doesn't fit.
fn button_places(painter: &Painter, buttons: &[String], inside: f32) -> Vec<Rect> {
    let room = inside - 32.0;
    let (mut x, mut y) = (0.0, 0.0);
    buttons
        .iter()
        .map(|words| {
            let words = wrapped(painter, words, 15.0, Weight::Regular, Color32::WHITE, f32::INFINITY).size().x;
            let width = (words + 2.0 * BUTTON_PAD).min(room);
            if x > 0.0 && x + width > room {
                (x, y) = (0.0, y + BUTTON_HEIGHT + BUTTON_GAP);
            }
            let place = Rect::from_min_size(pos2(16.0 + x, y), vec2(width, BUTTON_HEIGHT));
            x += width + BUTTON_GAP;
            place
        })
        .collect()
}

/// A plugin panel's row of brushes: how tall, how big each brush's disc is and how far apart.
const BRUSHES_ROW_HEIGHT: f32 = 86.0;
const BRUSH_DISC: f32 = 34.0;
const BRUSH_STEP: f32 = 38.0;

/// The sample strokes a plugin's panel shows its brushes with, by their place in the library, as
/// drawn so far.
pub type Strokes = HashMap<(u32, u32), egui::TextureId>;

/// A brush on a plugin's panel or ring: its sample stroke (`stroke`, once drawn) in a disc of
/// `radius` about `centre`, white on the accent while `chosen`.
fn brush_disc(painter: &Painter, centre: Pos2, radius: f32, stroke: Option<egui::TextureId>, chosen: bool) {
    painter.circle_filled(centre, radius, if chosen { argb(pc::ACCENT) } else { argb(pc::ACTION_DISC) });
    if let Some(stroke) = stroke {
        // the stroke's middle part across the disc, in the square inside it
        let side = radius * std::f32::consts::SQRT_2;
        let shown = Rect::from_center_size(centre, vec2(side, side));
        let uv = Rect::from_min_max(pos2(0.3, 0.0), pos2(0.7, 1.0));
        let tint = if crate::look::light() && !chosen { Color32::BLACK } else { Color32::WHITE };
        painter.image(stroke, shown, uv, tint);
    }
    let edge = if chosen { Stroke::new(2.0, argb(pc::ACCENT)) } else { Stroke::new(1.0, argb(RING_EDGE)) };
    painter.circle_stroke(centre, radius, edge);
}

const RING_EDGE: Themed = Themed(0xFF5A5A5A, 0xFFC0C0C0);

/// How far a ring's first row runs from its middle and each next one further, a colour's disc
/// and a brush's across, and how far its backdrop reaches past its outer row.
const RING_FIRST: f32 = 62.0;
const RING_STEP: f32 = 58.0;
const RING_COLOUR: f32 = 34.0;
const RING_BRUSH: f32 = 52.0;
const RING_MARGIN: f32 = 12.0;

/// How far a ring of `rows` reaches from its middle, its backdrop with it.
fn ring_reach(rows: &[PanelRow]) -> f32 {
    let outer = rows.len().saturating_sub(1) as f32;
    let item = if matches!(rows.last(), Some(PanelRow::Brushes { .. })) { RING_BRUSH } else { RING_COLOUR };
    RING_FIRST + RING_STEP * outer + item / 2.0 + RING_MARGIN
}

/// Where item `i` of `n` sits on row `k` of a ring about `middle`, the first at the top and the
/// rest clockwise, and how big it is (`base` at most): they never touch, 6 apart at least.
fn ring_item(middle: Pos2, k: usize, i: usize, n: usize, base: f32) -> (Pos2, f32) {
    let radius = RING_FIRST + RING_STEP * k as f32;
    let n = n.max(1);
    let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
    // as far apart as their middles are, less 6
    let size = if n == 1 { base } else { base.min(2.0 * radius * (std::f32::consts::PI / n as f32).sin() - 6.0) };
    (middle + vec2(angle.cos(), angle.sin()) * radius, size)
}

/// A plugin's panel shown as a ring (interface 11) about where its action came from (`panel.at`,
/// window pixels; else the window's middle), kept in the window where it fits: its rows of colours
/// and brushes each a ring, the first innermost, on a round backdrop. A tap on a colour or a brush
/// is told as its place; one off the backdrop closes it.
pub fn plugin_ring(ctx: &egui::Context, panel: &PluginPanel, strokes: &Strokes) -> Option<PanelTouch> {
    let screen = ctx.content_rect();
    let reach = ring_reach(&panel.rows);
    let want = panel.at.map_or(screen.center(), |at| pos2(at.x, at.y) / ctx.pixels_per_point());
    let inside = |v: f32, least: f32, most: f32| {
        if most - least < reach * 2.0 { (least + most) / 2.0 } else { v.clamp(least + reach, most - reach) }
    };
    let middle = pos2(inside(want.x, screen.left(), screen.right()), inside(want.y, screen.top(), screen.bottom()));
    let mut asked = None;
    egui::Area::new(Id::unique("plugin ring")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
        let around = ui.allocate_rect(screen, Sense::click());
        let painter = ui.painter().clone();
        painter.circle_filled(middle, reach, argb(panel::POPOVER_FROST));
        painter.circle_stroke(middle, 4.0, Stroke::new(1.5, argb(PANEL_TITLE)));
        for (k, row) in panel.rows.iter().enumerate() {
            let (n, base, chosen) = match row {
                PanelRow::Colours { colours, chosen, .. } => (colours.len(), RING_COLOUR, *chosen),
                PanelRow::Brushes { brushes, chosen, .. } => (brushes.len(), RING_BRUSH, *chosen),
                _ => continue,
            };
            for i in 0..n {
                let (centre, size) = ring_item(middle, k, i, n, base);
                let picked = chosen == Some(i as u32);
                match row {
                    PanelRow::Colours { colours, .. } => {
                        let [_, r, g, b] = colours.get(i).copied().unwrap_or(0).to_be_bytes();
                        let fill = Color32::from_rgb(r, g, b);
                        if picked {
                            painter.circle_stroke(centre, size / 2.0 - 1.0, Stroke::new(2.0, argb(pc::TEXT)));
                            painter.circle_filled(centre, size / 2.0 - 5.0, fill);
                        } else {
                            painter.circle_filled(centre, size / 2.0, fill);
                        }
                    }
                    PanelRow::Brushes { brushes, .. } => {
                        let stroke = brushes.get(i).and_then(|b| strokes.get(&(b.set, b.index)).copied());
                        brush_disc(&painter, centre, size / 2.0, stroke, picked);
                    }
                    _ => {}
                }
                let spot = Rect::from_center_size(centre, vec2(size, size));
                if ui.interact(spot, ui.scope_id().with(("ring item", k, i)), Sense::click()).clicked() {
                    asked = Some(PanelTouch::Touch(k as u32, i as f32));
                }
            }
        }
        // off the backdrop: closed, as Done would
        let off = around.interact_pointer_pos().is_some_and(|p| p.distance(middle) > reach);
        if asked.is_none() && around.clicked() && off {
            asked = Some(PanelTouch::Close);
        }
    });
    asked
}

/// A plugin's panel, floating under the bar at the window's right: its title and Done, then its rows
/// on a card as the Actions panel's are. A slider moved is told as it lets go (`held` keeps where it
/// is meanwhile); anything else at once. Returns what was asked. It shows at the size a plugin
/// gives floating panels, its top right corner where it stays.
#[allow(clippy::too_many_arguments)]
pub fn plugin_panel(
    ctx: &egui::Context,
    look: &mut Look,
    plugins: &Plugins,
    panel: &PluginPanel,
    held: &mut Option<(usize, f32)>,
    backdrops: &mut Vec<f32>,
    strokes: &Strokes,
) -> Option<PanelTouch> {
    let screen = ctx.content_rect();
    let k = panel::part_scale(ctx, procraft_core::InterfacePart::Floating);
    let top = screen.top() + panel::bar_shown(ctx) + PANEL_MARGIN;
    let left = screen.right() - PANEL_MARGIN - PANEL_WIDTH * k;
    let inside = PANEL_WIDTH - 20.0;
    let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("plugin panel measure")));
    let rows_height: f32 = panel.rows.iter().map(|r| panel_row_height(&painter, r, inside)).sum::<f32>()
        + panel.rows.len().saturating_sub(1) as f32;
    let height = (52.0 + 8.0 + rows_height + 10.0).min((screen.bottom() - PANEL_MARGIN - top) / k);
    let rect = Rect::from_min_size(pos2(left, top), vec2(PANEL_WIDTH, height));
    let mut asked = None;
    // laid out at its own size, and drawn (and touched) at its scale from its top left, kept to the
    // window and clipped to it as the window measures it at that scale
    let area = Id::unique("plugin panel");
    let to_window = crate::chrome::scaled_from(rect.min, k);
    ctx.set_transform_layer(egui::LayerId::new(Order::Foreground, area), to_window);
    let measured = to_window.inverse().mul_rect(screen);
    egui::Area::new(area).fixed_pos(rect.min).order(Order::Foreground).constrain_to(measured).show(ctx, |ui| {
        ui.allocate_rect(rect, Sense::click());
        panel::floating_frame(ui, look, "plugin panel frame", rect, k, backdrops);
        let painter = ui.painter().clone();
        let title_at = pos2(rect.left() + 24.0, rect.top() + 22.5);
        text(&painter, title_at, Align2::LEFT_TOP, &panel.title, 22.0, Weight::Bold, argb(crate::panel::PANEL_TITLE));
        let done_at = pos2(rect.right() - 24.0, rect.top() + 33.0);
        let done = text(&painter, done_at, Align2::RIGHT_CENTER, tr("Done"), 17.0, Weight::Regular, argb(pc::ACCENT));
        if ui.interact(done.expand(8.0), ui.scope_id().with("plugin panel done"), Sense::click()).clicked() {
            asked = Some(PanelTouch::Close);
        }
        let list = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top() + 52.0 + 8.0), rect.max - vec2(10.0, 10.0));
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("plugin panel rows")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let card_height = rows_height;
                    let (card, _) = ui.allocate_exact_size(vec2(list.width(), card_height), Sense::hover());
                    let painter = ui.painter().clone();
                    painter.rect_filled(card, 13, argb(ACTIONS_GROUP));
                    let mut y = card.top();
                    for (i, row) in panel.rows.iter().enumerate() {
                        if i > 0 {
                            let line = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), 1.0));
                            painter.rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
                            y += 1.0;
                        }
                        let h = panel_row_height(&painter, row, inside);
                        let cell = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), h));
                        let label_at = pos2(cell.left() + 16.0, cell.center().y);
                        let tapped = |ui: &Ui| {
                            ui.interact(cell, ui.scope_id().with(("plugin row", i)), Sense::click()).clicked()
                        };
                        let row_at = i as u32;
                        match row {
                            PanelRow::Text { text: words } => {
                                let said = wrapped(
                                    &painter,
                                    words,
                                    15.0,
                                    Weight::Regular,
                                    argb(ACTIONS_ROW),
                                    cell.width() - 32.0,
                                );
                                crate::look::draw_layout(
                                    &painter,
                                    pos2(cell.left() + 16.0, cell.top() + 11.0),
                                    said,
                                    argb(ACTIONS_ROW),
                                );
                            }
                            PanelRow::Slider { label, least, most, step, value, unit } => {
                                let shown = held.filter(|(at, _)| *at == i).map_or(*value, |(_, v)| v);
                                let along = (shown - least) / (most - least);
                                let words = panel_value(shown, *step, unit);
                                if let Some(at) = slide_row(ui, cell, label, &words, along, (usize::MAX, i)) {
                                    let to = least + at * (most - least);
                                    let to =
                                        if *step > 0.0 { least + ((to - least) / step).round() * step } else { to };
                                    *held = Some((i, to.clamp(*least, *most)));
                                }
                            }
                            PanelRow::Switch { label, on } => {
                                text(
                                    &painter,
                                    label_at,
                                    Align2::LEFT_CENTER,
                                    label,
                                    17.0,
                                    Weight::Regular,
                                    argb(ACTIONS_ROW),
                                );
                                let switch_at = pos2(cell.right() - 8.0 - 63.0, cell.center().y - 14.0);
                                crate::transform::switch(ui, switch_at, *on, ("plugin panel switch", i));
                                if tapped(ui) {
                                    asked = Some(PanelTouch::Touch(row_at, if *on { 0.0 } else { 1.0 }));
                                }
                            }
                            PanelRow::Choice { label, options, chosen } => {
                                text(
                                    &painter,
                                    label_at,
                                    Align2::LEFT_CENTER,
                                    label,
                                    17.0,
                                    Weight::Regular,
                                    argb(ACTIONS_ROW),
                                );
                                let picked = options.get(*chosen as usize).map_or("", String::as_str);
                                let right = pos2(cell.right() - 16.0, cell.center().y);
                                text(
                                    &painter,
                                    right,
                                    Align2::RIGHT_CENTER,
                                    picked,
                                    17.0,
                                    Weight::Regular,
                                    argb(pc::ACCENT),
                                );
                                if tapped(ui) {
                                    let next = (*chosen as usize + 1) % options.len().max(1);
                                    asked = Some(PanelTouch::Touch(row_at, next as f32));
                                }
                            }
                            PanelRow::Button { label } => {
                                text(
                                    &painter,
                                    label_at,
                                    Align2::LEFT_CENTER,
                                    label,
                                    17.0,
                                    Weight::Regular,
                                    argb(pc::ACCENT),
                                );
                                if tapped(ui) {
                                    asked = Some(PanelTouch::Touch(row_at, 1.0));
                                }
                            }
                            // its label, then small buttons under it, each its own
                            PanelRow::Buttons { label, buttons } => {
                                let label_at = pos2(cell.left() + 16.0, cell.top() + 21.0);
                                let ink = argb(ACTIONS_ROW);
                                text(&painter, label_at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink);
                                for (at, place) in button_places(&painter, buttons, inside).into_iter().enumerate() {
                                    let place = place.translate(vec2(cell.left(), cell.top() + BUTTONS_TOP));
                                    painter.rect_filled(place, 8, argb(pc::ACTION_DISC));
                                    let words = buttons.get(at).map_or("", String::as_str);
                                    let accent = argb(pc::ACCENT);
                                    text(
                                        &painter,
                                        place.center(),
                                        Align2::CENTER_CENTER,
                                        words,
                                        15.0,
                                        Weight::Regular,
                                        accent,
                                    );
                                    let id = ui.scope_id().with(("plugin button", i, at)); // i18n: literal
                                    let spot = place.expand2(vec2(BUTTON_GAP / 2.0, 4.0));
                                    if ui.interact(spot, id, Sense::click()).clicked() {
                                        asked = Some(PanelTouch::Touch(row_at, at as f32));
                                    }
                                }
                            }
                            // its label, then each colour a disc from the row's right end, the
                            // one chosen ringed
                            PanelRow::Colours { label, colours, chosen } => {
                                text(
                                    &painter,
                                    label_at,
                                    Align2::LEFT_CENTER,
                                    label,
                                    17.0,
                                    Weight::Regular,
                                    argb(ACTIONS_ROW),
                                );
                                let count = colours.len();
                                for (at, &colour) in colours.iter().enumerate() {
                                    let x =
                                        cell.right() - 10.0 - SWATCH_STEP / 2.0 - (count - 1 - at) as f32 * SWATCH_STEP;
                                    let centre = pos2(x, cell.center().y);
                                    let [_, r, g, b] = colour.to_be_bytes();
                                    let fill = Color32::from_rgb(r, g, b);
                                    if *chosen == Some(at as u32) {
                                        painter.circle_stroke(centre, 11.0, egui::Stroke::new(2.0, argb(ACTIONS_ROW)));
                                        painter.circle_filled(centre, 8.0, fill);
                                    } else {
                                        painter.circle_filled(centre, 12.0, fill);
                                    }
                                    let spot = Rect::from_center_size(centre, vec2(SWATCH_STEP, cell.height()));
                                    let id = ui.scope_id().with(("plugin colour", i, at)); // i18n: literal
                                    if ui.interact(spot, id, Sense::click()).clicked() {
                                        asked = Some(PanelTouch::Touch(row_at, at as f32));
                                    }
                                }
                            }
                            // its label, then each brush's stroke in a disc under it, the one
                            // chosen on the accent
                            PanelRow::Brushes { label, brushes, chosen } => {
                                let label_at = pos2(cell.left() + 16.0, cell.top() + 22.0);
                                text(
                                    &painter,
                                    label_at,
                                    Align2::LEFT_CENTER,
                                    label,
                                    17.0,
                                    Weight::Regular,
                                    argb(ACTIONS_ROW),
                                );
                                for (at, b) in brushes.iter().enumerate() {
                                    let x = cell.left() + 16.0 + BRUSH_DISC / 2.0 + at as f32 * BRUSH_STEP;
                                    let centre = pos2(x, cell.top() + 44.0 + BRUSH_DISC / 2.0);
                                    let stroke = strokes.get(&(b.set, b.index)).copied();
                                    brush_disc(&painter, centre, BRUSH_DISC / 2.0, stroke, *chosen == Some(at as u32));
                                    let spot = Rect::from_center_size(centre, vec2(BRUSH_STEP, BRUSH_STEP));
                                    let id = ui.scope_id().with(("plugin brush", i, at));
                                    if ui.interact(spot, id, Sense::click()).clicked() {
                                        asked = Some(PanelTouch::Touch(row_at, at as f32));
                                    }
                                }
                            }
                            // its label, and the keys at its end as a file control's name is
                            PanelRow::Keys { label, keys } => {
                                keys_row(&painter, cell, label, keys);
                                if tapped(ui) {
                                    asked = Some(PanelTouch::Touch(row_at, 1.0));
                                }
                            }
                            // one of its texture controls, as its card shows it (others show nothing)
                            PanelRow::Control { key } => {
                                let texture =
                                    plugins.plugins().into_iter().flat_map(|p| p.controls).find_map(|c| match c {
                                        PluginControl::Texture { control } if control.key == *key => Some(control),
                                        _ => None,
                                    });
                                if let Some(control) = texture {
                                    let ink = argb(ACTIONS_ROW);
                                    text(
                                        &painter,
                                        label_at,
                                        Align2::LEFT_CENTER,
                                        &control.label,
                                        17.0,
                                        Weight::Regular,
                                        ink,
                                    );
                                    let right = pos2(cell.right() - 16.0, cell.center().y);
                                    let shown = crate::textures::chosen_name(plugins, &control);
                                    text(
                                        &painter,
                                        right,
                                        Align2::RIGHT_CENTER,
                                        &shown,
                                        17.0,
                                        Weight::Regular,
                                        argb(pc::ACCENT),
                                    );
                                    if tapped(ui) {
                                        asked = Some(PanelTouch::Textures(key.clone()));
                                    }
                                }
                            }
                        }
                        y += h;
                    }
                });
        });
    });
    // a slider let go is told where it went
    if !ctx.input(|i| i.pointer.any_down())
        && let Some((row, value)) = held.take()
    {
        asked = asked.take().or(Some(PanelTouch::Touch(row as u32, value)));
    }
    asked
}

/// A small menu hanging beside `row`: `labels`, each with a round mark, `chosen`'s ticked; 254
/// wide, its left edge 54 in from the row's right end, kept on the screen. Returns the one picked.
#[allow(clippy::too_many_arguments)]
fn choice_menu(
    menu: &mut Menu,
    ctx: &egui::Context,
    look: &mut Look,
    backdrops: &mut Vec<f32>,
    id: &str,
    row: Rect,
    labels: &[&str],
    chosen: usize,
) -> Option<usize> {
    let height = 8.0 + 40.0 * labels.len() as f32 + 8.0;
    let screen = panel::screen(ctx);
    let top = (row.top() - 8.0).min(screen.bottom() - 8.0 - height).max(screen.top() + 8.0);
    let rect = Rect::from_min_size(pos2(row.right() - 54.0, top), vec2(254.0, height));
    let mut picked = None;
    menu.show(ctx, id, rect, rect.min, CHOICE_MENU, backdrops, |ui| {
        for (i, label) in labels.iter().enumerate() {
            let line =
                Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0 + 40.0 * i as f32), vec2(rect.width(), 40.0));
            let at = pos2(line.left() + 20.0, line.center().y);
            text(ui.painter(), at, Align2::LEFT_CENTER, label, 14.5, Weight::Regular, argb(pc::TEXT));
            radio(ui, look, pos2(line.right() - 19.0 - 9.0, line.center().y), i == chosen);
            if ui.interact(line, ui.scope_id().with((id, i)), Sense::click()).clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// A radio mark centred at `at`: blue with a tick when chosen, else a grey ring.
pub(crate) fn radio(ui: &Ui, look: &mut Look, at: Pos2, chosen: bool) {
    if chosen {
        ui.painter().circle_filled(at, 9.0, argb(pc::ACCENT));
        look.icon(ui, &icons::TICK, at, 12.0, Color32::WHITE);
    } else {
        ui.painter().circle_stroke(at, 9.0 - 0.75, Stroke::new(1.5, argb(RADIO_RING)));
    }
}

/// Choices as rows of a rounded group in `rect`, the chosen one a full blue row. Returns the one
/// tapped.
fn choice_group(ui: &Ui, rect: Rect, labels: &[&str], chosen: usize, g: usize) -> Option<usize> {
    ui.painter().rect_filled(rect, 18, argb(ACTIONS_GROUP));
    let mut tapped = None;
    let mut y = rect.top();
    for (i, label) in labels.iter().enumerate() {
        if i > 0 && i != chosen && i - 1 != chosen {
            let line = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 1.0));
            ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
            y += 1.0;
        }
        let row = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), CHOICE_HEIGHT));
        if i == chosen {
            let corner = |at: bool| if at { 18 } else { 0 };
            let corners = egui::CornerRadius {
                nw: corner(i == 0),
                ne: corner(i == 0),
                sw: corner(i + 1 == labels.len()),
                se: corner(i + 1 == labels.len()),
            };
            ui.painter().rect_filled(row, corners, argb(pc::ACCENT));
        }
        let ink = if i == chosen { Color32::WHITE } else { argb(PANEL_TITLE) };
        let at = pos2(row.left() + 16.0, row.center().y);
        text_in(ui.painter(), at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, row.width() - 32.0);
        if ui.interact(row, ui.scope_id().with(("choice", g, i)), Sense::click()).clicked() {
            tapped = Some(i);
        }
        y += CHOICE_HEIGHT;
    }
    tapped
}

/// A group: led by its heading (above it, not a row of it), its rows on a dark rounded wash with
/// faint lines between them (none between sliders). Returns what was tapped, and where each row
/// is.
fn group_view(ui: &mut Ui, rows: &[Row], g: usize, swipes: &mut Swipes) -> (Option<Tapped>, Vec<Rect>) {
    let width = ui.available_width();
    let mut rows = rows.iter().peekable();
    if let Some(Row::Heading(label)) = rows.peek() {
        let (band, _) = ui.allocate_exact_size(vec2(width, HEADING_HEIGHT), Sense::hover());
        let (at, room) = (band.min + vec2(13.0, 7.0), width - 2.0 * 13.0);
        text_in(ui.painter(), at, Align2::LEFT_TOP, label, 14.0, Weight::Bold, argb(PANEL_TITLE), room);
        rows.next();
    }
    let rows: Vec<&Row> = rows.collect();
    let (area, _) = ui.allocate_exact_size(vec2(width, group_height_of(&rows)), Sense::hover());
    ui.painter().rect_filled(area, 22, argb(ACTIONS_GROUP));
    let mut tapped = None;
    let mut cells = Vec::new();
    let mut y = area.top();
    for (i, row) in rows.iter().enumerate() {
        let after_slide = i > 0 && matches!(rows.get(i - 1), Some(Row::Slide(..)));
        if i > 0 && !(after_slide && matches!(row, Row::Slide(..))) {
            let line = Rect::from_min_size(pos2(area.left(), y), vec2(width, 1.0));
            ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
            y += 1.0;
        }
        let cell = Rect::from_min_size(pos2(area.left(), y), vec2(width, row.height()));
        cells.push(cell);
        // the first and last rows follow the group's rounded corners
        let corner = |at: bool| if at { 22 } else { 0 };
        let corners = egui::CornerRadius {
            nw: corner(i == 0),
            ne: corner(i == 0),
            sw: corner(i + 1 == rows.len()),
            se: corner(i + 1 == rows.len()),
        };
        let label_at = pos2(cell.left() + 16.0, cell.center().y);
        let switch_at = pos2(cell.right() - 8.0 - 63.0, cell.center().y - 14.0);
        match row {
            Row::Button(label, value, act) => {
                let response = ui.interact(cell, ui.scope_id().with(("row", g, i)), Sense::click());
                button_row(ui, &response, cell, corners, label, *value, act.is_some());
                if response.clicked() {
                    tapped = act.map(Tapped::Act);
                }
            }
            Row::Private(label, private, act, private_act) => {
                if let Some(t) = private_row(ui, cell, corners, (label, private), (*act, *private_act), swipes, (g, i))
                {
                    tapped = Some(t);
                }
            }
            Row::Switch(label, on, Some(act)) => {
                let room = switch_at.x - LABEL_GAP - label_at.x;
                text_in(
                    ui.painter(),
                    label_at,
                    Align2::LEFT_CENTER,
                    label,
                    17.0,
                    Weight::Regular,
                    argb(ACTIONS_ROW),
                    room,
                );
                crate::transform::switch(ui, switch_at, *on, label);
                if ui.interact(cell, ui.scope_id().with(("switch", g, i)), Sense::click()).clicked() {
                    tapped = Some(Tapped::Act(*act));
                }
            }
            Row::Switch(label, on, None) => {
                let (ink, room) = (argb(ACTIONS_DISABLED), switch_at.x - LABEL_GAP - label_at.x);
                text_in(ui.painter(), label_at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, room);
                // a 63 x 28 switch, shown as it is: it can't be changed here
                let track = Rect::from_min_size(switch_at, vec2(63.0, 28.0));
                ui.painter().rect_filled(track, 14, argb(SWITCH_FIXED));
                let knob =
                    Rect::from_min_size(track.min + vec2(2.0 + if *on { 22.0 } else { 0.0 }, 2.0), vec2(37.0, 24.0));
                ui.painter().rect_filled(knob, 12, argb(SWITCH_FIXED_KNOB));
            }
            Row::Slide(label, value, fraction, _, which) => {
                if let Some(at) = slide_row(ui, cell, label, value, *fraction, (g, i)) {
                    tapped = Some(Tapped::Slid(*which, at));
                }
            }
            Row::Heading(_) => {}
        }
        y += row.height();
    }
    (tapped, cells)
}

/// A button row at `cell`: it turns blue while it is held (`response`), its text white; dimmed
/// unless it does something (`acts`). Its value, if any, on the right.
fn button_row(
    ui: &Ui,
    response: &egui::Response,
    cell: Rect,
    corners: egui::CornerRadius,
    label: &str,
    value: Option<&str>,
    acts: bool,
) {
    let held = response.is_pointer_button_down_on() && !response.dragged();
    let lit = if acts { highlight(ui.ctx(), response.id, held) } else { 0.0 };
    if lit > 0.0 {
        ui.painter().rect_filled(cell, corners, argb(pc::ACCENT).gamma_multiply(lit));
    }
    let idle = if acts { argb(ACTIONS_ROW) } else { argb(ACTIONS_DISABLED) };
    let ink = mix(idle, Color32::WHITE, lit);
    // its value first, the label in the room left of it
    let mut end = cell.right() - 16.0;
    if let Some(v) = value {
        let shown = mix(argb(TAB_IDLE), Color32::WHITE, lit);
        let at = pos2(cell.right() - 16.0, cell.center().y);
        end = text(ui.painter(), at, Align2::RIGHT_CENTER, v, 15.0, Weight::Regular, shown).left() - LABEL_GAP;
    }
    let at = pos2(cell.left() + 16.0, cell.center().y);
    text_in(ui.painter(), at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, end - at.x);
}

/// A row with a private action at `cell`: a swipe to the left slides it open (let go past halfway
/// it stays open), its private button coming in from the right; a tap on the row closes it again,
/// one on the button does it privately. Returns what was tapped.
fn private_row(
    ui: &Ui,
    cell: Rect,
    corners: egui::CornerRadius,
    (label, private): (&str, &str),
    (act, private_act): (Option<Act>, Option<Act>),
    swipes: &mut Swipes,
    at: (usize, usize),
) -> Option<Tapped> {
    let now = ui.input(|i| i.time);
    let id = ui.scope_id().with(("private row", at));
    let response = ui.interact(cell, id, Sense::click_and_drag());
    let swipe = swipes.entry(at).or_default();
    if response.drag_started() {
        swipe.dragging = Some(swipe.at(now));
    }
    if let Some(d) = swipe.dragging.as_mut() {
        *d = (*d - response.drag_delta().x).clamp(0.0, PRIVATE_SLIDE);
    }
    if response.drag_stopped() {
        let open = swipe.at(now) > PRIVATE_SLIDE / 2.0;
        swipe.settle(open, now);
    }
    let slide = swipe.at(now);
    if swipe.dragging.is_none() && (now - swipe.since) < f64::from(PRIVATE_SETTLE_S) {
        ui.ctx().request_repaint();
    }
    let painter = ui.painter_at(cell);
    if slide <= 0.0 {
        button_row(ui, &response, cell, corners, label, None, act.is_some());
        return response.clicked().then_some(act).flatten().map(Tapped::Act);
    }
    // slid aside, the row only closes again when tapped
    let ink = if act.is_some() { argb(ACTIONS_ROW) } else { argb(ACTIONS_DISABLED) };
    let label_at = pos2(cell.left() + 16.0 - slide, cell.center().y);
    let left = cell.right() - PRIVATE_WIDTH + (PRIVATE_SLIDE - slide);
    let room = cell.width() - 32.0;
    text_in(&painter, label_at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, room);
    let button = Rect::from_min_size(pos2(left, cell.top()), vec2(PRIVATE_WIDTH, cell.height()));
    // rounded 13, its outer corners as round as the group's where it meets them
    let round = egui::CornerRadius { nw: 13, sw: 13, ne: corners.ne.max(13), se: corners.se.max(13) };
    painter.rect_filled(button, round, argb(PRIVATE_FILL));
    let ink = if private_act.is_some() { argb(PRIVATE_INK) } else { argb(ACTIONS_DISABLED) };
    let room = PRIVATE_WIDTH - 32.0;
    text_in(&painter, button.center(), Align2::CENTER_CENTER, private, 17.0, Weight::Regular, ink, room);
    let pressed = ui.interact(button.intersect(cell), id.with("private"), Sense::click()).clicked();
    if pressed && private_act.is_some() {
        *swipe = Swipe::default();
        return private_act.map(Tapped::Act);
    }
    if response.clicked() {
        swipe.settle(false, now);
    }
    None
}

/// The rows' height in a group, with the lines between them (none between sliders).
fn group_height_of(rows: &[&Row]) -> f32 {
    rows.iter().map(|r| r.height()).sum::<f32>()
        + rows.windows(2).filter(|w| !matches!(w, [Row::Slide(..), Row::Slide(..)])).count() as f32
}

/// A slider row at `cell`: the name and value on top, the bar under them, blue up to a small white
/// knob; dragged or tapped along, it goes there. Returns where it was set (0..1), while held.
fn slide_row(ui: &Ui, cell: Rect, label: &str, value: &str, fraction: f32, id: (usize, usize)) -> Option<f32> {
    let set = slide_touch(ui, cell, id);
    slide_look(ui.painter(), cell, label, value, fraction);
    set
}

/// How far in from its row's sides a slider's track runs.
const SLIDE_INSET: f32 = 16.0;

/// How far along the slider row `cell`'s track (0..1) `at` is.
fn slide_along(cell: Rect, at: Pos2) -> f32 {
    ((at.x - cell.left() - SLIDE_INSET) / (cell.width() - 2.0 * SLIDE_INSET)).clamp(0.0, 1.0)
}

/// The pointer on the slider row at `cell`.
fn slide_response(ui: &Ui, cell: Rect, id: (usize, usize)) -> egui::Response {
    ui.interact(cell, ui.scope_id().with(("slide", id)), Sense::click_and_drag())
}

/// Where the slider row at `cell` was set (0..1), while held.
fn slide_touch(ui: &Ui, cell: Rect, id: (usize, usize)) -> Option<f32> {
    let response = slide_response(ui, cell, id);
    let held = response.is_pointer_button_down_on() || response.clicked();
    held.then(|| response.interact_pointer_pos()).flatten().map(|p| slide_along(cell, p))
}

/// A slider row as it looks at `cell`, `fraction` along.
fn slide_look(painter: &Painter, cell: Rect, label: &str, value: &str, fraction: f32) {
    let inset = SLIDE_INSET;
    let (name_at, value_at) = (pos2(cell.left() + 16.0, cell.top() + 9.0), pos2(cell.right() - 19.0, cell.top() + 9.0));
    let shown = text(painter, value_at, Align2::RIGHT_TOP, value, 17.0, Weight::Regular, argb(SLIDE_VALUE));
    let room = shown.left() - LABEL_GAP - name_at.x;
    text_in(painter, name_at, Align2::LEFT_TOP, label, 17.0, Weight::Regular, argb(SLIDE_LABEL), room);
    let y = cell.bottom() - 17.5;
    let (from, to) = (cell.left() + inset, cell.right() - inset);
    let x = from + fraction.clamp(0.0, 1.0) * (to - from);
    painter.rect_filled(Rect::from_min_max(pos2(from, y - 1.5), pos2(to, y + 1.5)), 0, argb(SLIDE_TRACK));
    painter.rect_filled(Rect::from_min_max(pos2(from, y - 1.5), pos2(x, y + 1.5)), 0, argb(pc::ACCENT));
    painter.rect_filled(Rect::from_center_size(pos2(x, y), vec2(16.0, 10.0)), 5, Color32::WHITE);
}

/// A plugin panel's row of keys in `cell`: `keys` whole at its end, and `label` in the room they
/// leave it but a gap, drawn smaller or cut short past that. Where each went.
fn keys_row(painter: &Painter, cell: Rect, label: &str, keys: &str) -> (Rect, Rect) {
    let y = cell.center().y;
    let right = pos2(cell.right() - 16.0, y);
    let keys = text(painter, right, Align2::RIGHT_CENTER, keys, 15.0, Weight::Regular, argb(SLIDE_VALUE));
    let left = pos2(cell.left() + 16.0, y);
    let room = (keys.left() - KEYS_GAP - left.x).max(0.0);
    let ink = argb(ACTIONS_ROW);
    (text_in(painter, left, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, room), keys)
}

/// The least room between a row's label and its keys, as on the tablet.
const KEYS_GAP: f32 = 12.0;

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers, PointerButton, RawInput};
    use procraft_core::{PluginSlider, PluginSwitch};

    use super::*;

    /// What a tap at `at` on a plugin's panel of a button, a switch, a choice and a row of keys asks
    /// (the window 1200 wide).
    fn panel_tapped(at: impl Fn(Rect) -> Pos2) -> Option<PanelTouch> {
        panel_tapped_at(1.0, at)
    }

    /// As [`panel_tapped`], floating panels shown `scale` times as big: `at` where it is laid out,
    /// the tap where that shows.
    fn panel_tapped_at(scale: f32, at: impl Fn(Rect) -> Pos2) -> Option<PanelTouch> {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let panel = PluginPanel {
            title: "Squares".to_owned(),
            rows: vec![
                PanelRow::Button { label: "Add a layer".to_owned() },
                PanelRow::Switch { label: "Round".to_owned(), on: true },
                PanelRow::Choice {
                    label: "Shape".to_owned(),
                    options: vec!["Dots".to_owned(), "Lines".to_owned()],
                    chosen: 1,
                },
                PanelRow::Keys { label: "Undo".to_owned(), keys: "Ctrl+Z".to_owned() },
                PanelRow::Colours {
                    label: "Colour".to_owned(),
                    colours: vec![0xFF0000, 0x00FF00, 0x0000FF],
                    chosen: None,
                },
                PanelRow::Buttons {
                    label: "Order".to_owned(),
                    buttons: ["To front", "Raise", "Lower", "To back", "Something longer", "And more"]
                        .map(str::to_owned)
                        .to_vec(),
                },
            ],
            key_press: false,
            ring: false,
            at: None,
        };
        let top = pc::BAR_HEIGHT + PANEL_MARGIN;
        let left = 1200.0 - PANEL_MARGIN - PANEL_WIDTH * scale;
        let rect = Rect::from_min_size(pos2(left, top), vec2(PANEL_WIDTH, 300.0));
        let point = crate::chrome::scaled_from(rect.min, scale) * at(rect);
        let (mut time, mut asked, mut held) = (0.0, None, None);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for step in 0..6 {
            time += 1.0 / 60.0;
            let events = match step {
                2 => vec![Event::PointerMoved(point)],
                3 => vec![press(point, true)],
                4 => vec![press(point, false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                panel::put_part_scales(ui.ctx(), [scale, 1.0, 1.0, 1.0, 1.0]);
                asked = asked.take().or(plugin_panel(
                    ui.ctx(),
                    &mut look,
                    &Plugins::new(),
                    &panel,
                    &mut held,
                    &mut Vec::new(),
                    &Strokes::new(),
                ));
            });
            output.textures_delta.clear();
        }
        asked
    }

    /// A plugin panel's long label beside two keys ends a gap before them, on its row; the keys show
    /// whole, and a short label as it was.
    #[test]
    fn a_long_label_in_a_row_of_keys_never_runs_into_them() {
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let cell = Rect::from_min_size(pos2(100.0, 200.0), vec2(PANEL_WIDTH - 20.0, 44.0));
        let raw =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            let two = "Ctrl+Delete  Ctrl+Backspace";
            for (label, keys, whole) in [
                ("Clear the layer", two, false),
                ("Eyedropper: the next touch picks a colour", two, false),
                ("Eyedropper: the next touch picks a colour", "M", false),
                ("Undo", "Ctrl+Z", true),
            ] {
                let (l, k) = keys_row(painter, cell, label, keys);
                assert!(l.right() <= k.left() - KEYS_GAP + 0.5, "{label}: {l:?} {k:?}");
                assert!(l.width() > 20.0 && l.top() >= cell.top() && l.bottom() <= cell.bottom(), "{label}: {l:?}");
                let wide = |text: &str, size: f32| crate::look::text_width(painter, text, size, Weight::Regular);
                assert!((k.width() - wide(keys, 15.0)).abs() < 0.5, "{keys} whole");
                assert!((k.right() - (cell.right() - 16.0)).abs() < 0.5);
                if whole {
                    assert!((l.width() - wide(label, 17.0)).abs() < 0.5, "{label} whole");
                }
            }
        });
        output.textures_delta.clear();
    }

    /// Help ends with Share log, after Advanced settings in the second group, as on the tablet.
    #[test]
    fn help_offers_share_log_after_advanced_settings() {
        let help = TABS.iter().position(|(name, _)| *name == "Help").unwrap();
        let labels: Vec<Vec<(&str, bool)>> = groups(help, &Showing::default(), &Prefs::default())
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|row| match row {
                        Row::Button(label, _, act) => (*label, matches!(act, Some(Act::ShareLog))),
                        _ => ("", false),
                    })
                    .collect()
            })
            .collect();
        assert_eq!(
            labels,
            [
                vec![("About ProCraft", false), ("Licences", false)],
                vec![("Keyboard shortcuts", false), ("Advanced settings", false), ("Share log", true)],
            ]
        );
    }

    #[test]
    fn a_plugin_panel_s_rows_tell_their_touches_and_done_closes_it() {
        // rows from 60 below the top, 44 tall with a line between
        let row = |i: f32| move |r: Rect| pos2(r.left() + 60.0, r.top() + 60.0 + 22.0 + i * 45.0);
        assert_eq!(panel_tapped(row(0.0)), Some(PanelTouch::Touch(0, 1.0)), "the button");
        assert_eq!(panel_tapped(row(1.0)), Some(PanelTouch::Touch(1, 0.0)), "the switch turned off");
        assert_eq!(panel_tapped(row(2.0)), Some(PanelTouch::Touch(2, 0.0)), "the choice to the next, round");
        assert_eq!(panel_tapped(row(3.0)), Some(PanelTouch::Touch(3, 1.0)), "the keys");
        // the colours from the row's right end, each its place; the label between them none
        let colour =
            |from_right: f32| move |r: Rect| pos2(r.right() - 25.0 - from_right * 30.0, r.top() + 82.0 + 4.0 * 45.0);
        assert_eq!(panel_tapped(colour(0.0)), Some(PanelTouch::Touch(4, 2.0)), "the last colour");
        assert_eq!(panel_tapped(colour(2.0)), Some(PanelTouch::Touch(4, 0.0)), "the first colour");
        assert_eq!(panel_tapped(row(4.0)), None, "the colours' label");
        // the small buttons under their label, each its place; those that don't fit on a line below
        let button = |x: f32, line: f32| {
            move |r: Rect| pos2(r.left() + x, r.top() + 60.0 + 5.0 * 45.0 + BUTTONS_TOP + 16.0 + line * 40.0)
        };
        assert_eq!(panel_tapped(button(40.0, 0.0)), Some(PanelTouch::Touch(5, 0.0)), "the first button");
        assert_eq!(panel_tapped(button(130.0, 0.0)), Some(PanelTouch::Touch(5, 1.0)), "the next");
        let Some(PanelTouch::Touch(5, below)) = panel_tapped(button(40.0, 1.0)) else {
            panic!("none on a second line")
        };
        assert!(below >= 2.0, "{below}");
        assert_eq!(panel_tapped(row(5.0)), None, "the buttons' label");
        assert_eq!(panel_tapped(|r| pos2(r.right() - 40.0, r.top() + 33.0)), Some(PanelTouch::Close));
        assert_eq!(panel_tapped(|r| pos2(r.left() + 60.0, r.top() + 20.0)), None, "the title does nothing");
    }

    #[test]
    fn a_pen_s_tap_on_a_plugin_panel_row_reaches_it_as_a_touch_with_its_wobble() {
        // the system's pen: its touches, which egui-winit also makes its pointer's, and the moves
        // a pen makes between press and lift without going anywhere
        let row = |r: Rect| pos2(r.left() + 60.0, r.top() + 60.0 + 22.0 + 45.0);
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let panel = PluginPanel {
            title: "Squares".to_owned(),
            rows: vec![
                PanelRow::Button { label: "Add a layer".to_owned() },
                PanelRow::Switch { label: "Round".to_owned(), on: true },
            ],
            key_press: false,
            ring: false,
            at: None,
        };
        let top = pc::BAR_HEIGHT + PANEL_MARGIN;
        let rect = Rect::from_min_size(pos2(1200.0 - PANEL_MARGIN - PANEL_WIDTH, top), vec2(PANEL_WIDTH, 300.0));
        let at = row(rect);
        let touch = |phase, pos| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: Some(0.4),
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frames = vec![Vec::new(), Vec::new()];
        frames.push(vec![touch(egui::TouchPhase::Start, at), Event::PointerMoved(at), button(at, true)]);
        for k in 1..=4 {
            let wobble = at + vec2(0.4 * k as f32, -0.3 * k as f32);
            frames.push(vec![touch(egui::TouchPhase::Move, wobble), Event::PointerMoved(wobble)]);
        }
        let end = at + vec2(1.6, -1.2);
        frames.push(vec![touch(egui::TouchPhase::End, end), button(end, false), Event::PointerGone]);
        frames.push(Vec::new());
        let (mut time, mut asked, mut held) = (0.0, None, None);
        for events in frames {
            time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                asked = asked.take().or(plugin_panel(
                    ui.ctx(),
                    &mut look,
                    &Plugins::new(),
                    &panel,
                    &mut held,
                    &mut Vec::new(),
                    &Strokes::new(),
                ));
            });
            output.textures_delta.clear();
        }
        assert_eq!(asked, Some(PanelTouch::Touch(1, 0.0)), "the switch turned off");
    }

    /// What a press and lift at `at` asks of a ring of three colours and two brushes about window
    /// pixel `about` (none: the window's middle), the window 1200 by 900 at a pixel a point.
    fn ring_tapped(about: Option<(f32, f32)>, at: Pos2) -> Option<PanelTouch> {
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let brush = |index| procraft_core::PanelBrush { set: 0, index, name: "B".to_owned() };
        let colours = vec![0xFF0000, 0x00FF00, 0x0000FF];
        let panel = PluginPanel {
            title: "Palette".to_owned(),
            rows: vec![
                PanelRow::Colours { label: "C".to_owned(), colours, chosen: Some(1) },
                PanelRow::Brushes { label: "B".to_owned(), brushes: vec![brush(0), brush(1)], chosen: None },
            ],
            key_press: false,
            ring: true,
            at: about.map(|(x, y)| procraft_core::PanelPoint { x, y }),
        };
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (mut time, mut asked) = (0.0, None);
        for step in 0..6 {
            time += 1.0 / 60.0;
            let events = match step {
                2 => vec![Event::PointerMoved(at)],
                3 => vec![press(at, true)],
                4 => vec![press(at, false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                asked = asked.take().or(plugin_ring(ui.ctx(), &panel, &Strokes::new()));
            });
            output.textures_delta.clear();
        }
        asked
    }

    #[test]
    fn a_ring_opens_where_the_pen_was_and_tells_each_colour_and_brush_tapped() {
        let pen = pos2(400.0, 300.0);
        let about = Some((400.0, 300.0));
        // the colours on the first ring from the top, clockwise; the brushes on the second
        assert_eq!(ring_tapped(about, pen + vec2(0.0, -RING_FIRST)), Some(PanelTouch::Touch(0, 0.0)));
        let second = ring_item(pen, 0, 1, 3, RING_COLOUR).0;
        assert_eq!(ring_tapped(about, second), Some(PanelTouch::Touch(0, 1.0)));
        let below = pen + vec2(0.0, RING_FIRST + RING_STEP);
        assert_eq!(ring_tapped(about, below), Some(PanelTouch::Touch(1, 1.0)));
        // between the rings nothing, off the backdrop closed
        assert_eq!(ring_tapped(about, pen + vec2(0.0, 30.0)), None);
        assert_eq!(ring_tapped(about, pos2(1000.0, 800.0)), Some(PanelTouch::Close));
        // from its card: about the window's middle
        let middle = pos2(600.0, 450.0);
        assert_eq!(ring_tapped(None, middle + vec2(0.0, -RING_FIRST)), Some(PanelTouch::Touch(0, 0.0)));
        // by a window's corner: moved in so it shows whole
        let reach = RING_FIRST + RING_STEP + RING_BRUSH / 2.0 + RING_MARGIN;
        let kept = pos2(reach, reach);
        assert_eq!(ring_tapped(Some((5.0, 5.0)), kept + vec2(0.0, -RING_FIRST)), Some(PanelTouch::Touch(0, 0.0)));
    }

    #[test]
    fn a_plugin_panel_bigger_or_smaller_takes_its_touches_where_they_show() {
        let row = |i: f32| move |r: Rect| pos2(r.left() + 60.0, r.top() + 60.0 + 22.0 + i * 45.0);
        for scale in [0.5, 1.5] {
            assert_eq!(panel_tapped_at(scale, row(1.0)), Some(PanelTouch::Touch(1, 0.0)), "{scale}");
            assert_eq!(panel_tapped_at(scale, row(3.0)), Some(PanelTouch::Touch(3, 1.0)), "{scale}");
            let done = |r: Rect| pos2(r.right() - 40.0, r.top() + 33.0);
            assert_eq!(panel_tapped_at(scale, done), Some(PanelTouch::Close), "{scale}");
        }
    }

    const SHADER: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> { return colour; }";
    const SHADER_SHA: &str = "55f0107972b862c96fe458e60620daf4d655f0d1dfb7704a6358a20e6a4c5891";

    /// A plugin's module, as small as one with a slider can be: every sample goes to the corner.
    const MODULE: &str = "0061736d01000000010c0260027d7d017e60027f7d0003030200010728021170726f63726166745f706f736974696f6e00001070726f63726166745f636f6e74726f6c00010a0902040042000b02000b";
    const MODULE_SHA: &str = "1cc0369933a504bea35bd0c6b656f6bb97c5fe6b183a1c03dfc341d50be7c2d9";

    /// A plugin file with code in it, as small as one can be.
    fn code_file() -> Vec<u8> {
        code_file_with(r#"[{"key":"cut","type":"slider","label":"Cut","least":0,"most":32,"step":1,"starts":0}]"#)
    }

    /// A plugin file of code with `controls`.
    fn code_file_with(controls: &str) -> Vec<u8> {
        code_file_at("1.0.0", controls)
    }

    /// [code_file_with]'s at `version`.
    fn code_file_at(version: &str, controls: &str) -> Vec<u8> {
        let module: Vec<u8> =
            (0..MODULE.len() / 2).map(|i| u8::from_str_radix(&MODULE[2 * i..2 * i + 2], 16).unwrap()).collect();
        let manifest = format!(
            r#"{{"schema":1,"id":"org.example.plugin","name":"A plugin","version":"{version}","holds":["hooks"],
            "publisher":{{"name":"Someone"}},"description":"Changes the app.","compat":{{"procraft":{{"interface":1}}}},
            "files":[{{"path":"plugin.wasm","sha256":"{MODULE_SHA}","size":{}}}],"permissions":[],"hooks":["position"],
            "controls":{controls}}}"#,
            module.len()
        );
        let mut zip = procraft_engine::zip::ZipWriter::new();
        zip.add("craft-extension.json", manifest.as_bytes());
        zip.add("plugin.wasm", &module);
        zip.finish()
    }

    /// A plugin file with a filter in it, as small as one can be.
    fn filter_file() -> Vec<u8> {
        let manifest = format!(
            r#"{{"schema":1,"id":"org.example.filter","name":"A filter","version":"1.0.0","holds":["filter"],
            "publisher":{{"name":"Someone"}},"description":"Changes a layer.","compat":{{"procraft":{{"interface":1}}}},
            "files":[{{"path":"filter.wgsl","sha256":"{SHADER_SHA}","size":{}}}],"permissions":[],"controls":[]}}"#,
            SHADER.len()
        );
        let mut zip = procraft_engine::zip::ZipWriter::new();
        zip.add("craft-extension.json", manifest.as_bytes());
        zip.add("filter.wgsl", SHADER.as_bytes());
        zip.finish()
    }

    fn body() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(ACTIONS_WIDTH, 1400.0))
    }

    /// Where the Plugins tab's list is drawn in the tests: as far down the body as a page's own
    /// list would be, so the cards' places below are counted from one top.
    fn plugin_list() -> Rect {
        Rect::from_min_max(
            pos2(body().left() + 12.0, body().top() + 12.0 + 44.0 + 8.0),
            pos2(body().right() - 12.0, body().bottom()),
        )
    }

    fn press(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// The Plugins tab's list, with no window.
    struct Page {
        ctx: egui::Context,
        look: Look,
        actions: Actions,
        prefs: Prefs,
        time: f64,
        /// The web pages opened, in their order.
        opened: Vec<String>,
    }

    impl Page {
        fn new() -> Page {
            let ctx = egui::Context::default();
            crate::look::install_fonts(&ctx);
            let (look, actions, prefs) = (Look::default(), Actions::default(), Prefs::default());
            let mut page = Page { ctx, look, actions, prefs, time: 0.0, opened: Vec::new() };
            page.frame(Vec::new());
            page.frame(Vec::new());
            page
        }

        /// A frame, and what it asked of the app.
        fn asked(&mut self, events: Vec<Event>) -> Option<Act> {
            self.run(events).0
        }

        /// A frame: what it asked of the app, and what it drew.
        fn run(&mut self, events: Vec<Event>) -> (Option<Act>, Vec<egui::epaint::ClippedShape>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Page { ctx, look, actions, prefs, .. } = self;
            let mut asked = None;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                if let Some(Tapped::Act(act)) = actions.plugins_list(ui, look, plugin_list(), prefs) {
                    asked = Some(act);
                }
                if actions.plugin_menu(&ui.ctx().clone(), look, prefs, &mut Vec::new()) {
                    asked = Some(Act::Prefs);
                }
                if actions.remove_question(&ui.ctx().clone(), look, prefs) {
                    asked = Some(Act::Prefs);
                }
            });
            output.textures_delta.clear();
            (asked, output.shapes)
        }

        /// A frame: whether it said a value changed.
        fn frame(&mut self, events: Vec<Event>) -> bool {
            self.asked(events) == Some(Act::Prefs)
        }

        /// A press and a lift at `at`: what they asked of the app.
        fn tap_asks(&mut self, at: Pos2) -> Option<Act> {
            self.frame(vec![Event::PointerMoved(at)]);
            let pressed = self.asked(vec![press(at, true)]);
            let lifted = self.asked(vec![press(at, false)]);
            let after = self.asked(Vec::new());
            let settled = pressed.or(lifted).or(after);
            self.frame(Vec::new());
            settled
        }

        fn tap(&mut self, at: Pos2) -> bool {
            self.tap_asks(at) == Some(Act::Prefs)
        }

        fn list(&self) -> Vec<PluginInfo> {
            self.prefs.plugins.plugins()
        }

        /// What `plugin`'s card has besides its own words, now.
        fn extra_of(&self, plugin: &PluginInfo) -> store_pages::CardExtra {
            self.actions.store.extra(plugin, self.prefs.plugins.restricted())
        }

        /// Each card's top and bottom on the page, below Restricted mode's card.
        fn cards(&self) -> Vec<(f32, f32)> {
            let painter = self.ctx.layer_painter(egui::LayerId::background());
            let width = ACTIONS_WIDTH - 24.0;
            let list = self.list();
            let mut top = body().top() + 12.0 + 44.0 + 8.0;
            let mut cards = vec![(0.0, 0.0); list.len()];
            // Restricted mode and the store's card, then the plugins
            let restricted = restricted_height(&painter, self.prefs.plugins.restricted(), width);
            top += restricted
                + GROUP_GAP
                + store_pages::browse_height(self.actions.store.update_all_shows(self.prefs.plugins.restricted()))
                + GROUP_GAP;
            if store_pages::plugin_search_shows(list.len(), &self.actions.store.installed_query) {
                top += store_pages::PLUGIN_SEARCH_HEIGHT;
            }
            let mut first = true;
            for (g, plugin) in list.iter().enumerate() {
                if !first {
                    top += GROUP_GAP;
                }
                first = false;
                cards[g] =
                    (top, top + plugin_height(&painter, plugin, width, &self.extra_of(plugin), &self.actions.folds));
                top = cards[g].1;
            }
            cards
        }

        /// The middle of a card's row, `up` rows from its last.
        fn on_row(&self, card: usize, up: f32) -> Pos2 {
            pos2(body().center().x, self.cards()[card].1 - ROW_HEIGHT / 2.0 - up * (ROW_HEIGHT + 1.0))
        }

        /// The middle of the words `label` on the question Remove asks, once it has come in full.
        fn on_question(&mut self, label: &str) -> Pos2 {
            assert!(self.actions.removing.is_open(), "no question");
            std::thread::sleep(std::time::Duration::from_millis(350));
            let shapes = self.run(Vec::new()).1;
            // (its button is right of the card's row of the same words)
            drawn_all(&shapes, label).into_iter().max_by(|a, b| a.x.total_cmp(&b.x)).expect(label)
        }

        /// Where card `card`'s trash, switch and gear are, with its settings folded.
        fn on_foot(&self, card: usize) -> [Pos2; 3] {
            let bottom = self.cards()[card].1;
            let row = Rect::from_min_max(
                pos2(body().left() + 12.0, bottom - FOOT_HEIGHT),
                pos2(body().right() - 12.0, bottom),
            );
            folds::foot_places(row).map(|r| r.center())
        }

        /// Card `card`'s trash tapped, and the question answered Remove.
        fn remove(&mut self, card: usize) {
            let at = self.on_foot(card)[0];
            assert!(!self.tap(at), "it asks first");
            let at = self.on_question("Remove");
            assert!(self.tap(at));
            assert!(!self.actions.removing.is_open());
        }

        /// A point on the first card's slider, `along` its way (0..1): the last thing unfolded.
        fn on_slider(&self, along: f32) -> Pos2 {
            let (left, right) = (body().left() + 12.0 + 16.0, body().right() - 12.0 - 16.0);
            let y = self.cards()[0].1 - SLIDE_HEIGHT / 2.0;
            pos2(left + along * (right - left), y)
        }

        /// The value of the first card's slider.
        fn slider_value(&self) -> f32 {
            match &self.list()[0].controls[0] {
                PluginControl::Slider { control } => control.value,
                other => panic!("{other:?}"),
            }
        }
    }

    /// The Plugins page with a plugin of one slider on, and where its files are.
    fn with_slider(name: &str) -> (Page, std::path::PathBuf) {
        let (mut page, dir) = with_store(name);
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        assert!(page.prefs.plugins.set_on("org.example.plugin".to_owned(), true));
        page.actions.folds.unfold("org.example.plugin");
        page.frame(Vec::new());
        page.frame(Vec::new());
        (page, dir)
    }

    /// Folded as the list opens: turning it on opens them and turning it off closes them, its gear opens
    /// and closes them on or off, and the panel closing folds them.
    #[test]
    fn a_plugin_s_settings_open_by_its_gear_and_go_with_its_switch() {
        let (mut page, dir) = with_store("folded");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        page.frame(Vec::new());
        let folded = page.cards()[0].1;
        let slider = "Cut";
        let shows = |page: &mut Page| drawn(&page.run(Vec::new()).1, slider).is_some();
        let [_, switch, gear] = page.on_foot(0);
        assert!(!shows(&mut page));
        let settle = |page: &mut Page| {
            for _ in 0..40 {
                page.frame(Vec::new());
            }
        };
        assert!(page.tap(switch));
        settle(&mut page);
        assert!(page.list()[0].on && shows(&mut page), "open as it is turned on");
        // its gear folds them, and unfolds them again: no setting changed by it
        assert!(!page.tap(gear));
        settle(&mut page);
        assert!(!shows(&mut page) && page.list()[0].on);
        assert!(!page.tap(gear));
        settle(&mut page);
        assert!(shows(&mut page));
        let open = page.cards()[0].1;
        assert_eq!(open, folded + 1.0 + SLIDE_HEIGHT);
        // turned off, they close
        assert!(page.tap(switch));
        settle(&mut page);
        assert!(!page.list()[0].on && !shows(&mut page) && page.cards()[0].1 == folded);
        // off, its gear unfolds them too, and they stay as it is turned on
        page.tap(gear);
        settle(&mut page);
        assert!(!page.list()[0].on && shows(&mut page));
        assert!(page.tap(switch));
        settle(&mut page);
        assert!(page.list()[0].on && shows(&mut page) && page.cards()[0].1 == open);
        page.actions.closed();
        assert!(!shows(&mut page), "folded as the panel opens again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Off, or kept off by Restricted mode, a plugin's slider is set on its card, there once it is on;
    /// what it does when tapped does nothing until then, in the same place.
    #[test]
    fn a_plugin_s_settings_are_set_while_it_is_off_but_its_actions_do_nothing() {
        let (mut page, dir) = with_slider("off");
        let plugins = Arc::clone(&page.prefs.plugins);
        assert!(plugins.set_on("org.example.plugin".to_owned(), false));
        page.frame(Vec::new());
        let at = page.on_slider(0.5);
        page.tap(at);
        let half = page.slider_value();
        plugins.set_restricted(true);
        page.frame(Vec::new());
        assert!(page.list()[0].held_back);
        let at = page.on_slider(0.9);
        page.tap(at);
        let set = page.slider_value();
        assert!(set > half, "{half} {set}");
        plugins.set_restricted(false);
        assert!(plugins.set_on("org.example.plugin".to_owned(), true));
        assert_eq!(page.slider_value(), set);
        // one with an action, last on its card
        let mut plugin = page.list()[0].clone();
        plugin.actions = vec![procraft_core::PluginAction {
            key: "org.example.plugin.go".to_owned(),
            label: "Go".to_owned(),
            place: procraft_core::PluginPlace::Card,
        }];
        let mut tapped = |plugin: &PluginInfo| {
            let Page { ctx, look, time, .. } = &mut page;
            let (mut folds, mut action, mut card) = (Folds::default(), None, Rect::NOTHING);
            folds.unfold(&plugin.id);
            let mut frame = |events: Vec<Event>| {
                *time += 1.0 / 60.0;
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 600.0))),
                    time: Some(*time),
                    events,
                    ..RawInput::default()
                };
                let mut output = ctx.clone().run_ui(raw, |ui| {
                    card = plugin_card(
                        ui,
                        look,
                        &mut folds,
                        plugin,
                        0,
                        &plugins,
                        &mut None,
                        &mut action,
                        &mut None,
                        &mut Asked::default(),
                        &mut None,
                        &mut None,
                        &Default::default(),
                    )
                    .2;
                });
                output.textures_delta.clear();
                card
            };
            frame(Vec::new());
            let card = frame(Vec::new());
            let at = pos2(card.center().x, card.bottom() - ROW_HEIGHT / 2.0);
            for events in [vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)], Vec::new()] {
                frame(events);
            }
            (action, card.height())
        };
        let (on, tall) = tapped(&plugin);
        assert_eq!(on.as_deref(), Some("org.example.plugin.go"));
        plugin.on = false;
        assert_eq!(tapped(&plugin), (None, tall));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_unfolds_smoothly() {
        let (mut page, dir) = with_store("unfolds");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        assert!(page.prefs.plugins.set_on("org.example.plugin".to_owned(), true));
        page.frame(Vec::new());
        let folded = page.cards()[0].1;
        let gear = page.on_foot(0)[2];
        page.tap(gear);
        let mut tall = Vec::new();
        for _ in 0..30 {
            page.frame(Vec::new());
            tall.push(page.cards()[0].1 - folded);
        }
        assert!(tall.windows(2).all(|w| w[0] <= w[1]), "{tall:?}");
        assert_eq!(tall.last(), Some(&(1.0 + SLIDE_HEIGHT)));
        if !crate::colour_drop::reduce_motion() {
            assert!(tall.iter().filter(|t| **t > 1.0 && **t < SLIDE_HEIGHT).count() >= 8, "{tall:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// No word buttons on a card: a trash, a switch and a gear, the gear only where there is something to
    /// unfold; the switch still while Restricted mode keeps the plugin off.
    #[test]
    fn a_card_s_foot_has_a_trash_a_switch_and_a_gear() {
        let (mut page, dir) = with_store("foot");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        let shapes = page.run(Vec::new()).1;
        for gone in ["Turn on", "Turn off", "Remove"] {
            assert!(drawn(&shapes, gone).is_none(), "{gone}");
        }
        let [trash, switch, gear] = page.on_foot(0);
        assert!(trash.x < switch.x && switch.x < gear.x && trash.y == gear.y);
        assert!(folds::has_settings(&page.list()[0]));
        page.prefs.plugins.set_restricted(true);
        page.frame(Vec::new());
        let held = page.list()[0].clone();
        assert!(held.held_back && !held.on, "{held:?}");
        let switch = page.on_foot(0)[1];
        assert!(!page.tap(switch));
        assert!(!page.list()[0].on);
        page.prefs.plugins.set_restricted(false);
        assert!(!page.list()[0].held_back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A long name, and why Restricted mode holds a plugin back, stay on the card, which is as tall as
    /// they need.
    #[test]
    fn the_words_on_a_card_stay_on_it() {
        let (mut page, dir) = with_store("words");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        let tall = |page: &Page| page.cards()[0].1 - page.cards()[0].0;
        let was = tall(&page);
        page.prefs.plugins.set_restricted(true);
        page.frame(Vec::new());
        let problem = page.list()[0].problem.clone().expect("held back");
        let shapes = page.run(Vec::new()).1;
        let words = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == problem => Some(Rect::from_min_size(t.pos, t.galley.size())),
            _ => None,
        });
        let words = words.expect("it says so");
        let list = plugin_list();
        assert!(words.left() >= list.left() && words.right() <= list.right() - PLUGIN_INSET + 0.5, "{words:?}");
        assert!(tall(&page) > was + 20.0, "the card has room for it");
        assert!(words.bottom() < page.on_foot(0)[0].y, "{words:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_s_slider_goes_in_as_it_lets_go() {
        let (mut page, dir) = with_slider("slider");
        let (end, start) = (page.on_slider(1.0), page.on_slider(0.5));
        page.frame(vec![Event::PointerMoved(end)]);
        page.frame(vec![press(end, true)]);
        page.frame(Vec::new());
        // held, the row follows and nothing else does
        assert_eq!(page.actions.plugin_moved.as_ref().map(|m| m.1), Some(32.0));
        assert_eq!(page.slider_value(), 0.0);
        page.frame(vec![Event::PointerMoved(start)]);
        page.frame(Vec::new());
        assert_eq!(page.actions.plugin_moved.as_ref().map(|m| m.1), Some(16.0));
        assert_eq!(page.slider_value(), 0.0);
        let lifted = page.frame(vec![press(start, false)]);
        let after = page.frame(Vec::new());
        assert!(lifted || after);
        assert_eq!(page.slider_value(), 16.0);
        assert!(page.actions.plugin_moved.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tap_along_a_plugin_s_slider_sets_it() {
        let (mut page, dir) = with_slider("slider-tap");
        let at = page.on_slider(0.25);
        assert!(page.tap(at));
        assert_eq!(page.slider_value(), 8.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_nothing_imported_the_plugins_tab_is_empty_and_offers_import_beside_the_title() {
        let mut page = Page::new();
        assert!(page.cards().is_empty());
        page.prefs.actions_tab = PLUGINS_TAB;
        let shapes = panel_shapes(&mut page);
        let import = drawn_all(&shapes, "Import");
        let title = drawn_all(&shapes, "Actions");
        assert_eq!((import.len(), title.len()), (1, 1), "Import once, beside the title");
        assert!((import[0].y - title[0].y).abs() < 4.0 && import[0].x > title[0].x + 200.0, "{import:?} {title:?}");
        assert_eq!(tap_panel(&mut page, import[0]), Some(Act::ImportPlugin));
        // on another tab, no Import
        page.prefs.actions_tab = 0;
        page.actions = Actions::default();
        let shapes = panel_shapes(&mut page);
        assert!(drawn(&shapes, "Add").is_some() && drawn(&shapes, "Import").is_none());
    }

    /// A frame of the whole panel, hung from a button near the window's top left (the window 1200
    /// by 1600): what it asked of the app, and what it drew.
    fn run_panel(page: &mut Page, events: Vec<Event>) -> (Option<Act>, Vec<egui::epaint::ClippedShape>) {
        page.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0))),
            time: Some(page.time),
            events,
            ..RawInput::default()
        };
        let Page { ctx, look, actions, prefs, .. } = page;
        let mut asked = None;
        let mut output = ctx.clone().run_ui(raw, |ui| {
            let button = Rect::from_min_size(pos2(120.0, 0.0), vec2(44.0, 44.0));
            asked = actions.show(ui.ctx(), look, button, &Showing::default(), prefs, &mut Vec::new()).1;
        });
        output.textures_delta.clear();
        (asked, output.shapes)
    }

    /// What the whole panel draws once it shows: egui lays a new area out unseen on its first frame,
    /// so a frame first.
    fn panel_shapes(page: &mut Page) -> Vec<egui::epaint::ClippedShape> {
        run_panel(page, Vec::new());
        run_panel(page, Vec::new()).1
    }

    /// A press and lift at `at` on the whole panel: what they asked of the app (a tab's change
    /// asks to keep the settings).
    fn tap_panel(page: &mut Page, at: Pos2) -> Option<Act> {
        run_panel(page, vec![Event::PointerMoved(at)]);
        let pressed = run_panel(page, vec![press(at, true)]).0;
        let lifted = run_panel(page, vec![press(at, false)]).0;
        pressed.or(lifted).or(run_panel(page, Vec::new()).0)
    }

    /// Frames of the whole panel until the rows of a tab just chosen have faded in (0.1 s out, 0.2
    /// in); what the last drew.
    fn panel_settled(page: &mut Page) -> Vec<egui::epaint::ClippedShape> {
        for _ in 0..3 {
            run_panel(page, Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        run_panel(page, Vec::new()).1
    }

    #[test]
    fn the_tab_row_has_plugins_after_help_across_the_panel_s_measured_width() {
        for tabs in [&TABS, &MODEL_TABS] {
            let names: Vec<&str> = tabs.iter().map(|(name, _)| *name).collect();
            assert_eq!(&names[4..], ["Prefs", "Help", "Plugins"]);
            let help = names.iter().position(|n| *n == "Help").unwrap();
            assert_eq!(PLUGINS_TAB, help + 1);
            assert_eq!(tabs[PLUGINS_TAB].1.name, "tabplugins");
        }
        let mut page = Page::new();
        let shapes = panel_shapes(&mut page);
        let at: Vec<Pos2> = TABS.iter().map(|(name, _)| drawn_all(&shapes, name)[0]).collect();
        // in a row, in order, evenly apart, all inside the panel's 390
        assert!(at.windows(2).all(|w| (w[0].y - w[1].y).abs() < 0.5 && w[0].x < w[1].x), "{at:?}");
        let pitch = TABS_WIDTH / 7.0;
        for w in at.windows(2) {
            assert!((w[1].x - w[0].x - pitch).abs() < 0.5, "{at:?}");
        }
        // the row where the six were: from 10 in to 6 short of the panel's right edge
        let left = drawn(&shapes, "Actions").expect("the title").x - 24.0;
        assert!((at[0].x - (left + TABS_LEFT + pitch / 2.0)).abs() < 0.5, "{at:?}");
        assert!((at[6].x + pitch / 2.0 - (left + TABS_LEFT + TABS_WIDTH)).abs() < 0.5, "{at:?}");
        assert!(left + TABS_LEFT + TABS_WIDTH <= left + ACTIONS_WIDTH - 6.0);
    }

    #[test]
    fn prefs_lists_no_plugins_row() {
        let prefs_rows = groups(4, &Showing::default(), &Prefs::default());
        let labels: Vec<&str> = prefs_rows
            .iter()
            .flatten()
            .filter_map(|row| match row {
                Row::Button(label, ..) | Row::Switch(label, ..) | Row::Slide(label, ..) => Some(*label),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Gesture controls") && !labels.contains(&"Plugins"), "{labels:?}");
        // drawn, Plugins is only the tab's name
        let mut page = Page::new();
        page.prefs.actions_tab = 4;
        let shapes = panel_shapes(&mut page);
        assert!(drawn(&shapes, "Gesture controls").is_some());
        assert_eq!(drawn_all(&shapes, "Plugins").len(), 1);
        // and the tab's groups are none: its list shows in their place
        assert!(groups(PLUGINS_TAB, &Showing::default(), &Prefs::default()).is_empty());
    }

    #[test]
    fn the_plugins_tab_opens_the_list() {
        let mut page = Page::new();
        let shapes = panel_shapes(&mut page);
        assert!(drawn(&shapes, "Browse plugins").is_none());
        let tab = drawn_all(&shapes, "Plugins")[0];
        assert_eq!(tap_panel(&mut page, tab), Some(Act::Prefs), "the tab is kept");
        assert_eq!(page.prefs.actions_tab, PLUGINS_TAB);
        let shapes = panel_settled(&mut page);
        let browse = drawn(&shapes, "Browse plugins").expect("the store's row");
        assert!(tab.y < browse.y);
        assert_eq!(page.actions.page, super::Page::Tabs, "no page over it: the tab's own");
    }

    /// Each shipped catalog's words for `sources` (crates/core/src/i18n), by its file's name.
    fn catalog_words(sources: &[&str]) -> Vec<(String, Vec<String>)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/core/src/i18n");
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            if path.extension().is_none_or(|e| e != "rs") || name == "brush_names" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let words = sources
                .iter()
                .map(|source| {
                    let key = format!("(\"{source}\", \"");
                    let at = text.find(&key).unwrap_or_else(|| panic!("{name} has no {source}")) + key.len();
                    text[at..].split('"').next().unwrap().to_owned()
                })
                .collect();
            out.push((name, words));
        }
        assert!(out.len() >= 27, "{} catalogs", out.len());
        out
    }

    /// Each tab's name in every shipped language is drawn in its tab: whole at 12, or smaller down
    /// to four fifths of that, or else cut short there (its whole name in a tip); never as tiny as
    /// it once was (5.75 points).
    #[test]
    fn every_tab_s_name_fits_its_tab_in_every_shipped_language() {
        use crate::look::{FIT_LEAST, fitted_size, text_width};
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let sources: Vec<&str> = TABS.iter().chain(MODEL_TABS.iter()).map(|(name, _)| *name).collect();
        let mut languages = catalog_words(&sources);
        languages.push(("english".to_owned(), sources.iter().map(|s| (*s).to_owned()).collect()));
        let room = tab_label_room(TABS.len());
        let (mut shrunk, mut cut) = (Vec::new(), Vec::new());
        for _ in 0..2 {
            shrunk.clear();
            cut.clear();
            let mut output = ctx.clone().run_ui(RawInput::default(), |ui| {
                for (language, words) in &languages {
                    for word in words {
                        match fitted_size(ui.painter(), word, TAB_LABEL_MOST, Weight::Medium, room) {
                            Some(size) => {
                                let width = text_width(ui.painter(), word, size, Weight::Medium);
                                assert!(width <= room + 0.01, "{language} {word}: {width} at {size} in {room}");
                                assert!(size >= TAB_LABEL_MOST * FIT_LEAST, "{language} {word}: {size}");
                                if size < TAB_LABEL_MOST {
                                    shrunk.push(format!("{language} {word} {size}"));
                                }
                            }
                            None => cut.push(format!("{language} {word}")),
                        }
                    }
                }
            });
            output.textures_delta.clear();
        }
        eprintln!("tab names drawn smaller to fit: {} {shrunk:?}; cut short: {} {cut:?}", shrunk.len(), cut.len());
        // (the measuring is real: long words need it; English fits whole at 12)
        assert!(!shrunk.is_empty());
        let english = ["Add", "Canvas", "Share", "Video", "Prefs", "Help", "Plugins"];
        let mut output = ctx.clone().run_ui(RawInput::default(), |ui| {
            for word in english {
                let size = fitted_size(ui.painter(), word, TAB_LABEL_MOST, Weight::Medium, room);
                assert_eq!(size, Some(TAB_LABEL_MOST), "{word}");
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn a_plugin_s_setting_named_at_every_step_is_picked_from_a_menu() {
        let (mut page, dir) = with_store("choice");
        let controls = r#"[{"key":"cut","type":"slider","label":"Cut","least":0,"most":2,"step":1,"starts":0,
            "names":["Mask","Whole","Cut"]}]"#;
        assert_eq!(page.prefs.plugins.install(code_file_with(controls)), None);
        assert!(page.prefs.plugins.set_on("org.example.plugin".to_owned(), true));
        page.actions.folds.unfold("org.example.plugin");
        page.frame(Vec::new());
        page.frame(Vec::new());
        // a row, not a slider: a click opens the menu and sets nothing
        let row = page.on_row(0, 0.0);
        assert!(!page.tap(row));
        assert!(page.actions.plugin_menu.is_open());
        assert_eq!(page.slider_value(), 0.0);
        // grown in full (it opens over a third of a second)
        std::thread::sleep(std::time::Duration::from_millis(350));
        page.frame(Vec::new());
        // the menu's third row: it hangs 8 above the row, 54 in from its right end
        let top = row.y - ROW_HEIGHT / 2.0 - 8.0;
        let third = pos2(body().right() - 12.0 - 54.0 + 127.0, top + 8.0 + 40.0 * 2.5);
        assert!(page.tap(third));
        assert_eq!(page.slider_value(), 2.0);
        assert!(!page.actions.plugin_menu.is_open());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A page on a folder of its own, for a test's files.
    fn with_store(name: &str) -> (Page, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("procraft-actions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_store(dir.to_string_lossy().into_owned());
        (page, dir)
    }

    #[test]
    fn an_imported_filter_starts_on_and_is_turned_off_and_removed_by_its_foot() {
        let (mut page, dir) = with_store("filter");
        assert_eq!(page.prefs.plugins.install(filter_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        assert_eq!(page.cards().len(), 1);
        assert!(page.list()[0].on);
        assert_eq!(page.prefs.plugins.filters().len(), 1);
        let at = page.on_foot(0)[1];
        assert!(page.tap(at));
        assert!(!page.list()[0].on);
        assert!(page.prefs.plugins.filters().is_empty(), "off, it isn't under Adjustments");
        page.remove(0);
        assert!(page.cards().is_empty());
        assert!(!dir.join("org.example.filter").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_imported_plugin_with_code_starts_off_and_is_turned_on_off_and_removed_by_its_foot() {
        let (mut page, dir) = with_store("plugin");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        assert_eq!(page.cards().len(), 1);
        assert!(!page.list()[0].on);
        let at = page.on_foot(0)[1];
        assert!(page.tap(at));
        assert!(page.list()[0].on);
        // on, its slider is folded away until its gear is tapped
        let at = page.on_foot(0)[1];
        assert!(page.tap(at));
        assert!(!page.list()[0].on);
        page.remove(0);
        assert!(page.cards().is_empty());
        assert!(!dir.join("org.example.plugin").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_app_comes_with_has_a_card_each_off_as_any_import_and_removed_stays_removed() {
        let (mut page, dir) = with_store("bundled");
        let store = dir.to_string_lossy().into_owned();
        page.prefs.plugins = Plugins::with_bundled(store.clone());
        page.frame(Vec::new());
        page.frame(Vec::new());
        let list = page.list();
        assert!(list.len() >= 8, "{list:?}");
        for plugin in &list {
            assert!(plugin.source == PluginSource::File && !plugin.on, "{plugin:?}");
        }
        // its switch turns it on, and off again
        let at = page.on_foot(0)[1];
        assert!(page.tap(at));
        assert!(page.list()[0].on);
        let at = page.on_foot(0)[1];
        assert!(page.tap(at));
        assert!(!page.list()[0].on);
        // its trash removes it, and it isn't added again on the next start
        page.remove(0);
        let gone = |plugins: &Plugins| plugins.plugins().iter().all(|p| p.id != list[0].id);
        assert!(gone(&page.prefs.plugins));
        let next = Plugins::with_bundled(store);
        assert!(gone(&next));
        assert_eq!(next.plugins().len(), list.len() - 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The middle of each place `words` were drawn among a frame's `shapes`.
    fn drawn_all(shapes: &[egui::epaint::ClippedShape], words: &str) -> Vec<Pos2> {
        fn find(shape: &egui::Shape, words: &str, found: &mut Vec<Pos2>) {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => found.push(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(all) => all.iter().for_each(|s| find(s, words, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        shapes.iter().for_each(|c| find(&c.shape, words, &mut found));
        found
    }

    #[test]
    fn finger_pressure_s_card_shows_its_sliders_once_it_is_on() {
        const ID: &str = "io.github.artcraftandroid.brush-extras";
        let dir = std::env::temp_dir().join(format!("procraft-actions-finger-pressure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
        assert!(page.list().iter().any(|p| p.id == ID && !p.on), "it comes with the app, off");
        let shapes = page.run(Vec::new()).1;
        assert!(drawn(&shapes, "Brush extras").is_some());
        assert!(drawn(&shapes, "Finger pressure").is_none(), "folded, its features don't show");
        assert!(page.prefs.plugins.set_on(ID.to_owned(), true));
        page.frame(Vec::new());
        assert!(drawn(&page.run(Vec::new()).1, "Finger pressure").is_none(), "still folded as it is turned on");
        page.actions.folds.unfold(ID);
        page.frame(Vec::new());
        // on: a heading for each feature, Finger pressure's sliders once it is on
        let shapes = page.run(Vec::new()).1;
        assert!(drawn(&shapes, "Finger pressure").is_some() && drawn(&shapes, "Touch position offset").is_some());
        assert!(drawn(&shapes, "Speed influence").is_none(), "its feature off, its sliders don't show");
        assert!(page.prefs.plugins.set_switch(format!("{ID}.finger_pressure"), true));
        page.frame(Vec::new());
        let shapes = page.run(Vec::new()).1;
        let rows = [
            ("Speed influence", "70%"),
            ("Start taper", "20 pt"),
            ("End taper", "40 pt"),
            ("Least pressure", "10%"),
            ("Most pressure", "100%"),
        ];
        let mut tops = Vec::new();
        for (label, value) in rows {
            let (Some(at), Some(shown)) = (drawn(&shapes, label), drawn(&shapes, value)) else {
                panic!("{label} {value}")
            };
            tops.push(at.y);
            assert!(shown.x > at.x, "{value} right of {label}");
        }
        assert!(tops.windows(2).all(|w| w[0] < w[1]), "in the manifest's order: {tops:?}");
        // a taper at its least reads Off
        assert!(page.prefs.plugins.set_slider(format!("{ID}.start"), 0.0).is_some());
        page.frame(Vec::new());
        assert!(drawn(&page.run(Vec::new()).1, "Off").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Finger pressure's card, on, drawn on a headless GPU as the window draws the interface, at 2
    /// pixels a point, into `PROCRAFT_DUMP/finger-pressure-card.png` (no window opens):
    /// `PROCRAFT_DUMP=dir cargo test -p procraft-desktop dump_finger_pressure_card -- --ignored`
    #[test]
    #[ignore]
    fn dump_finger_pressure_card() {
        use procraft_gpu::wgpu;
        const ID: &str = "io.github.artcraftandroid.brush-extras";
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let dir = std::env::temp_dir().join(format!("procraft-actions-finger-dump-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
        // its card alone, on
        for other in page.list().into_iter().filter(|p| p.id != ID) {
            assert!(page.prefs.plugins.remove(other.id).is_some());
        }
        assert!(page.prefs.plugins.set_on(ID.to_owned(), true));
        page.actions.folds.unfold(ID);
        assert!(page.prefs.plugins.set_switch(format!("{ID}.finger_pressure"), true));
        page.frame(Vec::new());
        page.frame(Vec::new());
        let (_, bottom) = page.cards()[0];
        // drawn afresh at 2 pixels a point, keeping every texture the frames make (its fonts')
        let scale = 2.0;
        page.ctx = egui::Context::default();
        crate::look::install_fonts(&page.ctx);
        page.ctx.set_pixels_per_point(scale);
        let mut textures = Vec::new();
        let mut shapes = Vec::new();
        for _ in 0..4 {
            page.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0))),
                time: Some(page.time),
                ..RawInput::default()
            };
            let Page { ctx, look, actions, prefs, .. } = &mut page;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let _ = actions.plugins_list(ui, look, plugin_list(), prefs);
            });
            textures.extend(std::mem::take(&mut output.textures_delta.set));
            shapes = output.shapes;
        }
        let ctx = page.ctx.clone();
        assert_eq!(ctx.pixels_per_point(), scale);
        let size = [(1200.0 * scale) as u32, (1600.0 * scale) as u32];
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("card"),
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
        for (id, deltas) in &textures {
            for delta in deltas {
                renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let jobs = ctx.tessellate(shapes, scale);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale };
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("card") });
        let uploads = renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("card"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
        let pixels = procraft_gpu::read_texture(&gpu, &target, size[0], size[1]).unwrap();
        let picture = image::RgbaImage::from_raw(size[0], size[1], pixels).unwrap();
        // the page from its top to under the card
        let (x, y) = (((body().left() - 8.0) * scale) as u32, ((body().top() - 8.0) * scale) as u32);
        let (w, h) = (((ACTIONS_WIDTH + 16.0) * scale) as u32, ((bottom - body().top() + 24.0) * scale) as u32);
        let card = image::imageops::crop_imm(&picture, x, y, w, h).to_image();
        let path = std::path::Path::new(&out).join("finger-pressure-card.png");
        card.save(&path).unwrap();
        println!("{}", path.display());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_asks_first_with_the_plugin_s_name_and_cancel_keeps_it() {
        let (mut page, dir) = with_store("remove-asks");
        assert_eq!(page.prefs.plugins.install(filter_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        let at = page.on_foot(0)[0];
        assert!(!page.tap(at));
        assert_eq!(page.cards().len(), 1, "nothing goes before it is answered");
        assert!(page.actions.modal(), "a press elsewhere only answers it");
        let asked = page.actions.removing.asking().cloned().unwrap();
        assert_eq!(asked.title, "Remove this plugin?");
        assert!(asked.message.contains("\u{201c}A filter\u{201d}"), "{}", asked.message);
        assert_eq!(asked.action, "Remove");
        assert!(asked.destructive);
        // Cancel keeps it, and the next Remove asks again
        let cancel = page.on_question("Cancel");
        assert!(!page.tap(cancel));
        assert!(!page.actions.removing.is_open());
        assert_eq!(page.cards().len(), 1);
        assert!(dir.join("org.example.filter").exists());
        page.remove(0);
        assert!(page.cards().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_card_held_by_its_name_and_dragged_onto_another_takes_its_place_for_good() {
        let (mut page, dir) = with_store("reorder");
        assert_eq!(page.prefs.plugins.install(filter_file()), None);
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        page.frame(Vec::new());
        page.frame(Vec::new());
        let ids = |page: &Page| page.list().into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(&page), ["org.example.filter", "org.example.plugin"]);
        // on a card's name and words
        let head = |page: &Page, card: usize| pos2(body().center().x, page.cards()[card].0 + 30.0);
        let (from, onto) = (head(&page, 1), head(&page, 0));
        // moved at once, it is no hold: nothing lifts, nothing moves
        page.frame(vec![Event::PointerMoved(from)]);
        page.frame(vec![press(from, true)]);
        for i in 1..=6 {
            page.frame(vec![Event::PointerMoved(from + (onto - from) * (i as f32 / 6.0))]);
        }
        page.frame(vec![press(onto, false)]);
        page.frame(Vec::new());
        assert_eq!(ids(&page), ["org.example.filter", "org.example.plugin"]);
        // held still, it lifts; dragged onto the first and let go there, it takes its place
        page.frame(vec![Event::PointerMoved(from)]);
        page.frame(vec![press(from, true)]);
        std::thread::sleep(crate::library::HOLD + std::time::Duration::from_millis(50));
        page.frame(Vec::new());
        assert!(page.actions.card_press.as_ref().is_some_and(|p| p.lifted && p.card == 1));
        for i in 1..=6 {
            page.frame(vec![Event::PointerMoved(from + (onto - from) * (i as f32 / 6.0))]);
        }
        page.frame(vec![press(onto, false)]);
        page.frame(Vec::new());
        assert!(page.actions.card_press.is_none());
        assert_eq!(ids(&page), ["org.example.plugin", "org.example.filter"]);
        // and so it is on the next start
        let next = Plugins::with_store(dir.to_string_lossy().into_owned());
        let again: Vec<String> = next.plugins().into_iter().map(|p| p.id).collect();
        assert_eq!(again, ["org.example.plugin", "org.example.filter"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where `words` were drawn among a frame's `shapes` (their top left), if they were.
    fn drawn(shapes: &[egui::epaint::ClippedShape], words: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos),
                egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| find(&c.shape, words))
    }

    #[test]
    fn the_plugins_page_scrolls_with_a_pen_dragged_up_it_as_a_touch_or_as_the_mouse_pointer() {
        // How far a 200 point drag on the first card takes the second card's name, with or
        // without the input layer first marking the device as a touch screen.
        let scrolled = |touches: bool, told: bool| {
            let (mut page, dir) = with_store(&format!("scroll-{touches}-{told}"));
            page.prefs.plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
            page.frame(Vec::new());
            page.frame(Vec::new());
            assert!(page.cards().last().is_some_and(|c| c.1 > body().bottom()), "the cards fit the page");
            if told {
                let mut raw = RawInput::default();
                crate::input::PenTouchScreen::default().tell(&mut raw, true);
                page.frame(raw.events);
            }
            let name = page.list()[1].name.clone();
            let before = drawn(&page.run(Vec::new()).1, &name).unwrap();
            // on the first card's words, under its name
            let from = pos2(body().center().x, page.cards()[0].0 + 40.0);
            let mut last = Vec::new();
            for events in crate::input::pen_drag(from, vec2(0.0, -200.0), touches) {
                last = page.run(events).1;
            }
            let _ = std::fs::remove_dir_all(&dir);
            before.y - drawn(&last, &name).unwrap().y
        };
        // the system's pen, which has touched before: its touches drag the list
        let by_touch = scrolled(true, true);
        assert!(by_touch > 150.0, "{by_touch}");
        let by_mouse = scrolled(false, false);
        assert!(by_mouse > 150.0, "mouse drag only moved the list {by_mouse} points");
        let by_pointer = scrolled(false, true);
        assert!(by_pointer > 150.0, "{by_pointer}");
    }

    /// A card for a plugin the app has no code for: it shows, and a tap on it changes nothing.
    #[test]
    fn a_plugin_nothing_answers_to_draws_and_does_nothing() {
        let stranger = PluginInfo {
            features: Vec::new(),
            top: Vec::new(),
            api: 0,
            held_back: false,
            brush_controls: Vec::new(),
            actions: Vec::new(),
            kinds: Vec::new(),
            layer_kinds: Vec::new(),
            permissions: Vec::new(),
            id: "someone.stranger".to_owned(),
            name: "Stranger".to_owned(),
            description: "No code answers to it.".to_owned(),
            source: PluginSource::File,
            holds: vec![procraft_core::PluginPart::Hooks],
            version: "1.0.0".to_owned(),
            publisher: "Someone".to_owned(),
            experimental: false,
            on: true,
            on_key: "someone.stranger.on".to_owned(),
            problem: None,
            controls: vec![
                PluginControl::Switch {
                    control: PluginSwitch {
                        key: "someone.stranger.switch".to_owned(),
                        label: "On".to_owned(),
                        on: false,
                        starts: false,
                    },
                },
                PluginControl::Slider {
                    control: PluginSlider {
                        key: "someone.stranger.slider".to_owned(),
                        label: "Amount".to_owned(),
                        least: 0.0,
                        most: 10.0,
                        step: 0.5,
                        value: 2.0,
                        starts: 2.0,
                        shown_times: 1.0,
                        unit: " px".to_owned(),
                        at_least: None,
                        names: Vec::new(),
                        live: false,
                        lifts: false,
                        resets_to: None,
                    },
                },
            ],
        };
        let (ctx, plugins) = (egui::Context::default(), Plugins::new());
        crate::look::install_fonts(&ctx);
        let (mut look, mut folds) = (Look::default(), Folds::default());
        folds.unfold(&stranger.id);
        let before = plugins.plugins();
        let mut time = 0.0;
        let mut moved = None;
        let mut frame = |events: Vec<Event>, moved: &mut Option<(String, f32)>| {
            time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                assert!(
                    !plugin_card(
                        ui,
                        &mut look,
                        &mut folds,
                        &stranger,
                        0,
                        &plugins,
                        moved,
                        &mut None,
                        &mut None,
                        &mut Asked::default(),
                        &mut None,
                        &mut None,
                        &Default::default()
                    )
                    .0
                );
            });
            output.textures_delta.clear();
        };
        frame(Vec::new(), &mut moved);
        // its switch's row, then its slider's: the first has nothing to set, the second is held
        for at in [pos2(200.0, 92.0 + FOOT_HEIGHT), pos2(200.0, 140.0 + FOOT_HEIGHT)] {
            frame(vec![Event::PointerMoved(at)], &mut moved);
            frame(vec![press(at, true)], &mut moved);
            frame(vec![press(at, false)], &mut moved);
            frame(Vec::new(), &mut moved);
        }
        assert_eq!(moved.map(|m| m.0), Some("someone.stranger.slider".to_owned()));
        assert_eq!(plugins.plugins(), before);
    }

    /// The window the store's tests draw in.
    const STORE_SCREEN: egui::Vec2 = vec2(1200.0, 1600.0);

    /// A frame of the Plugins tab's list with the store's window over it while it is open: what it asked
    /// of the app, and what it drew (of the window alone while it is open).
    fn run_shown(page: &mut Page, events: Vec<Event>) -> (Option<Act>, Vec<egui::epaint::ClippedShape>) {
        run_sized(page, STORE_SCREEN, events)
    }

    fn run_sized(
        page: &mut Page,
        screen: egui::Vec2,
        events: Vec<Event>,
    ) -> (Option<Act>, Vec<egui::epaint::ClippedShape>) {
        page.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(page.time),
            events,
            ..RawInput::default()
        };
        let Page { ctx, look, actions, prefs, .. } = page;
        let mut asked = None;
        let mut output = ctx.clone().run_ui(raw, |ui| {
            let plugins = Arc::clone(&prefs.plugins);
            actions.store.poll();
            if !actions.store.window_open()
                && let Some(Tapped::Act(act)) = actions.plugins_list(ui, look, plugin_list(), prefs)
            {
                asked = Some(act);
            }
            actions.store_window(&ui.ctx().clone(), look, &plugins, false, &mut Vec::new());
            if actions.remove_question(&ui.ctx().clone(), look, prefs) {
                asked = Some(Act::Prefs);
            }
        });
        output.textures_delta.clear();
        page.opened.extend(output.platform_output.commands.iter().filter_map(|c| match c {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        }));
        (asked, output.shapes)
    }

    /// A tap at `at` on the page shown now.
    fn tap_shown(page: &mut Page, at: Pos2) -> Option<Act> {
        run_shown(page, vec![Event::PointerMoved(at)]);
        let pressed = run_shown(page, vec![press(at, true)]).0;
        let lifted = run_shown(page, vec![press(at, false)]).0;
        pressed.or(lifted).or(run_shown(page, Vec::new()).0)
    }

    /// Escape pressed over what shows now.
    fn escape_shown(page: &mut Page) {
        let key = Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        run_shown(page, vec![key]);
        run_shown(page, Vec::new());
    }

    /// Frames until `ok` (the store's threads come back), up to two minutes (a PC busy with builds
    /// can take long to start curl); what the last drew.
    fn frames_until(page: &mut Page, what: &str, ok: impl Fn(&Page) -> bool) -> Vec<egui::epaint::ClippedShape> {
        let started = Instant::now();
        loop {
            let shapes = run_shown(page, Vec::new()).1;
            if ok(page) {
                return shapes;
            }
            let state = (
                page.actions.store.reading,
                page.actions.store.fetching,
                page.actions.store.list.as_ref().map(|l| l.cards.len()),
            );
            assert!(
                started.elapsed().as_secs() < 120,
                "waited too long for: {what} (reading, fetching, cards: {state:?})"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// A picture as a plugin's README shows one: a canvas with a few strokes, 1600 by 1000.
    fn shot(tint: [u8; 3]) -> Vec<u8> {
        let mut picture = image::RgbImage::from_pixel(1600, 1000, image::Rgb([44, 44, 46]));
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            let (fx, fy) = (f64::from(x), f64::from(y));
            if (160..1440).contains(&x) && (120..880).contains(&y) {
                let wave = 500.0 + 200.0 * (fx / 160.0).sin();
                let near = (fy - wave).abs() < 46.0 || (fy - wave * 0.6).abs() < 18.0;
                *pixel = image::Rgb(if near { tint } else { [250, 250, 248] });
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// The plugin store's list, served on this computer: one listed plugin, `code_file()` as
    /// `example/plugin`'s newest release, with its README and a picture.
    fn store_served(dir: &std::path::Path) -> procraft_core::RegistrySources {
        let file = code_file();
        let base = crate::store_net::fixture::serve_paths(vec![
            (
                "/plugins.json".to_owned(),
                br#"{"schema": 1, "plugins": [{"id": "org.example.plugin", "name": "A plugin", "author": "Someone",
                    "description": "Changes the app.", "repo": "example/plugin", "apps": ["procraft"]}]}"#
                    .to_vec(),
            ),
            (
                "/stats.json".to_owned(),
                br#"{"plugins": {"org.example.plugin": {"downloads": 4321, "updated": "2026-12-01T10:00:00Z"}}}"#
                    .to_vec(),
            ),
            (
                "/raw/example/plugin/HEAD/README.md".to_owned(),
                b"# A plugin\n\nIt **changes** the app.\n\nSee [the guide](https://example.com/guide) or [run it](javascript:alert(1))\n\n\
                    ![The strokes](shots/1.png)\n![gone](shots/gone.png)\n\n\
                    ![away](https://example.com/a.png)\n\n- one\n- two"
                    .to_vec(),
            ),
            ("/raw/example/plugin/HEAD/shots/1.png".to_owned(), shot([10, 132, 255])),
            ("/file/plugin.craft-plugin".to_owned(), file.clone()),
        ]);
        let release = format!(
            r#"{{"tag_name": "v1.0.0", "published_at": "2026-12-01T10:00:00Z", "body": "First.", "assets": [{{"name": "plugin.craft-plugin",
            "browser_download_url": "{base}/file/plugin.craft-plugin", "size": {}}}]}}"#,
            file.len()
        );
        crate::store_net::fixture::add_path(&base, "/api/repos/example/plugin/releases/latest", release.into_bytes());
        let _ = dir;
        procraft_core::RegistrySources {
            repo: "example/list".to_owned(),
            web: base.clone(),
            list: format!("{base}/plugins.json"),
            stats: format!("{base}/stats.json"),
            api: format!("{base}/api"),
            raw: format!("{base}/raw"),
            hosts: vec!["127.0.0.1".to_owned()],
        }
    }

    /// The Plugins tab with the store reading from this computer, its files in a folder of their own.
    fn with_served_store(name: &str) -> (Page, std::path::PathBuf) {
        let (mut page, dir) = with_store(name);
        page.actions.store.folder = Some(dir.join("plugin-store"));
        page.actions.store.sources = Some(store_served(&dir));
        page.actions.page = super::Page::Tabs;
        (page, dir)
    }

    #[test]
    fn the_plugins_page_has_restricted_mode_and_the_store_then_the_installed_plugins() {
        let (mut page, dir) = with_store("sections");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        let shapes = run_shown(&mut page, Vec::new()).1;
        let restricted = drawn(&shapes, "Restricted mode").expect("its card");
        let browse = drawn(&shapes, "Browse plugins").expect("the store's row");
        let card = drawn(&shapes, "A plugin").expect("its card");
        assert!(restricted.y < browse.y && browse.y < card.y);
        assert!(drawn(&shapes, "Check for updates").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_s_card_has_version_author_update_row_and_search_and_restricted_mode_takes_update_all_away() {
        let (mut page, dir) = with_store("update-card");
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        // one plugin: no search yet
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Version 1.0.0 \u{b7} By Someone").is_some());
        assert!(drawn(&shapes, "Search installed plugins").is_none());
        assert_eq!(page.prefs.plugins.install(filter_file()), None);
        page.prefs.plugins.set_restricted(false);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Search installed plugins").is_some());
        assert!(drawn(&shapes, "Update").is_none() && drawn(&shapes, "Update all").is_none());
        // an update known: its row, and Update all under Check for updates
        page.actions.store.update_ids = vec!["org.example.plugin".to_owned()];
        let shapes = run_shown(&mut page, Vec::new()).1;
        let (check, all) = (drawn(&shapes, "Check for updates").unwrap(), drawn(&shapes, "Update all").unwrap());
        assert!(check.y < all.y, "{check:?} {all:?}");
        let (card, row) = (drawn(&shapes, "A plugin").unwrap(), drawn(&shapes, "Update").unwrap());
        assert!(card.y < row.y);
        // not while Restricted mode is on
        page.prefs.plugins.set_restricted(true);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Update").is_none() && drawn(&shapes, "Update all").is_none());
        page.prefs.plugins.set_restricted(false);
        // taken off the plugin list: said on its card, which stays
        page.actions.store.notes.insert("org.example.plugin".to_owned(), "Gone.".to_owned());
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Gone.").is_some());
        // the search keeps the plugins with each word in the name or the description
        page.actions.store.installed_query = "LAYER".to_owned();
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "A filter").is_some());
        assert!(drawn(&shapes, "A plugin").is_none() && drawn(&shapes, "Gone.").is_none());
        page.actions.store.installed_query = "layer zebra".to_owned();
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "A filter").is_none() && drawn(&shapes, "A plugin").is_none());
        assert!(drawn(&shapes, "Browse plugins").is_some(), "the store's card stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_all_installs_the_update_a_server_has_on_a_thread_and_says_so() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_served_store("update-all");
        let controls = r#"[{"key":"cut","type":"slider","label":"Cut","least":0,"most":32,"step":1,"starts":0}]"#;
        assert_eq!(page.prefs.plugins.install(code_file_at("0.9.0", controls)), None);
        page.prefs.plugins.set_restricted(false);
        let (ctx, plugins) = (page.ctx.clone(), Arc::clone(&page.prefs.plugins));
        page.actions.store.check_updates(&ctx, &plugins);
        frames_until(&mut page, "the check", |p| !p.actions.store.reading);
        assert_eq!(page.actions.store.update_ids, ["org.example.plugin"]);
        assert_eq!(page.actions.store.take_told().as_deref(), Some("1 plugin has an update."));
        // the Plugins page's Update all, tapped
        let shapes = run_shown(&mut page, Vec::new()).1;
        let all = drawn(&shapes, "Update all").expect("under Check for updates");
        tap_shown(&mut page, all + vec2(20.0, 10.0));
        frames_until(&mut page, "the update", |p| !p.actions.store.updating);
        assert_eq!(page.actions.store.take_told().as_deref(), Some("1 plugin updated."));
        assert!(page.actions.store.take_kept());
        assert!(page.actions.store.update_ids.is_empty());
        let now = page.list().into_iter().find(|p| p.id == "org.example.plugin").unwrap();
        assert_eq!(now.version, "1.0.0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn broken_json_turns_off_a_plugin_at_the_start_from_the_copy_kept_and_says_so_once() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_served_store("broken");
        let sources = page.actions.store.sources.clone().unwrap();
        let broken = br#"{"schema": 1, "broken": [{"id": "org.example.plugin", "versions": ["1.0.0"],
            "date": "2026-12-02", "reason": "Loses work."}]}"#;
        crate::store_net::fixture::add_path(&sources.web, "/raw/example/list/main/broken.json", broken.to_vec());
        // the list read first, the plugin not installed yet: the file is kept, nothing is turned off
        let (ctx, plugins) = (page.ctx.clone(), Arc::clone(&page.prefs.plugins));
        page.actions.store.refresh(&ctx, &plugins, true);
        frames_until(&mut page, "the list", |p| !p.actions.store.reading);
        assert_eq!(page.actions.store.take_told(), None);
        assert!(!page.actions.store.take_kept());
        assert_eq!(plugins.install(code_file()), None);
        plugins.set_restricted(false);
        assert!(plugins.set_on("org.example.plugin".to_owned(), true));
        // the next start: no network asked, the copy kept says so
        let mut start = super::StoreUi::default();
        start.folder = page.actions.store.folder.clone();
        start.sources = Some(procraft_core::RegistrySources { web: "http://127.0.0.1:9".to_owned(), ..sources });
        assert!(start.start(&plugins));
        assert_eq!(start.take_told().as_deref(), Some("A plugin 1.0.0 was turned off: Loses work."));
        let off = page.list().into_iter().find(|p| p.id == "org.example.plugin").unwrap();
        assert!(!off.on);
        assert!(!start.start(&plugins) && start.take_told().is_none());
        // done only once the settings were kept: until then the next start turns it off again
        let applied = start.folder.clone().unwrap().join("broken-applied.json");
        assert!(!applied.exists());
        start.off_kept();
        assert!(applied.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_of_the_app_s_is_in_the_one_list_and_once_removed_installs_from_browse_offline() {
        let dir = std::env::temp_dir().join(format!("procraft-actions-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_bundled(dir.join("plugins").to_string_lossy().into_owned());
        page.actions.store.folder = Some(dir.join("plugin-store"));
        page.actions.store.sources = Some(crate::store_net::fixture::nowhere());
        // one from elsewhere with them: one list, in the order they are kept in, under its search
        assert_eq!(page.prefs.plugins.install(code_file()), None);
        let last = page.list().len() - 1;
        assert_eq!(page.list()[last].name, "A plugin");
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert_eq!(drawn_all(&shapes, "Search installed plugins").len(), 1);
        for gone in ["Installed plugins", "Core plugins", "Community plugins", "Removed core plugins", "Restore"] {
            assert!(drawn(&shapes, gone).is_none(), "{gone}");
        }
        let first = page.list()[0].clone();
        assert!(drawn(&shapes, &first.name).unwrap().y > drawn(&shapes, "Search installed plugins").unwrap().y);
        // removed: nowhere on the page, there in Browse though the list can't be read
        assert!(page.prefs.plugins.remove(first.id.clone()).is_some());
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Restore").is_none());
        page.actions.store.open_window(&Arc::clone(&page.prefs.plugins));
        frames_until(&mut page, "the list", |p| p.actions.store.list.as_ref().is_some_and(|l| l.note.is_some()));
        let card = |p: &Page| p.actions.store.list.as_ref()?.cards.iter().find(|c| c.id == first.id).cloned();
        assert_eq!(card(&page).expect("its card").installed, None);
        // Show: its choices under its row; only those not installed: this one alone
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Show installed only").is_none());
        assert!(drawn(&shapes, "All").is_some());
        let show = drawn(&shapes, "Show").expect("the Show row");
        tap_shown(&mut page, show);
        let shapes = run_shown(&mut page, Vec::new()).1;
        let rest = drawn(&shapes, "Not installed").expect("its choices");
        tap_shown(&mut page, rest);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(
            drawn(&shapes, "Not installed").is_some()
                && drawn(&shapes, "All").is_none()
                && drawn(&shapes, "Showing 1 plugin").is_some()
        );
        // no count where nobody counted
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "0").is_none());
        // its page: Install, and no repository or address to copy
        let (ctx, plugins) = (page.ctx.clone(), Arc::clone(&page.prefs.plugins));
        page.actions.store.open_page(&ctx, &plugins, first.id.clone());
        let shapes = frames_until(&mut page, "the page", |p| p.actions.store.page.is_some());
        assert!(drawn(&shapes, "Copy link").is_none() && drawn(&shapes, "0").is_none());
        // no README in its file: no line across with nothing under it; a file with one: both
        let rule = |shapes: &[egui::epaint::ClippedShape]| {
            shapes.iter().any(|s| match &s.shape {
                egui::Shape::Rect(r) => r.fill == store_pages::readme_rule() && r.rect.height() == 1.0,
                _ => false,
            })
        };
        assert!(!rule(&shapes));
        page.actions.store.open_page(&ctx, &plugins, "io.github.artcraftandroid.ibis-brushes".to_owned());
        let other = run_shown(&mut page, Vec::new()).1;
        assert!(!page.actions.store.page.as_ref().unwrap().readme.is_empty() && rule(&other));
        page.actions.store.open_page(&ctx, &plugins, first.id.clone());
        run_shown(&mut page, Vec::new());
        let install = drawn(&shapes, "Install").expect("Install");
        tap_shown(&mut page, install);
        frames_until(&mut page, "the app's own file", |p| !p.actions.store.fetching);
        assert!(page.actions.store.take_offer().is_some(), "asked on the import screen first");
        assert_eq!(page.actions.store.accept(&plugins), None);
        assert!(page.list().iter().any(|p| p.id == first.id && !p.on), "here again, off");
        // back on the list, it is gone from those not installed; in from the Plugins page, all show
        assert!(page.actions.store.window_open(), "the window is there after it");
        escape_shown(&mut page);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "All of these plugins are installed already.").is_some());
        escape_shown(&mut page);
        let shapes = run_shown(&mut page, Vec::new()).1;
        let browse = drawn(&shapes, "Browse plugins").unwrap();
        tap_shown(&mut page, browse);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "All").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Installed" beside a plugin's name reads on its tint, on a page and on a card, in both looks.
    #[test]
    fn installed_in_the_store_reads_on_its_ground_dark_and_light() {
        use super::store_pages::{FLAIR, FLAIR_GROUND, WINDOW_FILL};
        let part = |c: u32, shift: u32| ((c >> shift) & 0xFF) as f32 / 255.0;
        let rgb = |c: u32| [16, 8, 0].map(|shift| part(c, shift));
        let over = |c: [f32; 3], alpha: f32, under: [f32; 3]| [0, 1, 2].map(|i| under[i] + (c[i] - under[i]) * alpha);
        let luminance = |c: [f32; 3]| {
            let [r, g, b] = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        // (a card's fill in the light interface is a tint of black, 20 of 255)
        for (ink, faint, window, card) in [
            (FLAIR.0, super::TAB_IDLE.0, WINDOW_FILL.0, super::ACTIONS_GROUP.0),
            (FLAIR.1, super::TAB_IDLE.1, WINDOW_FILL.1, 0x1400_0000),
        ] {
            for under in [rgb(window), over(rgb(card), part(card, 24), rgb(window))] {
                let ground = luminance(over(rgb(faint), FLAIR_GROUND, under));
                let ink = luminance(rgb(ink));
                let contrast = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
                assert!(contrast >= 4.5, "{contrast}");
            }
        }
    }

    #[test]
    fn an_update_waiting_has_update_first_and_what_s_new_over_the_readme() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_served_store("update-page");
        assert_eq!(page.prefs.plugins.install(code_file_at("0.9.0", "[]")), None);
        page.prefs.plugins.set_restricted(false);
        let (ctx, plugins) = (page.ctx.clone(), Arc::clone(&page.prefs.plugins));
        page.actions.store.refresh(&ctx, &plugins, true);
        frames_until(&mut page, "the list", |p| !p.actions.store.reading);
        page.actions.store.open_window(&plugins);
        page.actions.store.open_page(&ctx, &plugins, "org.example.plugin".to_owned());
        frames_until(&mut page, "its page", |p| {
            p.actions.store.page.as_ref().is_some_and(|p| !p.notes.is_empty() && !p.readme.is_empty())
        });
        let shapes = run_shown(&mut page, Vec::new()).1;
        // (the last drawn: its card in the list has a badge of the same word)
        let at = |words: &str| drawn_all(&shapes, words).pop().unwrap_or_else(|| panic!("no {words}"));
        assert!(at("Update").x < at("Remove").x && at("Remove").x < at("Copy link").x);
        assert!((at("Update").y - at("Remove").y).abs() < 0.5 && (at("Remove").y - at("Copy link").y).abs() < 0.5);
        assert!(at("Copy link").y < at("What's new").y && at("What's new").y < at("First.").y);
        assert!(at("First.").y < at("It changes the app.").y && drawn(&shapes, "Install").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn browse_lists_the_store_s_plugins_from_a_server_opens_one_and_installs_it_off() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_served_store("browse");
        // the Plugins page's row into the store
        let shapes = run_shown(&mut page, Vec::new()).1;
        let browse = drawn_all(&shapes, "Browse plugins");
        assert_eq!(tap_shown(&mut page, browse[0]), None);
        assert!(page.actions.store.window_open());
        // the list read from the server: a card, by whom, its downloads not told
        let shapes =
            frames_until(&mut page, "the list", |p| p.actions.store.list.as_ref().is_some_and(|l| !l.cards.is_empty()));
        let shapes = if drawn(&shapes, "A plugin").is_some() { shapes } else { run_shown(&mut page, Vec::new()).1 };
        let card = drawn_all(&shapes, "A plugin");
        assert!(drawn(&shapes, "By Someone").is_some());
        assert!(drawn(&shapes, "4,321").is_none());
        assert!(drawn(&shapes, "Showing 1 plugin").is_some());
        // its page, with its README
        tap_shown(&mut page, card[0]);
        assert!(page.actions.store.page.is_some());
        let shapes = frames_until(&mut page, "its page", |p| {
            p.actions.store.page.as_ref().is_some_and(|p| !p.readme.is_empty())
        });
        let shapes = if drawn(&shapes, "Install").is_some() { shapes } else { run_shown(&mut page, Vec::new()).1 };
        // (its name, its author and what it does are on its card too, in the list beside it)
        let split = STORE_SCREEN.x * 0.04 + 331.0;
        // each line its label in the others' grey, only the link after it blue
        for (label, link) in [("By ", true), ("Repository: ", true), ("Last update: ", false), ("Version: ", false)] {
            let inks = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(label) && t.pos.x > split => {
                    let of = |s: &egui::text::LayoutSection| s.format.color;
                    Some(t.galley.job.sections.iter().map(of).collect::<Vec<_>>())
                }
                _ => None,
            });
            let inks = inks.unwrap_or_else(|| panic!("no {label}"));
            assert_eq!(inks[0], argb(ACTIONS_ROW), "{label}");
            assert_eq!(inks.contains(&argb(pc::ACCENT)), link, "{label}");
        }
        assert!(drawn(&shapes, "Repository: https://github.com/example/plugin").is_some());
        // its facts, its buttons on one line, then its README, and nothing else
        let order = ["A plugin", "Version: 1.0.0", "By Someone", "Repository: https://github.com/example/plugin"];
        let y = |words: &str| {
            let all = drawn_all(&shapes, words);
            all.iter().find(|at| at.x > split).unwrap_or_else(|| panic!("no {words}")).y
        };
        let order: Vec<f32> =
            order.into_iter().chain(["Changes the app.", "Install", "It changes the app."]).map(y).collect();
        assert!(order.is_sorted(), "{order:?}");
        assert!((y("Install") - y("Copy link")).abs() < 0.5);
        for gone in ["What it can do", "What's new", "Turn on", "Turn off", "Remove", "Update", "Support the author"] {
            assert!(drawn(&shapes, gone).is_none(), "{gone}");
        }
        // no gap where the downloads were; when it was updated opens nothing
        assert!(y("Version: 1.0.0") - y("A plugin") < 50.0 && drawn(&shapes, "4,321").is_none());
        let updated = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Last update: ") => Some(t.pos),
            _ => None,
        });
        tap_shown(&mut page, updated.unwrap() + vec2(100.0, 8.0));
        assert_eq!(page.opened, Vec::<String>::new());
        // a line that opens a page does wherever it is clicked; a link among the README's words where it is
        let repo = drawn(&shapes, "Repository: https://github.com/example/plugin").unwrap();
        tap_shown(&mut page, pos2(repo.x + 600.0, repo.y + 8.0));
        assert_eq!(std::mem::take(&mut page.opened), ["https://github.com/example/plugin"]);
        let by = drawn_all(&shapes, "By Someone").into_iter().find(|at| at.x > split).unwrap();
        tap_shown(&mut page, by);
        assert_eq!(std::mem::take(&mut page.opened), ["https://github.com/example"], "its author's page");
        let said = drawn(&shapes, "See the guide or run it").unwrap();
        for x in [4.0, 50.0, 135.0] {
            tap_shown(&mut page, said + vec2(x, 10.0));
        }
        assert_eq!(std::mem::take(&mut page.opened), ["https://example.com/guide"], "the guide alone, on its words");
        // its pictures after its words: the one that is there with its caption, clicked shown over
        // the window until a click; the one that isn't, gone with its caption
        assert!(drawn(&shapes, "It changes the app.").is_some());
        let shapes = frames_until(&mut page, "its pictures", |p| p.actions.store.pictures.settled());
        let shapes = if drawn(&shapes, "gone").is_none() { shapes } else { run_shown(&mut page, Vec::new()).1 };
        assert!(drawn(&shapes, "gone").is_none() && drawn(&shapes, "away").is_none());
        let caption = drawn(&shapes, "The strokes").expect("its caption");
        assert!(!page.actions.store.pictures.is_open());
        tap_shown(&mut page, pos2(caption.x + 200.0, caption.y - 60.0));
        assert!(page.actions.store.pictures.is_open() && page.actions.modal());
        frames_until(&mut page, "the large picture", |p| p.actions.store.pictures.settled());
        tap_shown(&mut page, pos2(30.0, 30.0));
        assert!(!page.actions.store.pictures.is_open());
        assert!(page.actions.store.window_open() && page.actions.store.page.is_some());
        let shapes = run_shown(&mut page, Vec::new()).1;
        // Install: downloaded, checked and offered first; installed off once accepted
        let install = drawn_all(&shapes, "Install");
        tap_shown(&mut page, install[0]);
        frames_until(&mut page, "the download", |p| !p.actions.store.fetching);
        let offer = page.actions.store.take_offer().expect("offered on the import screen");
        assert_eq!(page.actions.store.take_told(), None);
        assert!(offer.message.ends_with("From github.com/example/plugin."), "{}", offer.message);
        assert!(page.list().is_empty(), "nothing kept before it is accepted");
        let plugins = Arc::clone(&page.prefs.plugins);
        assert_eq!(page.actions.store.accept(&plugins), None);
        let installed = page.list().into_iter().find(|p| p.id == "org.example.plugin").expect("installed");
        assert!(!installed.on);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Remove").is_some() && drawn(&shapes, "Copy link").is_some());
        assert!(drawn(&shapes, "Version: 1.0.0 (currently installed: 1.0.0)").is_some());
        for gone in ["Install", "Update", "Turn on", "What's new", "What it can do"] {
            assert!(drawn(&shapes, gone).is_none(), "{gone}");
        }
        // nor on its card on the Plugins page
        page.actions.store.close_window();
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, &installed.name).is_some() && drawn(&shapes, "What it can do").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The store's window over a store with `n` plugins, listed on this computer.
    fn with_many(name: &str, n: usize) -> (Page, std::path::PathBuf) {
        let (mut page, dir) = with_served_store(name);
        let entry = |i: usize| {
            let says = [
                "Adds five brush tools.",
                "Grids to draw on, square or isometric, in any colour you like, and rulers.",
            ][i % 2];
            format!(
                r#"{{"id": "org.example.p{i:02}", "name": "Plugin {i:02}", "author": "Someone", "description": "{says}",
                "folder": "p{i:02}", "apps": ["procraft"]}}"#
            )
        };
        let list: Vec<String> = (0..n).map(entry).collect();
        let list = format!(r#"{{"plugins": [], "folders": [{}]}}"#, list.join(","));
        let web = page.actions.store.sources.as_ref().unwrap().web.clone();
        crate::store_net::fixture::add_path(&web, "/plugins.json", list.into_bytes());
        page.actions.store.open_window(&Arc::clone(&page.prefs.plugins));
        frames_until(&mut page, "the list", |p| p.actions.store.list.as_ref().is_some_and(|l| l.cards.len() == n));
        let plugins = Arc::clone(&page.prefs.plugins);
        page.actions.store.sort_by(&plugins, procraft_core::RegistrySort::Name);
        run_shown(&mut page, Vec::new());
        (page, dir)
    }

    #[test]
    fn the_store_s_window_has_its_cards_in_columns_then_one_beside_a_page_and_each_way_out_closes_it() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_many("window", 40);
        let shapes = run_shown(&mut page, Vec::new()).1;
        let at = |shapes: &[egui::epaint::ClippedShape], i: usize| drawn(shapes, &format!("Plugin {i:02}"));
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| at(&shapes, i).unwrap());
        assert!(a.y == b.y && b.y == c.y && a.x < b.x && b.x < c.x && d.x == a.x && d.y > a.y);
        assert!((drawn_all(&shapes, "Sort by")[0].y - drawn_all(&shapes, "Show")[0].y).abs() < 1.0, "in one row");
        // what its fields say and what is typed in them stand in the middle of their height, by a tall
        // letter's own ink (the `nth` drawn)
        let off = |shapes: &[egui::epaint::ClippedShape], words: &str, nth: usize, tall: f32| {
            let shown = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.clone()),
                _ => None,
            });
            let shown = shown.unwrap_or_else(|| panic!("no {words}"));
            let letter = &shown.galley.rows[0].row.visuals.mesh.vertices[nth * 4..nth * 4 + 4];
            let ink = Rect::from_points(&letter.iter().map(|v| v.pos).collect::<Vec<_>>());
            let ink = ink.translate(shown.pos.to_vec2() + shown.galley.rows[0].pos.to_vec2());
            let field = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.contains(ink.center()) && (r.rect.height() - tall).abs() < 0.5 => {
                    Some(r.rect)
                }
                _ => None,
            });
            ((ink.top() - field.unwrap().top()) - (field.unwrap().bottom() - ink.bottom())).abs()
        };
        let hint = off(&shapes, "Search plugins", 0, 40.0);
        page.actions.store.query = "HI".to_owned();
        let typed = off(&run_shown(&mut page, Vec::new()).1, "HI", 0, 40.0);
        page.actions.store.query.clear();
        assert!(hint <= 1.0 && typed <= 1.0, "{hint}, {typed}");
        run_shown(&mut page, Vec::new());
        // the order's choices, none by downloads: the one picked is the one it goes by
        let sort = drawn_all(&shapes, "Sort by")[0];
        tap_shown(&mut page, sort);
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert!(drawn(&shapes, "Most downloaded").is_none());
        tap_shown(&mut page, drawn(&shapes, "Recently listed").unwrap());
        assert_eq!(page.actions.store.list.as_ref().unwrap().sort, procraft_core::RegistrySort::Listed);
        let plugins = Arc::clone(&page.prefs.plugins);
        page.actions.store.sort_by(&plugins, procraft_core::RegistrySort::Name);
        run_shown(&mut page, Vec::new());
        // scrolled, one chosen: its page beside the list, now one column with it in sight
        let middle = pos2(600.0, 900.0);
        run_shown(&mut page, vec![Event::PointerMoved(middle)]);
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -500.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        };
        run_shown(&mut page, vec![wheel]);
        for _ in 0..60 {
            run_shown(&mut page, Vec::new());
        }
        let was = page.actions.store.list_offset();
        assert!(was > 100.0, "{was}");
        let shapes = run_shown(&mut page, Vec::new()).1;
        let card = at(&shapes, 29).expect("further down");
        tap_shown(&mut page, card);
        run_shown(&mut page, Vec::new());
        let shapes = run_shown(&mut page, Vec::new()).1;
        assert_eq!(page.actions.store.page.as_ref().map(|p| p.card.id.as_str()), Some("org.example.p29"));
        let (chosen, next) = (at(&shapes, 29).expect("in sight"), at(&shapes, 30).expect("under it"));
        assert!(chosen.x == next.x && chosen.y < next.y && chosen.y > 200.0, "{chosen} {next}");
        // narrower: the page alone, the same plugin; then wide again
        run_sized(&mut page, vec2(500.0, 900.0), Vec::new());
        let shapes = run_sized(&mut page, vec2(500.0, 900.0), Vec::new()).1;
        assert!(at(&shapes, 30).is_none() && at(&shapes, 29).is_some());
        run_shown(&mut page, Vec::new());
        // back to the whole list where it was, then out; nothing of the page left
        escape_shown(&mut page);
        assert!(page.actions.store.window_open() && page.actions.store.page.is_none());
        assert!((page.actions.store.list_offset() - was).abs() < 1.0, "{was} {}", page.actions.store.list_offset());
        escape_shown(&mut page);
        assert!(!page.actions.store.window_open() && !page.actions.modal());
        // a click beside it, and none on it
        let plugins = Arc::clone(&page.prefs.plugins);
        page.actions.store.open_window(&plugins);
        run_shown(&mut page, Vec::new());
        tap_shown(&mut page, pos2(600.0, 80.0));
        assert!(page.actions.store.window_open() && page.actions.modal());
        tap_shown(&mut page, pos2(10.0, 800.0));
        assert!(!page.actions.store.window_open());
        // its cross
        page.actions.store.open_window(&plugins);
        run_shown(&mut page, Vec::new());
        tap_shown(&mut page, pos2(48.0 + 1104.0 - 30.0, 64.0 + 34.0));
        assert!(!page.actions.store.window_open());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `n` frames with nothing touched; what the last drew.
    fn frames(page: &mut Page, n: usize) -> Vec<egui::epaint::ClippedShape> {
        (0..n).fold(Vec::new(), |_, _| run_shown(page, Vec::new()).1)
    }

    #[test]
    fn a_page_beside_the_store_s_list_comes_and_goes_smoothly_and_ends_where_it_did() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_many("moves", 40);
        let (ctx, plugins) = (page.ctx.clone(), Arc::clone(&page.prefs.plugins));
        let at = |shapes: &[egui::epaint::ClippedShape], i: usize| drawn_all(shapes, &format!("Plugin {i:02}"));
        let all = |shapes: &[egui::epaint::ClippedShape]| (0..12).map(|i| at(shapes, i)).collect::<Vec<_>>();
        // where all of it is at rest, over the whole window and beside a page
        let wide = all(&frames(&mut page, 2));
        page.actions.store.open_page(&ctx, &plugins, "org.example.p01".to_owned());
        let beside = all(&frames(&mut page, 2));
        // (the middles of their names, not all as long)
        assert!((beside[0][0].x - beside[2][0].x).abs() < 4.0 && wide[0][0].x + 200.0 < wide[2][0].x);
        escape_shown(&mut page);
        assert_eq!(all(&frames(&mut page, 2)), wide);
        // now with the time it takes: half-way each card of both is between its two places, seen in both looks
        page.actions.store.moves = true;
        let open = |page: &mut Page| page.actions.store.open_page(&ctx, &plugins, "org.example.p01".to_owned());
        open(&mut page);
        let half = at(&frames(&mut page, 7), 2);
        let (_, along) = page.actions.store.on_the_way();
        assert!(along > 0.15 && along < 0.5, "{along}");
        let (from, to) = (wide[2][0], beside[2][0]);
        assert!(half.len() == 2 && half.iter().all(|p| p.x < from.x && p.x > to.x), "{from} {half:?} {to}");
        // it doesn't jump from one frame to the next, turned back twice on its way
        let mut was = along;
        for turn in [false, true, false, true] {
            if turn {
                open(&mut page)
            } else {
                escape_shown(&mut page)
            }
            for _ in 0..5 {
                was = page.actions.store.on_the_way().1;
                run_shown(&mut page, Vec::new());
                let now = page.actions.store.on_the_way().1;
                assert!((now - was).abs() < 0.12, "{was} {now}");
            }
        }
        assert!(was > 0.0 && was < 1.0);
        // and ends just where it does without
        let rest = frames(&mut page, 60);
        assert_eq!(page.actions.store.on_the_way(), (1.0, 1.0));
        assert_eq!(all(&rest), beside);
        escape_shown(&mut page);
        frames(&mut page, 3);
        assert!(page.actions.store.on_the_way().1 < 1.0 && page.actions.store.page.is_none());
        assert_eq!(all(&frames(&mut page, 60)), wide);
        // the window: down and gone, and up again though it had not gone
        page.actions.store.close_window();
        frames(&mut page, 8);
        let (up, _) = page.actions.store.on_the_way();
        assert!(up > 0.05 && up < 0.95, "{up}");
        page.actions.store.open_window(&plugins);
        run_shown(&mut page, Vec::new());
        assert!((page.actions.store.on_the_way().0 - up).abs() < 0.12);
        frames(&mut page, 60);
        assert!(page.actions.store.window_whole());
        page.actions.store.close_window();
        frames(&mut page, 25);
        assert_eq!(page.actions.store.on_the_way().0, 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_store_s_choices_are_the_app_s_ticked_menu_and_its_rows_light_up_while_held() {
        if std::process::Command::new("curl").arg("--version").output().is_err() {
            return eprintln!("no curl here: skipped");
        }
        let (mut page, dir) = with_many("choices", 8);
        page.actions.store.moves = true;
        let shapes = frames(&mut page, 40);
        let sort = drawn_all(&shapes, "Sort by")[0];
        let fills = |shapes: &[egui::epaint::ClippedShape], fill: Color32| -> Vec<Rect> {
            let rect = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Rect(r) if r.fill == fill => Some(r.rect),
                _ => None,
            };
            shapes.iter().filter_map(rect).collect()
        };
        // held, its row is the panels' blue
        let blue = argb(crate::look::pc::ACCENT);
        let row = |shapes: &[egui::epaint::ClippedShape]| fills(shapes, blue).into_iter().find(|r| r.contains(sort));
        assert!(row(&shapes).is_none());
        run_shown(&mut page, vec![Event::PointerMoved(sort)]);
        run_shown(&mut page, vec![press(sort, true)]);
        let shapes = frames(&mut page, 8);
        let row = row(&shapes).expect("blue while it is held");
        run_shown(&mut page, vec![press(sort, false)]);
        // it comes as the menus do, not at once
        assert!(page.actions.store.choices_show().is_some_and(|alpha| alpha < 1.0));
        std::thread::sleep(std::time::Duration::from_millis(400));
        let shapes = frames(&mut page, 12);
        assert_eq!(page.actions.store.choices_show(), Some(1.0));
        // the colour panel's kind of menu under it, their right ends in line: no round marks, one tick
        let menu = fills(&shapes, argb(crate::menu::NAMES));
        assert!(menu.len() == 1 && menu[0].width() >= 195.0, "{menu:?}");
        assert!((menu[0].right() - row.right()).abs() < 0.5 && (menu[0].top() - row.bottom() - 4.0).abs() < 0.5);
        let marks = shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if menu[0].contains(c.center)));
        assert_eq!(marks.count(), 0);
        // one picked: it goes as it came
        let name = drawn_all(&shapes, "Name");
        let name = name.into_iter().find(|p| menu[0].contains(*p)).unwrap();
        run_shown(&mut page, vec![Event::PointerMoved(name)]);
        run_shown(&mut page, vec![press(name, true)]);
        run_shown(&mut page, vec![press(name, false)]);
        assert!(page.actions.store.choices_show().is_some_and(|alpha| alpha > 0.0));
        std::thread::sleep(std::time::Duration::from_millis(400));
        frames(&mut page, 1);
        assert_eq!(page.actions.store.choices_show(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The store on its way: its page, its window, its menu beside the colour panel's, a row held and a picture, each
    /// half-way and at rest, dark and light (`PROCRAFT_DUMP`, a folder).
    #[test]
    #[ignore]
    fn dump_plugin_store_moves() {
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let (mut page, dir) = with_many("moves-dump", 24);
        let web = page.actions.store.sources.as_ref().unwrap().web.clone();
        let at = "/raw/example/list/HEAD/plugins/p01";
        let readme = b"# What it adds\n\nWords.\n\n![The panel](1.png)".to_vec();
        crate::store_net::fixture::add_path(&web, &format!("{at}/1.png"), shot([255, 180, 40]));
        crate::store_net::fixture::add_path(&web, &format!("{at}/README.md"), readme);
        let screen = vec2(1440.0, 900.0);
        for (name, light) in [("dark", false), ("light", true)] {
            crate::look::set_light(light);
            page.look = Look::default();
            let ctx = egui::Context::default();
            crate::look::install_fonts(&ctx);
            ctx.set_pixels_per_point(2.0);
            let mut textures = Textures::new();
            let mut own = crate::menu::Menu::default();
            let mut frames = |page: &mut Page, own: &mut crate::menu::Menu, n: usize, events: Vec<Event>| {
                let (mut shapes, mut events) = (Vec::new(), Some(events));
                for _ in 0..n {
                    page.time += 1.0 / 60.0;
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                        time: Some(page.time),
                        events: events.take().unwrap_or_default(),
                        ..RawInput::default()
                    };
                    let Page { look, actions, prefs, .. } = page;
                    let mut output = ctx.clone().run_ui(raw, |ui| {
                        actions.store.poll();
                        let plugins = Arc::clone(&prefs.plugins);
                        actions.store_window(&ui.ctx().clone(), look, &plugins, false, &mut Vec::new());
                        // the colour panel's, for the two to be seen side by side
                        let names = ["Complementary", "Split Complementary", "Analogous"];
                        let rect = Rect::from_min_size(pos2(420.0, 160.0), vec2(195.0, 18.0 + 38.0 * 3.0));
                        let how = crate::menu::Names::USUAL;
                        let ctx = ui.ctx().clone();
                        let pivot = rect.right_top();
                        own.pick(&ctx, look, &mut Vec::new(), "own", rect, pivot, &names, 1, how);
                    });
                    keep_textures(&mut textures, &mut output);
                    shapes = output.shapes;
                }
                let picture = drawn_picture(&gpu, &ctx, shapes.clone(), &textures, screen, light);
                (shapes, picture)
            };
            let keep = |what: &str, picture: &image::RgbaImage| {
                picture.save(std::path::Path::new(&out).join(format!("desktop-{what}-{name}.png"))).unwrap();
            };
            let plugins = Arc::clone(&page.prefs.plugins);
            page.actions.store.moves = true;
            page.actions.store.close_window();
            frames(&mut page, &mut own, 40, Vec::new());
            page.actions.store.open_window(&plugins);
            keep("window-half", &frames(&mut page, &mut own, 8, Vec::new()).1);
            let (shapes, picture) = frames(&mut page, &mut own, 40, Vec::new());
            keep("window-rest", &picture);
            let sort = drawn_all(&shapes, "Sort by")[0];
            frames(&mut page, &mut own, 1, vec![Event::PointerMoved(sort)]);
            keep("row-held", &frames(&mut page, &mut own, 8, vec![press(sort, true)]).1);
            own.open();
            frames(&mut page, &mut own, 1, vec![press(sort, false)]);
            std::thread::sleep(std::time::Duration::from_millis(60));
            keep("menu-half", &frames(&mut page, &mut own, 1, Vec::new()).1);
            std::thread::sleep(std::time::Duration::from_millis(400));
            keep("menu-rest", &frames(&mut page, &mut own, 12, Vec::new()).1);
            own.close();
            // put away by a click off it, and the other's up
            let off = pos2(100.0, 700.0);
            let show = drawn_all(&shapes, "Show")[0];
            for (at, picture) in [(off, None), (show, Some("show-rest")), (off, None)] {
                frames(&mut page, &mut own, 1, vec![Event::PointerMoved(at)]);
                frames(&mut page, &mut own, 1, vec![press(at, true)]);
                frames(&mut page, &mut own, 1, vec![press(at, false)]);
                std::thread::sleep(std::time::Duration::from_millis(400));
                let drawn = frames(&mut page, &mut own, 12, Vec::new()).1;
                if let Some(what) = picture {
                    keep(what, &drawn);
                }
            }
            page.actions.store.open_page(&ctx, &plugins, "org.example.p01".to_owned());
            for n in [5, 5, 6] {
                let (_, picture) = frames(&mut page, &mut own, n, Vec::new());
                keep(&format!("page-{:02.0}", page.actions.store.on_the_way().1 * 100.0), &picture);
            }
            let started = Instant::now();
            while page.actions.store.page.as_ref().is_none_or(|p| p.readme.is_empty())
                || !page.actions.store.pictures.settled()
            {
                assert!(started.elapsed().as_secs() < 120, "its README never came");
                std::thread::sleep(std::time::Duration::from_millis(20));
                frames(&mut page, &mut own, 1, Vec::new());
            }
            let (_, picture) = frames(&mut page, &mut own, 30, Vec::new());
            keep("page-rest", &picture);
            page.actions.store.pictures.open_shown();
            keep("picture-half", &frames(&mut page, &mut own, 13, Vec::new()).1);
            keep("picture-rest", &frames(&mut page, &mut own, 40, Vec::new()).1);
            page.actions.store.pictures = Default::default();
        }
        crate::look::set_light(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const LOOK: &str = "io.github.artcraftandroid.interface-look";
    /// What the size its slider sets is kept under.
    const SIZE: &str = "interface_size";

    /// The Plugins tab with Interface look on, first, its Interface colour shown, and the palettes the
    /// wheel has; all kept in the folder given back.
    fn with_look(name: &str) -> (Page, Arc<procraft_core::Palettes>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("procraft-actions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_bundled(dir.join("plugins").to_string_lossy().into_owned());
        let plugins = &page.prefs.plugins;
        assert_eq!(plugins.move_plugin(LOOK.to_owned(), 0), None);
        assert!(plugins.set_on(LOOK.to_owned(), true));
        page.actions.folds.unfold(LOOK);
        for switch in ["interface", "colour"] {
            assert!(plugins.set_switch(format!("{LOOK}.{switch}"), true), "{switch}");
        }
        let palettes = procraft_core::Palettes::open(dir.join("palettes.json").to_string_lossy().into_owned());
        (page, palettes, dir)
    }

    /// A frame of the Plugins tab's list `up` points further up than the tests' own in a window `screen`
    /// big, the colour wheel over it, on `ctx`: whether the wheel changed a colour, and what was drawn.
    fn wheel_frame(
        page: &mut Page,
        ctx: &egui::Context,
        palettes: &procraft_core::Palettes,
        (screen, up): (egui::Vec2, f32),
        events: Vec<Event>,
    ) -> (bool, egui::FullOutput) {
        page.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(page.time),
            events,
            ..RawInput::default()
        };
        let Page { look, actions, prefs, .. } = page;
        let mut changed = false;
        let output = ctx.clone().run_ui(raw, |ui| {
            let _ = actions.plugins_list(ui, look, plugin_list().translate(vec2(0.0, -up)), prefs);
            let harmony = crate::colours::HarmonyKind::Complementary;
            changed |= actions.colour_wheel(&ui.ctx().clone(), look, prefs, (palettes, harmony, false));
        });
        (changed, output)
    }

    #[test]
    fn a_colour_row_opens_the_wheel_which_sets_the_colour_as_it_is_dragged() {
        let (mut page, palettes, dir) = with_look("wheel");
        let ctx = page.ctx.clone();
        let window = (vec2(1200.0, 1600.0), 0.0);
        let frame = |page: &mut Page, events| {
            let (changed, mut output) = wheel_frame(page, &ctx, &palettes, window, events);
            output.textures_delta.clear();
            (changed, output)
        };
        frame(&mut page, Vec::new());
        let shapes = frame(&mut page, Vec::new()).1.shapes;
        assert!(drawn_all(&shapes, "Hue").is_empty() && drawn_all(&shapes, "Saturation").is_empty());
        let row = drawn_all(&shapes, "Colour")[0];
        let first = page.prefs.plugins.accent_colour().unwrap();
        for events in [vec![Event::PointerMoved(row)], vec![press(row, true)], vec![press(row, false)], Vec::new()] {
            assert!(!frame(&mut page, events).0);
        }
        let open = page.actions.colouring.as_ref().expect("the wheel is open");
        assert!(page.actions.modal(), "what is under it takes no click");
        assert_eq!(open.wheel.before, Some(open.wheel.hsv));
        let (rect, _, below) = wheel_place(open.swatch, open.wheel.size(), Rect::from_min_size(Pos2::ZERO, window.0));
        // the disc's middle: half as strong and half as bright as it goes
        let top = rect.top() + if below { 0.0 } else { panel::ARROW_HEIGHT };
        let middle = pos2(rect.center().x, top + crate::compact_colours::TITLE + 4.0 + 120.0);
        let brightness = |page: &Page| {
            let card = page.list().into_iter().find(|p| p.id == LOOK).unwrap();
            let found = card.controls.iter().find_map(|c| match c {
                PluginControl::Colour { control } => Some(control.brightness.value),
                _ => None,
            });
            found.unwrap()
        };
        frame(&mut page, vec![Event::PointerMoved(middle)]);
        frame(&mut page, vec![press(middle, true)]);
        let mut live = Vec::new();
        for down in [8.0, 16.0, 30.0, 50.0, 70.0] {
            let at = middle + vec2(0.0, down);
            assert!(frame(&mut page, vec![Event::PointerMoved(at)]).0, "{down}: told at each step");
            live.push(page.prefs.plugins.accent_colour().unwrap());
        }
        assert!(live[0] != first && live.windows(2).any(|w| w[0] != w[1]), "{live:x?}");
        // down to black, the knob and the interface with it
        assert_eq!(brightness(&page), 0.0);
        assert_eq!(page.actions.colouring.as_ref().unwrap().wheel.hsv[2], 0.0);
        assert_eq!(page.prefs.plugins.accent_colour(), Some(0));
        frame(&mut page, vec![press(middle + vec2(0.0, 70.0), false)]);
        // the colour it had, at the title's right: a click goes back to it
        let was = pos2(rect.right() - 16.0 - 32.0, top + 22.0);
        for events in [vec![Event::PointerMoved(was)], vec![press(was, true)], vec![press(was, false)], Vec::new()] {
            frame(&mut page, events);
        }
        assert_eq!(page.prefs.plugins.accent_colour(), Some(first));
        // a click beside it closes it, and nothing under it takes that
        let on = page.list();
        let off = pos2(row.x, plugin_list().top() + 20.0);
        assert!(!rect.contains(off));
        for events in [vec![Event::PointerMoved(off)], vec![press(off, true)], vec![press(off, false)], Vec::new()] {
            frame(&mut page, events);
        }
        assert!(page.actions.colouring.is_none() && !page.actions.modal());
        assert_eq!(page.list(), on);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_wheel_goes_no_further_than_the_colour_s_sliders() {
        let (mut page, palettes, dir) = with_look("wheel-ends");
        let ctx = page.ctx.clone();
        let window = (vec2(1200.0, 1600.0), 0.0);
        let frame = |page: &mut Page, events| {
            let (changed, mut output) = wheel_frame(page, &ctx, &palettes, window, events);
            output.textures_delta.clear();
            (changed, output)
        };
        frame(&mut page, Vec::new());
        let shapes = frame(&mut page, Vec::new()).1.shapes;
        let row = drawn_all(&shapes, "Colour")[0];
        for events in [vec![Event::PointerMoved(row)], vec![press(row, true)], vec![press(row, false)], Vec::new()] {
            frame(&mut page, events);
        }
        // a colour whose brightness goes no lower than 40 %
        let open = page.actions.colouring.as_mut().expect("the wheel is open");
        open.colour.brightness.least = 0.4;
        let (rect, _, below) = wheel_place(open.swatch, open.wheel.size(), Rect::from_min_size(Pos2::ZERO, window.0));
        let top = rect.top() + if below { 0.0 } else { panel::ARROW_HEIGHT };
        let middle = pos2(rect.center().x, top + crate::compact_colours::TITLE + 4.0 + 120.0);
        frame(&mut page, vec![Event::PointerMoved(middle)]);
        frame(&mut page, vec![press(middle, true)]);
        for down in [30.0, 70.0] {
            frame(&mut page, vec![Event::PointerMoved(middle + vec2(0.0, down))]);
        }
        let lowest = page.actions.colouring.as_ref().unwrap().wheel.hsv[2];
        assert!((lowest - 0.4).abs() < 1e-4, "{lowest}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How big the interface shows in a frame: as a held slider has it, or its plugin.
    fn interface_shown(page: &Page) -> f32 {
        let held = page.actions.held_size().filter(|(part, _)| part.is_none()).map(|(_, size)| size);
        held.unwrap_or_else(|| page.prefs.plugins.interface_scale(1200.0, 1600.0))
    }

    /// A frame of the Plugins tab's list in an interface as big as [`interface_shown`], `events` in the
    /// window's pixels (as many as points at 100 %): what holding a slider said, and what was drawn,
    /// each label's middle in pixels.
    fn held_frame(page: &mut Page, events: impl Fn(f32) -> Vec<Event>) -> (Option<bool>, HashMap<String, Pos2>) {
        let (said, mut output, zoom) = held_output(page, events);
        output.textures_delta.clear();
        let look = page.list().into_iter().find(|p| p.id == LOOK).unwrap();
        assert!(look.on && look.problem.is_none(), "the plugin stopped: {:?}", look.problem);
        let labels = ["Size", "Interface size", "Interface colour"].into_iter().filter_map(|label| {
            let at = drawn_all(&output.shapes, label);
            assert_eq!(at.len(), 1, "{label} is drawn once");
            Some((label.to_owned(), (at.first()?.to_vec2() * zoom).to_pos2()))
        });
        (said, labels.collect())
    }

    /// The same, all that was drawn and how big the interface's points were.
    fn held_output(page: &mut Page, events: impl Fn(f32) -> Vec<Event>) -> (Option<bool>, egui::FullOutput, f32) {
        page.time += 1.0 / 60.0;
        let (ctx, window) = (page.ctx.clone(), vec2(1200.0, 1600.0));
        // as the window does it before the frame's input is read
        let zoom = interface_shown(page);
        if page.actions.held_size().is_some() || !ctx.input(|i| i.pointer.any_down()) {
            ctx.options_mut(|o| o.zoom_factor = zoom);
        }
        let zoom = ctx.zoom_factor();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window / zoom)),
            time: Some(page.time),
            events: events(zoom),
            ..RawInput::default()
        };
        let Page { look, actions, prefs, .. } = page;
        let mut said = None;
        let output = ctx.clone().run_ui(raw, |ui| {
            let _ = actions.plugins_list(ui, look, plugin_list(), prefs);
            said = said.or(actions.hold_slider(&ui.ctx().clone(), prefs, None));
        });
        (said, output, zoom)
    }

    /// Interface look's card with its size on, shown once, and where its slider's track is in pixels at
    /// 100 %, `percent` along it.
    fn sizing(name: &str) -> (Page, HashMap<String, Pos2>, impl Fn(f32) -> Pos2, std::path::PathBuf) {
        let (mut page, _, dir) = with_look(name);
        assert!(page.prefs.plugins.set_switch(format!("{LOOK}.size_on"), true));
        held_frame(&mut page, |_| Vec::new());
        let first = held_frame(&mut page, |_| Vec::new()).1;
        let y = first["Size"].y + 26.0;
        let list = plugin_list();
        let along = move |percent: f32| pos2(list.left() + 16.0 + (list.width() - 32.0) * (percent - 75.0) / 50.0, y);
        (page, first, along, dir)
    }

    fn moved(to: Pos2) -> impl Fn(f32) -> Vec<Event> {
        move |zoom| vec![Event::PointerMoved((to.to_vec2() / zoom).to_pos2())]
    }

    fn pressed(to: Pos2, down: bool) -> impl Fn(f32) -> Vec<Event> {
        move |zoom| vec![press((to.to_vec2() / zoom).to_pos2(), down)]
    }

    #[test]
    fn the_interface_follows_its_slider_smoothly_and_the_plugin_is_told_once_as_it_is_let_go() {
        let (mut page, first, along, dir) = sizing("size-held");
        let (slider, rest) = (first["Size"], first["Interface size"]);
        let kept = |page: &Page| page.prefs.plugins.interface_scale(1200.0, 1600.0);
        held_frame(&mut page, moved(along(100.0)));
        // on its knob, a press alone holds nothing
        let mut said = vec![held_frame(&mut page, pressed(along(100.0), true)).0];
        assert!(page.actions.held_size().is_none() && !page.actions.modal());
        said.push(held_frame(&mut page, moved(along(99.0))).0);
        said.push(held_frame(&mut page, moved(along(98.0))).0);
        assert!(page.actions.held_size().is_some() && page.actions.modal());
        let mut sizes = vec![interface_shown(&page)];
        for percent in [96.0, 90.0, 82.0, 75.0, 75.0, 80.0, 100.0, 113.0, 125.0, 100.3, 88.0] {
            said.push(held_frame(&mut page, moved(along(percent))).0);
            sizes.push(interface_shown(&page));
            for _ in 0..30 {
                let shown = interface_shown(&page);
                let (more, now) = held_frame(&mut page, |_| Vec::new());
                assert_eq!(more, None, "{percent}: no plugin told");
                assert!((now["Size"] - slider).length() < 0.6, "{percent}: the slider stays, {:?}", now["Size"]);
                let there = (rest.to_vec2() * shown).to_pos2();
                let off = now["Interface size"] - there;
                // (each line of text above it takes whole pixels, so is up to half a one taller or lower)
                assert!(off.length() < 6.0, "{percent}: the rest goes with it, {off:?} off at {shown}");
                sizes.push(interface_shown(&page));
            }
            // by the pointer alone, on no step, wherever what it moved went
            assert!((sizes[sizes.len() - 1] * 100.0 - percent).abs() < 0.11, "{percent}: {:?}", sizes.last());
        }
        assert_eq!(kept(&page), 1.0, "the plugin has yet to hear of it");
        assert_eq!(said.iter().flatten().count(), 0);
        let most = sizes.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        println!("a drag from least to most and back at 60 Hz: at most {:.2} % a frame", most * 100.0);
        assert!(most < 0.06, "{most}");
        // let go: told once, then the slider goes back into its row, as big as the rest
        let mut kept_at = Vec::new();
        for i in 0..40 {
            let said = if i == 0 {
                held_frame(&mut page, pressed(along(88.0), false)).0
            } else {
                held_frame(&mut page, |_| Vec::new()).0
            };
            kept_at.extend(said);
        }
        assert_eq!(kept_at, [true]);
        assert!((kept(&page) - 0.88).abs() < 0.001);
        let now = held_frame(&mut page, |_| Vec::new()).1;
        let there = (slider.to_vec2() * kept(&page)).to_pos2();
        assert!((now["Size"] - there).length() < 1.5, "{:?}, {there:?}", now["Size"]);
        assert!(!page.actions.modal() && page.actions.asked.hold.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_on_a_size_glides_there_and_is_told_once() {
        let (mut page, _, along, dir) = sizing("size-clicked");
        held_frame(&mut page, moved(along(120.0)));
        let both = |zoom: f32| [pressed(along(120.0), true)(zoom), pressed(along(120.0), false)(zoom)].concat();
        let mut told = Vec::from_iter(held_frame(&mut page, both).0);
        let mut sizes = vec![interface_shown(&page)];
        for _ in 0..40 {
            told.extend(held_frame(&mut page, |_| Vec::new()).0);
            sizes.push(interface_shown(&page));
        }
        assert_eq!(told, [true]);
        assert!((sizes[40] - 1.2).abs() < 0.002, "{sizes:?}");
        assert!(sizes.windows(2).all(|w| w[1] >= w[0] - 1e-3 && w[1] - w[0] < 0.06), "{sizes:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_touch_taken_away_eases_a_held_slider_back_and_keeps_nothing() {
        let (mut page, _, along, dir) = sizing("size-cancelled");
        held_frame(&mut page, moved(along(80.0)));
        held_frame(&mut page, pressed(along(80.0), true));
        for _ in 0..30 {
            held_frame(&mut page, |_| Vec::new());
        }
        assert!((interface_shown(&page) - 0.8).abs() < 0.002);
        let cancel = |_| {
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel,
                pos: Pos2::ZERO,
                force: None,
            }]
        };
        let mut told = Vec::from_iter(held_frame(&mut page, cancel).0);
        assert!(interface_shown(&page) < 0.9, "eased, not at once");
        for _ in 0..40 {
            told.extend(held_frame(&mut page, |_| Vec::new()).0);
        }
        assert_eq!((told, interface_shown(&page)), (Vec::new(), 1.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How many windows a held slider has in the next frame, and what holding it said.
    fn windows(page: &mut Page, events: impl Fn(f32) -> Vec<Event>) -> (usize, Option<bool>) {
        let (said, mut output, _) = held_output(page, events);
        output.textures_delta.clear();
        let glows = output.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.blur_width > 0.0));
        (glows.count(), said)
    }

    #[test]
    fn a_double_click_on_the_knob_takes_a_slider_back_to_its_start_at_once() {
        let (mut page, _, along, dir) = sizing("size-reset");
        let key = SIZE.to_owned();
        assert_eq!(page.prefs.plugins.set_size(key, 1.25), Some(1.25));
        held_frame(&mut page, |_| Vec::new());
        held_frame(&mut page, |_| Vec::new());
        assert_eq!(interface_shown(&page), 1.25);
        let knob = (along(125.0).to_vec2() * 1.25).to_pos2();
        let click = |page: &mut Page, at: Pos2| {
            let mut seen = Vec::new();
            for down in [true, false] {
                seen.push(windows(page, pressed(at, down)));
                assert!(page.actions.asked.hold.is_none(), "a click on the knob holds nothing");
            }
            assert!(seen.iter().all(|s| *s == (0, None)), "{seen:?}");
        };
        windows(&mut page, moved(knob));
        // two clicks far apart are two clicks, and set nothing
        click(&mut page, knob);
        for _ in 0..60 {
            windows(&mut page, |_| Vec::new());
        }
        click(&mut page, knob);
        assert_eq!(interface_shown(&page), 1.25);
        // one soon after: at 100 %, knob, value and interface, with no size between
        windows(&mut page, |_| Vec::new());
        click(&mut page, knob);
        assert_eq!(interface_shown(&page), 1.0);
        let (_, mut output, zoom) = held_output(&mut page, |_| Vec::new());
        output.textures_delta.clear();
        assert_eq!(zoom, 1.0);
        assert_eq!(drawn_all(&output.shapes, "100%").len(), 1);
        assert!(!page.actions.modal());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_beside_the_knob_still_sends_it_there_and_a_second_one_there_does_nothing() {
        let (mut page, _, along, dir) = sizing("size-beside");
        windows(&mut page, moved(along(90.0)));
        for _ in 0..2 {
            for down in [true, false] {
                let (glows, _) =
                    windows(&mut page, |zoom| [moved(along(90.0))(zoom), pressed(along(90.0), down)(zoom)].concat());
                assert_eq!(glows, 0, "no window for a click");
            }
            for _ in 0..3 {
                assert_eq!(windows(&mut page, |_| Vec::new()).0, 0);
            }
        }
        for _ in 0..40 {
            windows(&mut page, |_| Vec::new());
        }
        assert!((interface_shown(&page) - 0.9).abs() < 0.002, "{}", interface_shown(&page));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_slider_that_lifts_leaves_its_row() {
        let (mut page, _, along, dir) = sizing("size-only");
        let lifts: Vec<String> = page
            .list()
            .into_iter()
            .flat_map(|p| p.controls)
            .filter_map(|c| match c {
                PluginControl::Slider { control } if control.lifts => Some(control.key),
                _ => None,
            })
            .collect();
        assert_eq!(lifts, [SIZE]);
        let drag = |page: &mut Page, row: f32| {
            let at = |percent: f32| along(percent) + vec2(0.0, row);
            windows(page, moved(at(90.0)));
            windows(page, pressed(at(90.0), true));
            let mut most = 0;
            for percent in [94.0, 98.0, 102.0, 106.0, 110.0, 110.0, 110.0, 110.0] {
                most = most.max(windows(page, moved(at(percent))).0);
            }
            let held = page.actions.held_size();
            windows(page, pressed(at(110.0), false));
            for _ in 0..60 {
                windows(page, |_| Vec::new());
            }
            (most, held)
        };
        let (glows, held) = drag(&mut page, 0.0);
        assert!(glows > 0 && held.is_some_and(|(part, _)| part.is_none()));
        assert!((interface_shown(&page) - 1.1).abs() < 0.002);
        // the sizes of its parts, live too, are dragged in their rows
        assert!(page.prefs.plugins.set_size(SIZE.to_owned(), 1.0).is_some());
        assert!(page.prefs.plugins.set_switch(format!("{LOOK}.parts"), true));
        for _ in 0..3 {
            windows(&mut page, |_| Vec::new());
        }
        let (_, mut output, _) = held_output(&mut page, |_| Vec::new());
        output.textures_delta.clear();
        let size = drawn_all(&output.shapes, "Size")[0].y;
        let floating = drawn_all(&output.shapes, "Floating panels")[0].y;
        let (glows, held) = drag(&mut page, floating - size);
        assert_eq!(glows, 0);
        assert!(held.is_some_and(|(part, size)| part.is_some() && size != 1.0), "{held:?}: shown as it goes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window has the very colour the row has on its card, and nothing on it but the slider.
    #[test]
    fn a_held_slider_s_window_is_the_colour_of_its_row_with_no_bar_on_it() {
        let (mut page, _, along, dir) = sizing("size-colour");
        let row = panel::laid_over(argb(super::ACTIONS_GROUP), panel::opaque(panel::frost_now(&page.ctx)));
        held_frame(&mut page, moved(along(90.0)));
        held_frame(&mut page, pressed(along(90.0), true));
        for percent in [95.0, 100.0] {
            held_frame(&mut page, moved(along(percent)));
        }
        for _ in 0..60 {
            held_frame(&mut page, |_| Vec::new());
        }
        let (_, mut output, _) = held_output(&mut page, |_| Vec::new());
        output.textures_delta.clear();
        let fills: Vec<(Rect, Color32)> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.blur_width == 0.0 => Some((r.rect, r.fill)),
                _ => None,
            })
            .collect();
        let tall = super::SLIDE_HEIGHT + super::HELD_ROOM * 2.0;
        let window = fills.iter().find(|(rect, _)| (rect.height() - tall).abs() < 0.01).unwrap();
        assert_eq!(window.1, row);
        assert!(!fills.iter().any(|(rect, _)| rect.size() == vec2(40.0, 4.0)), "a bar on it");
        // on the canvas, each pixel behind it as the panel's own frost and the card lie over that
        let frost = Color32::from_rgba_unmultiplied(0x1E, 0x1E, 0x1E, 0xDE);
        for (behind, shown) in [([255, 255, 255], 0x2F), ([0, 0, 0], 0x16), ([128, 128, 128], 0x23)] {
            let [r, g, b] = behind;
            let over = panel::laid_over(frost, Color32::from_rgb(r, g, b));
            assert_eq!(over.r(), ((0x1E * 0xDE + u32::from(r) * 0x21) as f32 / 255.0).round() as u8);
            assert!(panel::laid_over(argb(super::ACTIONS_GROUP), over).r().abs_diff(shown) <= 1, "{behind:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_held_slider_s_window_is_round_its_row_and_whole_on_the_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let row = Rect::from_min_size(pos2(200.0, 200.0), vec2(300.0, 63.0));
        let window = held_window(row, screen);
        assert_eq!(window, Rect::from_min_max(pos2(192.0, 192.0), pos2(508.0, 271.0)));
        for at in [pos2(0.0, 0.0), pos2(700.0, 540.0), pos2(-150.0, 590.0)] {
            let window = held_window(Rect::from_min_size(at, row.size()), screen);
            assert!(screen.shrink(HELD_INSET - 0.01).contains_rect(window), "{at:?}: {window:?}");
        }
    }

    #[test]
    fn the_colour_wheel_stays_in_the_window_and_points_at_its_swatch() {
        let size = vec2(260.0, 367.0);
        for screen in [vec2(480.0, 480.0), vec2(640.0, 480.0), vec2(1440.0, 900.0)] {
            // (a window whose content starts under a title bar of its own)
            let screen = Rect::from_min_size(pos2(0.0, 32.0), screen);
            for x in [60.0, 240.0, screen.right() - 40.0] {
                for y in [60.0, screen.center().y, screen.bottom() - 40.0] {
                    let swatch = Rect::from_center_size(pos2(x, y), vec2(28.0, 28.0));
                    let (rect, tip, below) = wheel_place(swatch, size, screen);
                    assert!(screen.contains_rect(rect), "{screen:?} {swatch:?} {rect:?}");
                    if tip.is_finite() {
                        assert!(!rect.intersects(swatch.shrink(0.5)), "{swatch:?} {rect:?}");
                        assert!((tip - swatch.center().x).abs() < 30.0, "{swatch:?} {tip}");
                        let edge = if below { rect.bottom() - swatch.top() } else { rect.top() - swatch.bottom() };
                        assert!(edge.abs() < 0.5, "{swatch:?} {rect:?}");
                    }
                }
            }
        }
    }

    /// A card in each state one can be in, its settings folded and unfolded, as pictures
    /// (`PROCRAFT_DUMP`, a folder), dark and light.
    #[test]
    #[ignore]
    fn dump_plugin_cards() {
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let (page, _, dir) = with_look("card-dump");
        let real = page.list().into_iter().find(|p| p.id == LOOK).unwrap();
        let state = |name: &str, on: bool, problem: Option<&str>| PluginInfo {
            id: name.to_owned(),
            name: name.to_owned(),
            on_key: name.to_owned(),
            on,
            problem: problem.map(str::to_owned),
            ..real.clone()
        };
        let held = "Restricted mode is on, so community plugins don't run. Turn it off at the top of this page to use this one.";
        let cards = [
            state("On, with settings", true, None),
            state("Off, with settings", false, None),
            PluginInfo {
                controls: Vec::new(),
                top: Vec::new(),
                features: Vec::new(),
                actions: Vec::new(),
                ..state("On, no settings", true, None)
            },
            state("Broken", false, Some("It stopped: it ran out of steps.")),
            PluginInfo { held_back: true, ..state("Held back", false, Some(held)) },
            state("One with a very long name that goes on well past the end of its card", true, None),
        ];
        let extra = store_pages::CardExtra { byline: "Version 1.2.2 by bearinmindcat".into(), ..Default::default() };
        let screen = vec2(ACTIONS_WIDTH + 40.0, 2100.0);
        for (look_name, light) in [("dark", false), ("light", true)] {
            for open in [false, true] {
                crate::look::set_light(light);
                let ctx = egui::Context::default();
                crate::look::install_fonts(&ctx);
                ctx.set_pixels_per_point(2.0);
                let (mut look, mut folds) = (Look::default(), Folds::default());
                if open {
                    folds.unfold("On, with settings");
                }
                let (mut textures, mut shapes) = (Textures::new(), Vec::new());
                for i in 0..4 {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                        time: Some(f64::from(i)),
                        ..RawInput::default()
                    };
                    let mut output = ctx.clone().run_ui(raw, |ui| {
                        let list = Rect::from_min_size(pos2(20.0, 20.0), vec2(ACTIONS_WIDTH - 24.0, screen.y));
                        ui.painter().rect_filled(Rect::EVERYTHING, 0, panel::opaque(panel::frost_now(ui.ctx())));
                        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, GROUP_GAP);
                            for (g, plugin) in cards.iter().enumerate() {
                                plugin_card(
                                    ui,
                                    &mut look,
                                    &mut folds,
                                    plugin,
                                    g,
                                    &page.prefs.plugins,
                                    &mut None,
                                    &mut None,
                                    &mut None,
                                    &mut Asked::default(),
                                    &mut None,
                                    &mut None,
                                    &extra,
                                );
                            }
                        });
                    });
                    keep_textures(&mut textures, &mut output);
                    shapes = output.shapes;
                }
                let name = format!("cards-desktop-{look_name}-{}.png", if open { "open" } else { "folded" });
                let path = std::path::Path::new(&out).join(name);
                drawn_picture(&gpu, &ctx, shapes, &textures, screen, light).save(&path).unwrap();
            }
        }
        crate::look::set_light(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Interface look's card and the colour wheel over it, as pictures (`PROCRAFT_DUMP`, a folder):
    /// dark, light and in the smallest window, `PROCRAFT_DUMP_NAME` before each one's name.
    #[test]
    #[ignore]
    fn dump_interface_look_colours() {
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let first = std::env::var("PROCRAFT_DUMP_NAME").unwrap_or_default();
        let (mut page, palettes, dir) = with_look("wheel-dump");
        for switch in ["slider_look", "canvas_surround", "coloured_previews", "own_colour", "slider_coloured"] {
            page.prefs.plugins.set_switch(format!("{LOOK}.{switch}"), true);
        }
        let card = ("card", vec2(ACTIONS_WIDTH + 200.0, 1500.0), 0.0, None);
        let wide = ("wheel", vec2(1000.0, 900.0), 180.0, Some("Colour"));
        let narrow = ("wheel-narrow", vec2(ACTIONS_WIDTH + 110.0, 480.0), 260.0, Some("Colour"));
        for (look, light) in [("dark", false), ("light", true)] {
            for (name, screen, up, opened) in [card, wide, narrow] {
                crate::look::set_light(light);
                page.look = Look::default();
                page.actions.colouring = None;
                let ctx = egui::Context::default();
                crate::look::install_fonts(&ctx);
                ctx.set_pixels_per_point(2.0);
                let (mut textures, mut shapes) = (Textures::new(), Vec::new());
                let mut steps = vec![Vec::new(), Vec::new()];
                let mut asked = opened;
                while !steps.is_empty() {
                    let (_, mut output) = wheel_frame(&mut page, &ctx, &palettes, (screen, up), steps.remove(0));
                    keep_textures(&mut textures, &mut output);
                    shapes = output.shapes;
                    if steps.is_empty()
                        && let Some(at) = asked.take().and_then(|words| drawn_all(&shapes, words).first().copied())
                    {
                        steps.extend([vec![Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]]);
                        steps.extend([Vec::new(), Vec::new(), Vec::new()]);
                    }
                }
                let path = std::path::Path::new(&out).join(format!("{first}desktop-{name}-{look}.png"));
                drawn_picture(&gpu, &ctx, shapes, &textures, screen, light).save(&path).unwrap();
                println!("{}", path.display());
            }
        }
        crate::look::set_light(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The interface's size dragged down with its slider in its window, and that let go, as pictures
    /// (`PROCRAFT_DUMP`, a folder), dark and light; and what a frame of it costs.
    #[test]
    #[ignore]
    fn dump_a_held_size() {
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        for (look, light) in [("dark", false), ("light", true)] {
            crate::look::set_light(light);
            let (mut page, _, along, dir) = sizing("size-dump");
            // (from its first frame, for the textures)
            page.ctx = egui::Context::default();
            crate::look::install_fonts(&page.ctx);
            page.look = Look::default();
            let mut textures = Textures::new();
            let mut save = |page: &mut Page, name: &str, events: Vec<Event>, frames: usize| {
                let mut events = Some(events);
                let mut took = Vec::new();
                let mut shapes = Vec::new();
                for _ in 0..frames {
                    let now = events.take().unwrap_or_default();
                    let start = Instant::now();
                    let (_, mut output, _) = held_output(page, |zoom| {
                        let at = |p: Pos2| (p.to_vec2() / zoom).to_pos2();
                        let put = |e: &Event| match e {
                            Event::PointerMoved(p) => Event::PointerMoved(at(*p)),
                            Event::PointerButton { pos, pressed, .. } => press(at(*pos), *pressed),
                            other => other.clone(),
                        };
                        now.iter().map(put).collect()
                    });
                    took.push(start.elapsed().as_secs_f32() * 1000.0);
                    keep_textures(&mut textures, &mut output);
                    shapes = output.shapes;
                }
                took.sort_by(f32::total_cmp);
                println!(
                    "held {name} {look}: a frame {:.1} ms, the slowest {:.1}",
                    took[took.len() / 2],
                    took[took.len() - 1]
                );
                let screen = vec2(1200.0, 1600.0) / page.ctx.zoom_factor();
                let path = std::path::Path::new(&out).join(format!("after-desktop-held-{name}-{look}.png"));
                drawn_picture(&gpu, &page.ctx, shapes, &textures, screen, light).save(&path).unwrap();
            };
            save(&mut page, "0", vec![Event::PointerMoved(along(100.0))], 3);
            save(&mut page, "1-taken", vec![press(along(100.0), true)], 20);
            save(&mut page, "2-small", vec![Event::PointerMoved(along(78.0))], 40);
            save(&mut page, "3-let-go", vec![press(along(78.0), false)], 40);
            let _ = std::fs::remove_dir_all(&dir);
        }
        crate::look::set_light(false);
    }

    /// The textures the frames of a context made, in their order.
    type Textures = Vec<(egui::TextureId, egui::epaint::ImageDelta)>;

    /// `textures` with those the frame of `output` made.
    fn keep_textures(textures: &mut Textures, output: &mut egui::FullOutput) {
        for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
            textures.extend(deltas.into_iter().map(|delta| (id, delta)));
        }
        output.textures_delta.clear();
    }

    /// What `ctx` drew (`shapes`, with every texture its frames made) as a picture of a window `screen`
    /// big, on a panel's own fill.
    fn drawn_picture(
        gpu: &procraft_gpu::Gpu,
        ctx: &egui::Context,
        shapes: Vec<egui::epaint::ClippedShape>,
        textures: &Textures,
        screen: egui::Vec2,
        light: bool,
    ) -> image::RgbaImage {
        use procraft_gpu::wgpu;
        let scale = ctx.pixels_per_point();
        // on a panel's own fill
        let grey = if light { 0.9 } else { 0.118 };
        let panel = wgpu::Color { r: grey, g: grey, b: grey, a: 1.0 };
        let size = [(screen.x * scale) as u32, (screen.y * scale) as u32];
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("store"),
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
        let jobs = ctx.tessellate(shapes, scale);
        let target_size = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale };
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("store") });
        let uploads = renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &target_size);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("store"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(panel), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &target_size);
        }
        gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
        let pixels = procraft_gpu::read_texture(gpu, &target, size[0], size[1]).unwrap();
        image::RgbaImage::from_raw(size[0], size[1], pixels).unwrap()
    }

    #[test]
    #[ignore]
    fn dump_plugin_store_pages() {
        #[derive(Clone, Copy, PartialEq)]
        enum Shot {
            Tab,
            List,
            Page,
        }
        let Ok(out) = std::env::var("PROCRAFT_DUMP") else { return };
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let dir = std::env::temp_dir().join(format!("procraft-actions-store-dump-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::new();
        page.prefs.plugins = Plugins::with_bundled(dir.join("plugins").to_string_lossy().into_owned());
        page.actions.store.folder = Some(dir.join("plugin-store"));
        let served = store_served(&dir);
        // beside it, three in folders of the list's own repository
        let entry = |id: &str, name: &str, says: &str, folder: &str| {
            format!(
                r#"{{"id": "{id}", "name": "{name}", "author": "Jane Doe", "authorUrl": "https://github.com/jane",
                "description": "{says}", "folder": "{folder}", "apps": ["procraft"]}}"#
            )
        };
        let folders = [
            entry(
                "org.example.wheel",
                "Colour Wheel",
                "Two more wheels to pick a colour from, and the last ones used.",
                "wheel",
            ),
            entry(
                "org.example.radial",
                "Radial Lines",
                "Draws the same line round a centre, as many times as you say.",
                "radial",
            ),
            entry("org.example.plain", "Plain Words", "Only its words.", "plain"),
        ];
        let list = format!(
            r#"{{"folders": [{}], "plugins": [{{"id": "org.example.plugin", "name": "A plugin", "author": "Someone",
            "description": "Changes the app.", "repo": "example/plugin", "apps": ["procraft"]}}]}}"#,
            folders.join(",")
        );
        let stats = r#"{"plugins": {"org.example.plugin": {"downloads": 4321, "updated": "2026-12-01T10:00:00Z"},
            "org.example.wheel": {"downloads": 9120, "latest": "1.1.24", "updated": "2026-12-18T10:00:00Z"},
            "org.example.radial": {"downloads": 812, "latest": "1.0.2", "updated": "2026-11-02T10:00:00Z"},
            "org.example.plain": {"downloads": 40, "latest": "1.0.0", "updated": "2026-10-02T10:00:00Z"}}}"#;
        crate::store_net::fixture::add_path(&served.web, "/plugins.json", list.into_bytes());
        crate::store_net::fixture::add_path(&served.web, "/stats.json", stats.as_bytes().to_vec());
        let own_list = format!(
            r#"{{"plugins": [], "folders": [{}, {}]}}"#,
            entry("io.github.artcraftandroid.brush-extras", "Brush extras", "More for every brush.", "own1"),
            entry("io.github.artcraftandroid.ibis-brushes", "Ibis brushes", "More brushes.", "own2"),
        );
        let own_stats = r#"{"plugins": {
            "io.github.artcraftandroid.brush-extras": {"downloads": 21, "latest": "0.0.1", "updated": "2026-12-18T10:00:00Z"},
            "io.github.artcraftandroid.ibis-brushes": {"downloads": 34, "latest": "0.0.1", "updated": "2026-12-18T10:00:00Z"}}}"#;
        for folder in ["own1", "own2"] {
            let at = format!("/raw/example/list/HEAD/plugins/{folder}");
            crate::store_net::fixture::add_path(&served.web, &format!("{at}/1.png"), shot([255, 180, 40]));
            let readme = b"# What it adds\n\nWords.\n\n![The panel](1.png)".to_vec();
            crate::store_net::fixture::add_path(&served.web, &format!("{at}/README.md"), readme);
        }
        let web = served.web.clone();
        page.actions.store.sources = Some(served);
        let every_kind = "# Grid tools\n\nLays a **grid** over the canvas, *as fine as you like*, with `snap` on. See \
            [the guide](https://example.com/guide) or https://example.com/more.\n\n<!-- pictures -->\n\n![The grid over a canvas](shots/1.png)\n\n\
            ![The same with its lines wider](shots/1.png)\n\n<!-- /pictures -->\n\n\
            ## What it adds\n\n- **Grids**: square and isometric, drawn with `grid.draw`\n  - each with a colour of its own, which it keeps for the next \
            canvas you open with it\n    - and a **width**\n- [Rulers](https://example.com/rulers)\n\n1. Turn it on\n2. Pick a grid\n\n\
            **Move one**\n1. Hold a line until it lifts\n2. Drag it\n\n### In its files\n\n> A grid is kept with its canvas, so it is there again the next time you open it, on any \
            device.\n\n```\n{\n  \"grid\": \"square\",\n  \"size\": 64\n}\n```\n\n---\n\n| Grid | Lines |\n|---|---|\n| Square | 64 |\n\n\
            Made with care.";
        let at = "/raw/example/plugin/HEAD/README.md";
        crate::store_net::fixture::add_path(&web, at, every_kind.as_bytes().to_vec());
        // a plugin the app comes with removed, to show it in Browse; one from the store installed
        if let Some(last) = page.list().into_iter().rfind(|p| p.id != "org.example.plugin") {
            assert!(page.prefs.plugins.remove(last.id.clone()).is_some());
        }
        let shots = [
            ("plugins-tab", Shot::Tab),
            ("browse", Shot::List),
            ("browse-narrow", Shot::List),
            ("plugin-page-narrow", Shot::Page),
            ("plugin-page", Shot::Page),
        ];
        let looks = [("dark", false), ("light", true)];
        let looked = looks.into_iter().flat_map(|l| shots.map(|s| (l, s)));
        // the pages of two the app comes with, one with a README in its file and one without: not on
        // the list, then on it
        let own = ["own-1", "own-2", "own-1-listed", "own-2-listed"];
        let own = own.map(|name| (("dark", false), (name, Shot::Page)));
        let here = ["plugin-page-update", "plugin-page-installed"];
        let here = here.into_iter().flat_map(|name| looks.map(|look| (look, (name, Shot::Page))));
        for ((look, light), (name, shown)) in looked.chain(here).chain(own) {
            match name {
                "plugin-page-update" => assert_eq!(page.prefs.plugins.install(code_file_at("0.9.0", "[]")), None),
                "plugin-page-installed" => assert_eq!(page.prefs.plugins.install(code_file()), None),
                _ => {}
            }
            crate::look::set_light(light);
            // (a window as wide as the desktop app's, or a narrow one)
            let screen = if name.ends_with("narrow") { vec2(480.0, 900.0) } else { vec2(1440.0, 900.0) };
            let screen = if shown == Shot::Tab { STORE_SCREEN } else { screen };
            match shown {
                Shot::Tab => page.actions.store.close_window(),
                _ => page.actions.store.open_window(&Arc::clone(&page.prefs.plugins)),
            }
            if shown == Shot::List {
                frames_until(&mut page, "the list", |p| {
                    p.actions.store.list.as_ref().is_some_and(|l| !l.cards.is_empty())
                });
            }
            if shown == Shot::Page {
                let plugins = Arc::clone(&page.prefs.plugins);
                let ctx = page.ctx.clone();
                let listed = !name.starts_with("own") || name.ends_with("listed");
                if name == "own-1-listed" {
                    crate::store_net::fixture::add_path(&web, "/plugins.json", own_list.clone().into_bytes());
                    crate::store_net::fixture::add_path(&web, "/stats.json", own_stats.as_bytes().to_vec());
                    page.actions.store.refresh(&ctx, &plugins, true);
                    frames_until(&mut page, "the list again", |p| !p.actions.store.reading);
                }
                let id = match name.get(..5) {
                    Some("own-1") => "io.github.artcraftandroid.brush-extras",
                    Some("own-2") => "io.github.artcraftandroid.ibis-brushes",
                    _ => "org.example.plugin",
                };
                page.actions.store.open_page(&ctx, &plugins, id.to_owned());
                frames_until(&mut page, "the page", |p| {
                    p.actions.store.page.as_ref().is_some_and(|p| {
                        let shown = match name {
                            "plugin-page-update" => p.card.update,
                            "plugin-page-installed" => p.card.installed.is_some() && !p.card.update,
                            _ => true,
                        };
                        shown
                            && (!listed
                                || p.readme.iter().any(|b| matches!(b, procraft_core::ReadmeBlock::Picture { .. })))
                    })
                });
            }
            // drawn afresh at 2 pixels a point, keeping every texture the frames make (its fonts', and
            // its icons', made again for this context)
            let scale = 2.0;
            page.look = Look::default();
            let ctx = egui::Context::default();
            crate::look::install_fonts(&ctx);
            ctx.set_pixels_per_point(scale);
            let (mut textures, mut shapes) = (Textures::new(), Vec::new());
            // (its pictures too, read again for this context)
            page.actions.store.pictures = Default::default();
            let started = Instant::now();
            let mut still = 0;
            while still < 4 {
                page.time += 1.0 / 60.0;
                still = if page.actions.store.pictures.settled() { still + 1 } else { 0 };
                assert!(started.elapsed().as_secs() < 120, "its pictures never came");
                std::thread::sleep(std::time::Duration::from_millis(5));
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                    time: Some(page.time),
                    ..RawInput::default()
                };
                let Page { look, actions, prefs, .. } = &mut page;
                let mut output = ctx.clone().run_ui(raw, |ui| {
                    let plugins = Arc::clone(&prefs.plugins);
                    if shown == Shot::Tab {
                        let _ = actions.plugins_list(ui, look, plugin_list(), prefs);
                    }
                    actions.store_window(&ui.ctx().clone(), look, &plugins, false, &mut Vec::new());
                });
                keep_textures(&mut textures, &mut output);
                shapes = output.shapes;
            }
            // (whole: contrast is judged by these)
            assert!(shown == Shot::Tab || page.actions.store.window_whole(), "{name}");
            let picture = drawn_picture(&gpu, &ctx, shapes, &textures, screen, light);
            let (x, y) = (((body().left() - 8.0) * scale) as u32, ((body().top() - 8.0) * scale) as u32);
            let (w, h) = (((ACTIONS_WIDTH + 16.0) * scale) as u32, (1500.0 * scale) as u32);
            let shot =
                if shown == Shot::Tab { image::imageops::crop_imm(&picture, x, y, w, h).to_image() } else { picture };
            let path = std::path::Path::new(&out).join(format!("store-{name}-{look}.png"));
            shot.save(&path).unwrap();
            println!("{}", path.display());
        }
        crate::look::set_light(false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
