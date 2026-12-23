//! Every action of the app's by a name that never changes, for plugins (version 2) to list and run:
//! what the QuickMenu's buttons, the keyboard's shortcuts, the gestures and the menus do. A command
//! is done by each app exactly as its QuickMenu's button or its shortcut does it: the core queues it
//! ([`AppCommand`]) and the app takes the queue on its next turn
//! ([`crate::Plugins::take_commands`]), so nothing here knows how an app opens a panel or a tool.
//!
//! Names are only ever added. One renamed keeps its old name in [`ALIASES`]; `docs/plugins/
//! commands-1.txt` lists every name that has shipped, and a test fails if one stops resolving.

use serde_json::Value;

use crate::{KeyShortcut, QuickAction};

/// A command of the app's that a plugin ran, for the app to do as it does that button or key.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum AppCommand {
    /// What a QuickMenu button set to `action` does, pressed at window point (`x`, `y`) (where a
    /// layer is picked, for Layer Select).
    Quick { action: QuickAction, x: f32, y: f32 },
    /// What the keyboard shortcut does.
    Key { shortcut: KeyShortcut },
}

/// A command as [`crate::Plugins::commands`] lists it: its name, its words, the group it is listed
/// under, and the names of the arguments it takes.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CommandInfo {
    pub name: String,
    pub label: String,
    pub group: String,
    pub args: Vec<String>,
}

/// How a command of the app's is done.
#[derive(Clone, Copy)]
enum Route {
    Quick(QuickAction),
    /// A QuickMenu action done at a point: `x`, `y` in canvas pixels (the window's middle without).
    QuickAt(QuickAction),
    Key(KeyShortcut),
    /// The brush's size changed `by` (of the slider's whole run, -1 to 1).
    BrushSize,
    /// What is transformed moved a pixel: `dx`, `dy`, each -1, 0 or 1.
    Nudge,
    /// The view zoomed `by` times.
    Zoom,
    /// The view turned `degrees` clockwise.
    Turn,
    /// The view moved a step: `dx`, `dy`, each -1, 0 or 1.
    Pan,
}

impl Route {
    fn args(self) -> &'static [&'static str] {
        match self {
            Route::QuickAt(_) => &["x", "y"],
            Route::BrushSize | Route::Zoom => &["by"],
            Route::Turn => &["degrees"],
            Route::Nudge | Route::Pan => &["dx", "dy"],
            Route::Quick(_) | Route::Key(_) => &[],
        }
    }
}

struct Entry {
    name: &'static str,
    group: &'static str,
    /// Its words, where the QuickMenu's label for it isn't them.
    label: Option<&'static str>,
    route: Route,
}

const fn quick(name: &'static str, group: &'static str, action: QuickAction) -> Entry {
    Entry { name, group, label: None, route: Route::Quick(action) }
}

const fn key(name: &'static str, group: &'static str, label: &'static str, shortcut: KeyShortcut) -> Entry {
    Entry { name, group, label: Some(label), route: Route::Key(shortcut) }
}

const fn with(name: &'static str, group: &'static str, label: &'static str, route: Route) -> Entry {
    Entry { name, group, label: Some(label), route }
}

/// Every command of the app's, in the order they are listed. Never take one away or change what it
/// does: plugins run them by name.
const COMMANDS: &[Entry] = &[
    quick("edit.undo", crate::message!("Edit"), QuickAction::Undo),
    quick("edit.redo", crate::message!("Edit"), QuickAction::Redo),
    quick("edit.copy", crate::message!("Edit"), QuickAction::Copy),
    quick("edit.cut", crate::message!("Edit"), QuickAction::Cut),
    quick("edit.paste", crate::message!("Edit"), QuickAction::Paste),
    quick("edit.copy-canvas", crate::message!("Edit"), QuickAction::CopyCanvas),
    quick("edit.clipboard-menu", crate::message!("Edit"), QuickAction::CopyPasteMenu),
    key("selection.deselect", crate::message!("Selection"), crate::message!("Deselect"), KeyShortcut::Deselect),
    quick("selection.select-layer", crate::message!("Selection"), QuickAction::SelectLayer),
    quick("layer.new", crate::message!("Layers"), QuickAction::NewLayer),
    quick("layer.duplicate", crate::message!("Layers"), QuickAction::DuplicateLayer),
    quick("layer.delete", crate::message!("Layers"), QuickAction::DeleteLayer),
    quick("layer.merge-down", crate::message!("Layers"), QuickAction::MergeDown),
    quick("layer.clear", crate::message!("Layers"), QuickAction::ClearLayer),
    quick("layer.fill", crate::message!("Layers"), QuickAction::FillLayer),
    quick("layer.alpha-lock", crate::message!("Layers"), QuickAction::AlphaLock),
    quick("layer.visibility", crate::message!("Layers"), QuickAction::LayerVisibility),
    quick("layer.opacity", crate::message!("Layers"), QuickAction::LayerOpacity),
    quick("layer.solo", crate::message!("Layers"), QuickAction::Solo),
    with(
        "layer.select-at",
        crate::message!("Layers"),
        crate::message!("Layer Select"),
        Route::QuickAt(QuickAction::LayerSelect),
    ),
    quick("canvas.flip-horizontal", crate::message!("Canvas"), QuickAction::FlipHorizontal),
    quick("canvas.flip-vertical", crate::message!("Canvas"), QuickAction::FlipVertical),
    quick("tool.paint", crate::message!("Tools"), QuickAction::Paint),
    quick("tool.smudge", crate::message!("Tools"), QuickAction::Smudge),
    quick("tool.erase", crate::message!("Tools"), QuickAction::Erase),
    quick("tool.eyedropper", crate::message!("Tools"), QuickAction::Eyedropper),
    quick("tool.selection", crate::message!("Tools"), QuickAction::Selection),
    quick("tool.transform", crate::message!("Tools"), QuickAction::Transform),
    quick("tool.liquify", crate::message!("Tools"), QuickAction::Liquify),
    quick("tool.clone", crate::message!("Tools"), QuickAction::Clone),
    quick("tool.add-text", crate::message!("Tools"), QuickAction::AddText),
    quick("tool.recolor", crate::message!("Tools"), QuickAction::Recolor),
    quick("colour.previous", crate::message!("Colour"), QuickAction::SwapColors),
    key("colour.swap", crate::message!("Colour"), crate::message!("Swap the colours"), KeyShortcut::SwapColours),
    quick("brush.previous", crate::message!("Brush"), QuickAction::PreviousBrush),
    with("brush.size-by", crate::message!("Brush"), crate::message!("Brush size"), Route::BrushSize),
    quick("brush.scaling", crate::message!("Brush"), QuickAction::BrushScaling),
    quick("panel.layers", crate::message!("Panels"), QuickAction::Layers),
    quick("panel.colours", crate::message!("Panels"), QuickAction::Colors),
    quick("panel.brushes", crate::message!("Panels"), QuickAction::Brushes),
    quick("panel.adjustments", crate::message!("Panels"), QuickAction::Adjustments),
    key("panel.actions", crate::message!("Panels"), crate::message!("Actions"), KeyShortcut::Actions),
    key("panel.quickmenu", crate::message!("Panels"), crate::message!("QuickMenu"), KeyShortcut::QuickMenu),
    quick("view.fit", crate::message!("View"), QuickAction::FitCanvas),
    quick("view.actual-size", crate::message!("View"), QuickAction::ActualSize),
    quick("view.interface", crate::message!("View"), QuickAction::Interface),
    with("view.zoom", crate::message!("View"), crate::message!("Zoom"), Route::Zoom),
    with("view.turn", crate::message!("View"), crate::message!("Turn the canvas"), Route::Turn),
    with("view.pan", crate::message!("View"), crate::message!("Pan"), Route::Pan),
    key("view.grey", crate::message!("View"), crate::message!("Grey view"), KeyShortcut::GreyView),
    quick("view.project-canvas", crate::message!("View"), QuickAction::ProjectCanvas),
    quick("view.reference", crate::message!("View"), QuickAction::Reference),
    quick("guide.2d", crate::message!("Guides"), QuickAction::Guide2d),
    quick("guide.isometric", crate::message!("Guides"), QuickAction::GuideIsometric),
    quick("guide.perspective", crate::message!("Guides"), QuickAction::GuidePerspective),
    quick("guide.symmetry", crate::message!("Guides"), QuickAction::GuideSymmetry),
    quick("guide.drawing-assist", crate::message!("Guides"), QuickAction::DrawingAssist),
    quick("quickshape.toggle", crate::message!("QuickShape"), QuickAction::QuickshapeOn),
    quick("quickshape.last", crate::message!("QuickShape"), QuickAction::Quickshape),
    quick("animation.assist", crate::message!("Animation"), QuickAction::AnimationAssist),
    quick("animation.page-assist", crate::message!("Animation"), QuickAction::PageAssist),
    quick("animation.next-frame", crate::message!("Animation"), QuickAction::NextFrame),
    quick("animation.previous-frame", crate::message!("Animation"), QuickAction::PreviousFrame),
    quick("animation.onion-skin", crate::message!("Animation"), QuickAction::OnionSkin),
    quick("touch.single-move", crate::message!("Touch"), QuickAction::CompanionMove),
    quick("touch.single-zoom", crate::message!("Touch"), QuickAction::CompanionZoom),
    with("transform.nudge", crate::message!("Transform"), crate::message!("Move a pixel"), Route::Nudge),
    quick("adjust.bloom", crate::message!("Adjustments"), QuickAction::Bloom),
    quick("adjust.chromatic-aberration", crate::message!("Adjustments"), QuickAction::ChromaticAberration),
    quick("adjust.colour-balance", crate::message!("Adjustments"), QuickAction::ColorBalance),
    quick("adjust.curves", crate::message!("Adjustments"), QuickAction::Curves),
    quick("adjust.gaussian-blur", crate::message!("Adjustments"), QuickAction::GaussianBlur),
    quick("adjust.glitch", crate::message!("Adjustments"), QuickAction::Glitch),
    quick("adjust.gradient-map", crate::message!("Adjustments"), QuickAction::GradientMap),
    quick("adjust.halftone", crate::message!("Adjustments"), QuickAction::Halftone),
    quick("adjust.hsb", crate::message!("Adjustments"), QuickAction::Hsb),
    quick("adjust.motion-blur", crate::message!("Adjustments"), QuickAction::MotionBlur),
    quick("adjust.noise", crate::message!("Adjustments"), QuickAction::Noise),
    quick("adjust.perspective-blur", crate::message!("Adjustments"), QuickAction::PerspectiveBlur),
    quick("adjust.sharpen", crate::message!("Adjustments"), QuickAction::Sharpen),
];

/// Old names that still answer, each to the name it has now. None has been renamed yet.
const ALIASES: &[(&str, &str)] = &[];

/// The command `name` is now, if it was renamed.
fn current_name(name: &str) -> &str {
    ALIASES.iter().find(|(old, _)| *old == name).map_or(name, |(_, now)| now)
}

fn entry(name: &str) -> Option<&'static Entry> {
    let name = current_name(name);
    COMMANDS.iter().find(|e| e.name == name)
}

/// The app's commands, as listed.
pub(crate) fn app_commands() -> Vec<CommandInfo> {
    COMMANDS
        .iter()
        .map(|e| CommandInfo {
            name: e.name.to_owned(),
            label: e.label.map_or_else(
                || match e.route {
                    Route::Quick(action) | Route::QuickAt(action) => crate::quick_menu::quick_action_label(action),
                    _ => e.name.to_owned(),
                },
                str::to_owned,
            ),
            group: crate::tr(e.group).to_owned(),
            args: e.route.args().iter().map(|a| (*a).to_owned()).collect(),
        })
        .collect()
}

/// Whether `name` is one of the app's commands (or an old name of one).
pub(crate) fn is_app_command(name: &str) -> bool {
    entry(name).is_some()
}

/// The name of the app's command `command` is (the first listed that does it), and its arguments
/// as a plugin would give them (a point left out: it is the window's); none for one no name does.
pub(crate) fn named(command: &AppCommand) -> Option<(&'static str, Value)> {
    use serde_json::json;
    let (route, args) = match *command {
        AppCommand::Quick { action, .. } => {
            let e = COMMANDS.iter().find(|e| matches!(e.route, Route::Quick(a) | Route::QuickAt(a) if a == action))?;
            return Some((e.name, json!({})));
        }
        AppCommand::Key { shortcut } => match shortcut {
            KeyShortcut::BrushSize { by } => (Route::BrushSize, json!({ "by": by })),
            KeyShortcut::Nudge { dx, dy } => (Route::Nudge, json!({ "dx": dx, "dy": dy })),
            KeyShortcut::ZoomView { by } => (Route::Zoom, json!({ "by": by })),
            KeyShortcut::TurnView { by } => (Route::Turn, json!({ "degrees": by.to_degrees() })),
            KeyShortcut::PanView { dx, dy } => (Route::Pan, json!({ "dx": dx, "dy": dy })),
            _ => {
                // a key that does what a QuickMenu button does is that button's command
                let as_quick = key_as_quick(shortcut);
                let e = COMMANDS.iter().find(|e| match e.route {
                    Route::Key(k) => k == shortcut,
                    Route::Quick(a) | Route::QuickAt(a) => Some(a) == as_quick,
                    _ => false,
                })?;
                return Some((e.name, json!({})));
            }
        },
    };
    let kind = std::mem::discriminant(&route);
    COMMANDS.iter().find(|e| std::mem::discriminant(&e.route) == kind).map(|e| (e.name, args))
}

/// Whether `command` is done with Crop and Resize or the guide editor open: undo and redo (the
/// editor's own steps) and moving the view. Every other works on the artwork under the editor, or
/// opens something over it.
pub(crate) fn runs_in_editors(command: &AppCommand) -> bool {
    matches!(
        command,
        AppCommand::Quick {
            action: QuickAction::None
                | QuickAction::Undo
                | QuickAction::Redo
                | QuickAction::FitCanvas
                | QuickAction::ActualSize,
            ..
        } | AppCommand::Key {
            shortcut: KeyShortcut::Undo
                | KeyShortcut::Redo
                | KeyShortcut::ZoomView { .. }
                | KeyShortcut::TurnView { .. }
                | KeyShortcut::PanView { .. }
                | KeyShortcut::FitView
        }
    )
}

impl crate::CanvasSession {
    /// Whether the app does `command` now, however it was asked for (see [`runs_in_editors`]).
    pub(crate) fn takes_command(&self, command: &AppCommand) -> bool {
        runs_in_editors(command) || !self.shared.lock().editor_open()
    }
}

/// The QuickMenu action keyboard shortcut `shortcut` does too, if it has one.
fn key_as_quick(shortcut: KeyShortcut) -> Option<QuickAction> {
    Some(match shortcut {
        KeyShortcut::Undo => QuickAction::Undo,
        KeyShortcut::Redo => QuickAction::Redo,
        KeyShortcut::CopyLayer => QuickAction::Copy,
        KeyShortcut::CutLayer => QuickAction::Cut,
        KeyShortcut::Paste => QuickAction::Paste,
        KeyShortcut::Paint => QuickAction::Paint,
        KeyShortcut::Erase => QuickAction::Erase,
        KeyShortcut::Eyedropper => QuickAction::Eyedropper,
        KeyShortcut::Selection => QuickAction::Selection,
        KeyShortcut::Transform => QuickAction::Transform,
        KeyShortcut::HueSaturationBrightness => QuickAction::Hsb,
        KeyShortcut::Colours => QuickAction::Colors,
        KeyShortcut::Layers => QuickAction::Layers,
        KeyShortcut::DuplicateLayer => QuickAction::DuplicateLayer,
        KeyShortcut::Interface => QuickAction::Interface,
        KeyShortcut::ClearLayer => QuickAction::ClearLayer,
        KeyShortcut::CopyCanvas => QuickAction::CopyCanvas,
        KeyShortcut::ColourBalance => QuickAction::ColorBalance,
        KeyShortcut::PerspectiveGuide => QuickAction::GuidePerspective,
        _ => return None,
    })
}

/// Why a command couldn't be run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommandRefused {
    /// No command has that name.
    Unknown,
    /// An argument it needs is missing or isn't a number that makes sense.
    BadArguments,
}

/// A number argument `name` of `args`, if it is one.
fn number(args: &Value, name: &str) -> Option<f32> {
    let n = args.get(name)?.as_f64()?;
    (n.is_finite() && n.abs() < 1e9).then_some(n as f32)
}

/// A step argument: -1, 0 or 1 (missing: 0).
fn step(args: &Value, name: &str) -> Result<f32, CommandRefused> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(0.0),
        Some(_) => number(args, name).map(|n| n.round().clamp(-1.0, 1.0)).ok_or(CommandRefused::BadArguments),
    }
}

/// The app's command `name` with `args`, as the app does it. `at` turns a point in canvas pixels into
/// one in the window (none: there is no artwork open, or the point isn't on the window), and
/// `middle` is the window's middle.
pub(crate) fn resolve(
    name: &str,
    args: &Value,
    at: &dyn Fn(f32, f32) -> Option<(f32, f32)>,
    middle: (f32, f32),
) -> Result<AppCommand, CommandRefused> {
    let e = entry(name).ok_or(CommandRefused::Unknown)?;
    Ok(match e.route {
        Route::Quick(action) => AppCommand::Quick { action, x: middle.0, y: middle.1 },
        Route::QuickAt(action) => {
            let (x, y) = match (args.get("x"), args.get("y")) {
                (None, None) => middle,
                _ => {
                    let (x, y) = number(args, "x").zip(number(args, "y")).ok_or(CommandRefused::BadArguments)?;
                    at(x, y).unwrap_or(middle)
                }
            };
            AppCommand::Quick { action, x, y }
        }
        Route::Key(shortcut) => AppCommand::Key { shortcut },
        Route::BrushSize => {
            let by = number(args, "by").ok_or(CommandRefused::BadArguments)?;
            AppCommand::Key { shortcut: KeyShortcut::BrushSize { by: by.clamp(-1.0, 1.0) } }
        }
        Route::Nudge => {
            AppCommand::Key { shortcut: KeyShortcut::Nudge { dx: step(args, "dx")?, dy: step(args, "dy")? } }
        }
        Route::Zoom => {
            let by = number(args, "by").filter(|by| *by > 0.0).ok_or(CommandRefused::BadArguments)?;
            AppCommand::Key { shortcut: KeyShortcut::ZoomView { by: by.clamp(1.0 / 64.0, 64.0) } }
        }
        Route::Turn => {
            let degrees = number(args, "degrees").ok_or(CommandRefused::BadArguments)?;
            AppCommand::Key { shortcut: KeyShortcut::TurnView { by: degrees.clamp(-360.0, 360.0).to_radians() } }
        }
        Route::Pan => {
            AppCommand::Key { shortcut: KeyShortcut::PanView { dx: step(args, "dx")?, dy: step(args, "dy")? } }
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn none(_: f32, _: f32) -> Option<(f32, f32)> {
        None
    }

    #[test]
    fn every_command_has_a_name_of_its_own_and_words() {
        let listed = app_commands();
        let mut names: Vec<&str> = listed.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), listed.len(), "a name used twice");
        for c in &listed {
            let plain = c.name.split('.').count() == 2
                && c.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
            assert!(plain, "{}", c.name);
            assert!(!c.label.is_empty() && c.label != c.name, "{}", c.name);
        }
    }

    #[test]
    fn every_quickmenu_action_is_a_command() {
        let listed: Vec<QuickAction> = crate::quick_menu::quick_actions_listed()
            .into_iter()
            .flatten()
            .chain(crate::quick_menu::quick_adjustments_listed())
            .filter(|a| *a != QuickAction::None)
            .collect();
        for action in listed {
            let found = COMMANDS.iter().any(|e| matches!(e.route, Route::Quick(a) | Route::QuickAt(a) if a == action));
            assert!(found, "{action:?} has no command");
        }
    }

    /// The names that have shipped, which must go on answering.
    fn shipped() -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plugins/commands-1.txt");
        let text = std::fs::read_to_string(path).unwrap();
        text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_owned).collect()
    }

    #[test]
    fn every_name_that_has_shipped_still_answers() {
        let shipped = shipped();
        assert!(shipped.len() >= COMMANDS.len(), "commands-1.txt lists every command: add the new ones to it");
        for name in &shipped {
            assert!(is_app_command(name), "{name} shipped and no longer answers: keep it, or alias it");
        }
        for e in COMMANDS {
            assert!(shipped.iter().any(|s| s == e.name), "{} is missing from commands-1.txt", e.name);
        }
    }

    #[test]
    fn a_command_the_app_does_is_named_as_plugins_run_it() {
        let middle = (400.0, 300.0);
        for e in COMMANDS {
            let args = match e.route {
                Route::BrushSize | Route::Zoom => json!({ "by": 0.5 }),
                Route::Turn => json!({ "degrees": 90.0 }),
                Route::Nudge | Route::Pan => json!({ "dx": 1.0, "dy": -1.0 }),
                _ => json!({}),
            };
            let command = resolve(e.name, &args, &none, middle).unwrap();
            let (name, named_args) = named(&command).unwrap();
            // the same command, if by its first name (a turn by about the same degrees)
            if matches!(e.route, Route::Turn) {
                assert!((named_args["degrees"].as_f64().unwrap() - 90.0).abs() < 1e-3);
            } else {
                assert_eq!(resolve(name, &named_args, &none, middle).unwrap(), command, "{}", e.name);
            }
        }
        // every key is a command: its own, or the QuickMenu button's it does too
        let keys = [
            KeyShortcut::Undo,
            KeyShortcut::Redo,
            KeyShortcut::CopyLayer,
            KeyShortcut::CutLayer,
            KeyShortcut::Paste,
            KeyShortcut::Paint,
            KeyShortcut::Erase,
            KeyShortcut::Eyedropper,
            KeyShortcut::Selection,
            KeyShortcut::Transform,
            KeyShortcut::HueSaturationBrightness,
            KeyShortcut::Colours,
            KeyShortcut::Actions,
            KeyShortcut::Layers,
            KeyShortcut::SwapColours,
            KeyShortcut::Deselect,
            KeyShortcut::DuplicateLayer,
            KeyShortcut::Interface,
            KeyShortcut::ClearLayer,
            KeyShortcut::CopyCanvas,
            KeyShortcut::ColourBalance,
            KeyShortcut::PerspectiveGuide,
            KeyShortcut::QuickMenu,
            KeyShortcut::GreyView,
        ];
        for shortcut in keys {
            assert!(named(&AppCommand::Key { shortcut }).is_some(), "{shortcut:?}");
        }
        assert_eq!(named(&AppCommand::Key { shortcut: KeyShortcut::Undo }).map(|n| n.0), Some("edit.undo"));
    }

    #[test]
    fn a_command_is_done_as_its_button_or_key_does_it() {
        let middle = (400.0, 300.0);
        let run = |name: &str, args: Value| resolve(name, &args, &none, middle);
        assert_eq!(
            run("layer.new", json!({})),
            Ok(AppCommand::Quick { action: QuickAction::NewLayer, x: 400.0, y: 300.0 })
        );
        assert_eq!(run("selection.deselect", json!(null)), Ok(AppCommand::Key { shortcut: KeyShortcut::Deselect }));
        assert_eq!(
            run("brush.size-by", json!({ "by": 0.1 })),
            Ok(AppCommand::Key { shortcut: KeyShortcut::BrushSize { by: 0.1 } })
        );
        assert_eq!(
            run("transform.nudge", json!({ "dx": 3, "dy": -0.4 })),
            Ok(AppCommand::Key { shortcut: KeyShortcut::Nudge { dx: 1.0, dy: 0.0 } })
        );
        let turned = run("view.turn", json!({ "degrees": 90 }));
        assert!(
            matches!(turned, Ok(AppCommand::Key { shortcut: KeyShortcut::TurnView { by } }) if (by - std::f32::consts::FRAC_PI_2).abs() < 1e-6)
        );
        // a point on the canvas goes where the window shows it
        let at = |x: f32, y: f32| Some((x * 2.0, y * 2.0));
        assert_eq!(
            resolve("layer.select-at", &json!({ "x": 10, "y": 20 }), &at, middle),
            Ok(AppCommand::Quick { action: QuickAction::LayerSelect, x: 20.0, y: 40.0 })
        );
        // what makes no sense, or isn't there
        assert_eq!(run("brush.size-by", json!({})), Err(CommandRefused::BadArguments));
        assert_eq!(run("view.zoom", json!({ "by": -2 })), Err(CommandRefused::BadArguments));
        assert_eq!(run("transform.nudge", json!({ "dx": "left" })), Err(CommandRefused::BadArguments));
        assert_eq!(run("layer.select-at", json!({ "x": 1 })), Err(CommandRefused::BadArguments));
        assert_eq!(run("layer.explode", json!({})), Err(CommandRefused::Unknown));
    }
}
