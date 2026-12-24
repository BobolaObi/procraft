//! Which plugins' settings are unfolded on their cards, and the foot each card has: its trash, its
//! switch and its gear.

use super::*;

/// How long a card's rows take to fold or unfold (seconds), as the bars do to hide and show.
const FOLD_S: f32 = 0.3;

/// A card's foot: how tall it is, and a button's side on it.
pub(super) const FOOT_HEIGHT: f32 = 50.0;
const FOOT_BUTTON: f32 = 44.0;

/// Whether `plugin` has anything of its own to unfold: settings, or something it does when tapped.
pub(super) fn has_settings(plugin: &PluginInfo) -> bool {
    !(plugin.controls.is_empty() && plugin.top.is_empty() && plugin.features.is_empty() && plugin.actions.is_empty())
}

/// Whether they can be unfolded now: while it is on, and nothing is the matter with it.
pub(super) fn can_open(plugin: &PluginInfo) -> bool {
    plugin.on && plugin.problem.is_none() && has_settings(plugin)
}

/// Which plugins' settings are unfolded: none at first, nor one just switched on.
#[derive(Default)]
pub(super) struct Folds {
    open: std::collections::HashSet<String>,
    /// What came under each feature while it was last on, by its switch's key: shown as it folds.
    under: std::collections::HashMap<String, procraft_core::PluginFeature>,
    /// The system asks for less motion: folded and unfolded at once.
    still: bool,
}

impl Folds {
    /// Whether `plugin`'s settings show.
    pub(super) fn shows(&self, plugin: &PluginInfo) -> bool {
        can_open(plugin) && self.open.contains(&plugin.id)
    }

    /// Its settings unfolded, or folded again; nothing while they can't be.
    pub(super) fn flip(&mut self, plugin: &PluginInfo) {
        self.still = crate::colour_drop::reduce_motion();
        if can_open(plugin) && !self.open.remove(&plugin.id) {
            self.open.insert(plugin.id.clone());
        }
    }

    /// Folded, as its switch is flipped.
    pub(super) fn fold(&mut self, id: &str) {
        self.still = crate::colour_drop::reduce_motion();
        self.open.remove(id);
    }

    /// Plugin `id`'s settings unfolded, and whatever folds from now on there at once: for tests.
    #[cfg(test)]
    pub(super) fn unfold(&mut self, id: &str) {
        self.still = true;
        self.open.insert(id.to_owned());
    }

    fn along(&self, ctx: &egui::Context, id: &str, shown: bool) -> f32 {
        let time = if self.still { 0.0 } else { FOLD_S };
        ctx.animate_bool_with_time_and_easing(
            Id::unique(("card fold", id)), // i18n: literal
            shown,
            time,
            crate::transform::ease_in_out,
        )
    }

    /// How much of `plugin`'s settings shows now (0 to 1).
    pub(super) fn of(&self, ctx: &egui::Context, plugin: &PluginInfo) -> f32 {
        self.along(ctx, &plugin.id, self.shows(plugin))
    }

    /// How much of what comes under `feature` shows now (0 to 1), and what that is: as it last was,
    /// while it folds away.
    pub(super) fn under(
        &self,
        ctx: &egui::Context,
        feature: &procraft_core::PluginFeature,
    ) -> (f32, procraft_core::PluginFeature) {
        let on = feature.control.on;
        let shown = self.along(ctx, &feature.control.key, on);
        let last = (!on).then(|| self.under.get(&feature.control.key)).flatten();
        (shown, last.unwrap_or(feature).clone())
    }

    /// Keeps what comes under each feature of `list` that is on.
    pub(super) fn follow(&mut self, list: &[PluginInfo]) {
        for feature in list.iter().flat_map(|p| &p.features).filter(|f| f.control.on) {
            if self.under.get(&feature.control.key) != Some(feature) {
                self.under.insert(feature.control.key.clone(), feature.clone());
            }
        }
    }
}

/// What on a card's foot was clicked.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Foot {
    Remove,
    Switch,
    Gear,
}

/// Where a foot in `row` has its trash, its switch and its gear.
pub(super) fn foot_places(row: Rect) -> [Rect; 3] {
    let button = vec2(FOOT_BUTTON, FOOT_BUTTON);
    let y = row.top();
    let gear = Rect::from_min_size(pos2(row.right() - 6.0 - FOOT_BUTTON, y), button);
    let switch = Rect::from_min_size(pos2(gear.left() - 75.0, y), vec2(75.0, FOOT_BUTTON));
    [Rect::from_min_size(pos2(row.left() + 6.0, y), button), switch, gear]
}

/// `plugin`'s foot in `row`, card `g` of the list, its gear in the accent while its settings are
/// `open`: what of it was clicked. Its switch is dimmed while Restricted mode keeps it off, its gear
/// while there is nothing to unfold (none for a plugin with no settings).
pub(super) fn card_foot(
    ui: &mut Ui,
    look: &mut Look,
    row: Rect,
    g: usize,
    plugin: &PluginInfo,
    open: bool,
) -> Option<Foot> {
    let [trash, switch, gear] = foot_places(row);
    let mut clicked = None;
    if plugin.source == PluginSource::File {
        look.icon(ui, &icons::TRASH, trash.center(), 24.0, argb(ACTIONS_ROW));
        let named = Named { label: tr("Remove"), tip: tr("Remove"), able: true, on: None };
        if named.button(ui, trash, (Foot::Remove, g)) {
            clicked = Some(Foot::Remove);
        }
    }
    let able = !plugin.held_back;
    ui.scope(|ui| {
        if !able {
            ui.multiply_opacity(0.4);
        }
        let at = pos2(switch.center().x - 63.0 / 2.0, switch.center().y - 14.0);
        crate::transform::switch(ui, at, plugin.on, &plugin.on_key);
    });
    // (why it can't be flipped, where it can't)
    let tip = match &plugin.problem {
        Some(problem) if !able => problem.as_str(),
        _ if plugin.on => tr("Turn off"),
        _ => tr("Turn on"),
    };
    let named = Named { label: &plugin.name, tip, able, on: Some(plugin.on) };
    if named.button(ui, switch, (Foot::Switch, g)) {
        clicked = Some(Foot::Switch);
    }
    if has_settings(plugin) {
        let able = can_open(plugin);
        let ink = if open { argb(pc::ACCENT) } else { argb(ACTIONS_ROW) };
        look.icon(ui, &icons::GEAR, gear.center(), 24.0, ink.gamma_multiply(if able { 1.0 } else { 0.4 }));
        let named = Named { label: tr("Settings"), tip: tr("Settings"), able, on: Some(open) };
        if named.button(ui, gear, (Foot::Gear, g)) {
            clicked = Some(Foot::Gear);
        }
    }
    clicked
}

/// A button drawn without words: what a screen reader calls it, what shows as the pointer rests on
/// it, whether it does anything now, and whether it is on, for one that goes on and off.
struct Named<'a> {
    label: &'a str,
    tip: &'a str,
    able: bool,
    on: Option<bool>,
}

impl Named<'_> {
    /// The button over `at`, told apart by `id`: whether it was clicked.
    fn button(&self, ui: &Ui, at: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
        let response = ui.interact(at, ui.scope_id().with(id), Sense::click());
        response.widget_info(|| match self.on {
            Some(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, self.able, on, self.label),
            None => egui::WidgetInfo::labeled(egui::Role::Button, self.able, self.label),
        });
        let clicked = response.clicked() && self.able;
        response.on_hover_ui(|ui| {
            ui.set_max_width(260.0);
            ui.label(egui::RichText::new(self.tip).font(Weight::Regular.font(13.0)));
        });
        clicked
    }
}
