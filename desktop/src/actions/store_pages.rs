//! The plugin store on the desktop's Plugins page (`docs/plugin-store.md`), as on the Android app:
//! Browse (a search, the order, which by whether they are installed, a card for each plugin, Install from URL) and a
//! plugin's page (what it is, Install, Update, its switch, Remove, what it can do, its README), over
//! the core's [`PluginRegistry`]. The calls that wait for the network are made on a thread of their
//! own, and the window is drawn again when one is done.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, Pos2, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use procraft_core::{
    PluginInfo, PluginOffer, PluginRegistry, PluginTurnedOff, Plugins, ReadmeBlock, RegistryCard, RegistryLine,
    RegistryList, RegistryOffer, RegistryPage, RegistryShow, RegistrySort, RegistrySources, plugin_byline,
    registry_show_names, registry_sort_names,
};

use super::store_pictures::{self, At, Pictures, Size};
use super::{
    ACTIONS_DISABLED, ACTIONS_GROUP, ACTIONS_ROW, ACTIONS_SEPARATOR, Act, Actions, GROUP_GAP, PLUGIN_INSET, Page,
    ROW_HEIGHT, SLIDE_VALUE, TAB_IDLE, Tapped,
};
use crate::look::{Look, TextLayout, Weight, argb, pc, text, text_width, wrapped, wrapped_labelled};
use crate::panel::PANEL_TITLE;
use crate::scroll::ScrollArea;
use procraft_core::tr;

/// A section's heading on the Plugins page, and the Community section's card into the store (its
/// Browse row and Check for updates).
pub(super) const SECTION_HEIGHT: f32 = 32.0;
pub(super) const BROWSE_HEIGHT: f32 = 52.0 + 1.0 + ROW_HEIGHT;
/// How tall the search over the installed plugins is, with the space under it.
pub(super) const PLUGIN_SEARCH_HEIGHT: f32 = 40.0 + 12.0;
/// The line with a plugin's version and author on its card.
pub(super) const PLUGIN_BYLINE: f32 = 20.0;

/// How tall the store's card is: with Update all under Check for updates, or without.
pub(super) fn browse_height(update_all: bool) -> f32 {
    if update_all { BROWSE_HEIGHT + 1.0 + ROW_HEIGHT } else { BROWSE_HEIGHT }
}

/// Whether the search over the installed plugins shows: there is more than one plugin to choose
/// from, or it has words in it.
pub(super) fn plugin_search_shows(plugins: usize, query: &str) -> bool {
    plugins > 1 || !query.trim().is_empty()
}

/// What an installed plugin's card has besides what the plugin says of itself.
#[derive(Clone, Debug, Default)]
pub(crate) struct CardExtra {
    /// "Version 1.2.0 · By Jane Doe".
    pub byline: String,
    /// Taken off the plugin list, with why.
    pub note: Option<String>,
    /// An update is known (and Restricted mode is off): its row.
    pub update: bool,
    /// A download is under way: the row says so and does nothing.
    pub busy: bool,
}

/// What a thread of the store's came back with.
enum Done {
    List(RegistryList),
    Page(String, Option<Box<RegistryPage>>),
    Offer(RegistryOffer),
    Checked(String, RegistryList),
    Updates(u32),
    /// Update all is done: what to tell.
    Updated(String),
    /// The job broke off (a panic, or no thread to run it on).
    Failed(Job),
}

/// A thread's job, as the page shows it while it is under way: what ends if it breaks off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    /// The list read again.
    Read,
    /// Check for updates.
    Check,
    /// A download for the import screen.
    Fetch,
    /// Update all.
    UpdateAll,
    /// A plugin's page read again, or the updates counted: nothing says it is under way.
    Quiet,
}

/// The plugin store's state on the desktop: the core's store (made the first time it is needed),
/// what Browse and a plugin's page show, and what the threads came back with.
#[derive(Default)]
pub(crate) struct StoreUi {
    registry: Option<Arc<PluginRegistry>>,
    /// Where the store keeps its files (the app's data folder's `plugin-store` unless set), and
    /// where it reads (GitHub unless set): tests set both.
    pub folder: Option<PathBuf>,
    pub sources: Option<RegistrySources>,
    pub list: Option<RegistryList>,
    pub query: String,
    pub page: Option<RegistryPage>,
    pub reading: bool,
    pub fetching: bool,
    pub url: String,
    pub updates: u32,
    pub choosing_sort: bool,
    /// Browse's Show choices are open under its row.
    pub choosing_show: bool,
    /// A plugin's page is over Browse: come back from it, the list is read as what is installed is now.
    away: bool,
    /// The plugin whose link was copied from its page, which then says so.
    pub copied: Option<String>,
    /// The pictures on the cards and on the page open.
    pub pictures: Pictures,
    /// The updates known have been counted, once the Plugins page first showed.
    pub counted: bool,
    /// The words typed in the search over the installed plugins.
    pub installed_query: String,
    /// The installed plugins with an update known, and the lines on those taken off the list (by id).
    pub update_ids: Vec<String>,
    pub notes: std::collections::HashMap<String, String>,
    /// The plugins (id and version) those were last read for.
    read_for: Vec<(String, String)>,
    /// Update all is under way.
    pub updating: bool,
    /// What was done to the plugins since the app last kept its settings (turned off, updated).
    kept: bool,
    done: Arc<Mutex<Vec<Done>>>,
    offered: Option<PluginOffer>,
    told: Option<String>,
    /// The plugins turned off as broken and told, their being off not yet kept.
    unkept: Vec<String>,
}

impl StoreUi {
    fn registry(&mut self, plugins: &Arc<Plugins>) -> Arc<PluginRegistry> {
        if let Some(registry) = &self.registry {
            return Arc::clone(registry);
        }
        let folder = self.folder.clone().unwrap_or_else(|| crate::files::app_dir().join("plugin-store"));
        let network = Arc::new(crate::store_net::CurlNetwork { work: folder.join("work") });
        let at = folder.to_string_lossy().into_owned();
        let registry = match self.sources.clone() {
            Some(sources) => PluginRegistry::reading_from(Arc::clone(plugins), at, network, sources),
            None => PluginRegistry::new(Arc::clone(plugins), at, network),
        };
        self.registry = Some(Arc::clone(&registry));
        registry
    }

    /// `job`, a `kind` of job, run on a thread of its own; the window drawn again once it is done.
    /// It always comes back with something, so nothing waits for it for good.
    fn spawn(
        &mut self,
        ctx: &egui::Context,
        plugins: &Arc<Plugins>,
        kind: Job,
        job: impl FnOnce(&PluginRegistry) -> Done + Send + 'static,
    ) {
        let registry = self.registry(plugins);
        let (done, ctx) = (Arc::clone(&self.done), ctx.clone());
        let started = std::thread::Builder::new().name("plugin-store".to_owned()).spawn(move || {
            // (the store's own locks are taken up again after a panic: see the core's `locked`)
            let came = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&registry)));
            done.lock().unwrap_or_else(|e| e.into_inner()).push(came.unwrap_or(Done::Failed(kind)));
            ctx.request_repaint();
        });
        if let Err(e) = started {
            log::warn!("the plugin store couldn't start a thread: {e}");
            self.done.lock().unwrap_or_else(|e| e.into_inner()).push(Done::Failed(kind));
        }
    }

    /// A job of `kind` broke off: what showed it as under way ends, and it is told if someone asked
    /// for it.
    fn failed(&mut self, kind: Job) {
        match kind {
            Job::Read | Job::Check => {
                self.reading = false;
                if kind == Job::Check {
                    self.tell(tr("Couldn't check for updates.").to_owned());
                }
                // (what it did before it broke off stands)
                self.turned_off();
            }
            Job::Fetch => {
                self.fetching = false;
                self.tell(tr("This plugin couldn't be downloaded.").to_owned());
            }
            Job::UpdateAll => {
                self.updating = false;
                self.kept = true;
                self.read_extras();
                self.tell(tr("The plugins couldn't be updated.").to_owned());
            }
            Job::Quiet => {}
        }
    }

    fn shown(&mut self, list: RegistryList) {
        self.query.clone_from(&list.query);
        self.updates = list.updates;
        self.list = Some(list);
        self.read_extras();
    }

    /// Which installed plugins have an update and which were taken off the list, as kept (quick).
    fn read_extras(&mut self) {
        let Some(registry) = &self.registry else { return };
        self.update_ids = registry.updates().into_iter().map(|u| u.id).collect();
        self.updates = u32::try_from(self.update_ids.len()).unwrap_or(u32::MAX);
        self.notes = registry.removed_notes().into_iter().map(|n| (n.id, n.text)).collect();
    }

    /// What `plugin`'s card has beside its own words; `restricted` while Restricted mode is on (the
    /// plugins from outside don't run then, and aren't updated).
    pub fn extra(&self, plugin: &PluginInfo, restricted: bool) -> CardExtra {
        CardExtra {
            byline: plugin_byline(plugin.version.clone(), plugin.publisher.clone()),
            note: self.notes.get(&plugin.id).cloned(),
            update: !restricted && self.update_ids.contains(&plugin.id),
            busy: self.fetching || self.updating,
        }
    }

    /// Whether the store's card has Update all.
    pub fn update_all_shows(&self, restricted: bool) -> bool {
        !restricted && !self.update_ids.is_empty()
    }

    /// Whether `plugin` shows for the search over the installed plugins.
    pub fn matches(&self, plugin: &PluginInfo) -> bool {
        procraft_core::plugin_matches(plugin.name.clone(), plugin.description.clone(), self.installed_query.clone())
    }

    /// The app has started: what the list kept says is broken is turned off (no network), and told.
    /// Whether anything was turned off (the settings are then kept). A test's page without a folder
    /// of its own reads none, rather than the app's.
    pub fn start(&mut self, plugins: &Arc<Plugins>) -> bool {
        if cfg!(test) && self.folder.is_none() {
            return false;
        }
        let off = self.registry(plugins).turn_off_broken();
        self.read_extras();
        if off.is_empty() {
            return false;
        }
        self.tell_off(off);
        true
    }

    /// `said` to be told, after what is waiting to be.
    fn tell(&mut self, said: String) {
        self.told = Some(match self.told.take() {
            Some(before) => format!("{before}\n{said}"),
            None => said,
        });
    }

    /// Whether plugins were turned off or updated since last asked: the settings are to be kept.
    pub fn take_kept(&mut self) -> bool {
        std::mem::take(&mut self.kept)
    }

    /// What a read of the list turned off as broken, told after what is waiting to be. Asked for
    /// here, not on the read's thread: the settings are kept right after, and that is then said
    /// ([`StoreUi::off_kept`]).
    fn turned_off(&mut self) {
        let off = self.registry.as_ref().map(|r| r.take_turned_off()).unwrap_or_default();
        if !off.is_empty() {
            self.kept = true;
            self.tell_off(off);
        }
    }

    fn tell_off(&mut self, off: Vec<PluginTurnedOff>) {
        self.unkept.extend(off.iter().map(|p| p.id.clone()));
        let said: Vec<String> = off.into_iter().map(|p| p.said).collect();
        self.tell(said.join("\n"));
    }

    /// The settings were kept: the plugins turned off as broken are off on the disk too, and done.
    pub fn off_kept(&mut self) {
        let ids = std::mem::take(&mut self.unkept);
        if let Some(registry) = self.registry.as_ref().filter(|_| !ids.is_empty()) {
            registry.off_kept(ids);
        }
    }

    /// The updates and notes read again once the plugins `installed` aren't those they were read
    /// for (one imported, updated or removed on the Plugins page).
    pub fn follow(&mut self, installed: &[PluginInfo]) {
        if installed.iter().map(|p| (&p.id, &p.version)).ne(self.read_for.iter().map(|(id, version)| (id, version))) {
            self.read_for = installed.iter().map(|p| (p.id.clone(), p.version.clone())).collect();
            self.read_extras();
        }
    }

    /// The pictures on the page shown: what came taken in, the next one asked for.
    fn poll_pictures(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        let registry = self.registry(plugins);
        self.pictures.poll(ctx, || registry);
    }

    /// What the threads came back with, taken in.
    pub fn poll(&mut self) {
        let came = std::mem::take(&mut *self.done.lock().unwrap_or_else(|e| e.into_inner()));
        for done in came {
            match done {
                Done::List(list) => {
                    self.reading = false;
                    self.shown(list);
                    self.turned_off();
                }
                Done::Page(id, page) => {
                    if self.page.as_ref().is_some_and(|p| p.card.id == id) {
                        self.page = page.map(|p| *p).or(self.page.take());
                    }
                }
                Done::Offer(offer) => {
                    self.fetching = false;
                    match offer.offer.refused {
                        Some(why) => self.told = Some(why),
                        None => self.offered = Some(offer.offer),
                    }
                }
                Done::Checked(said, list) => {
                    self.reading = false;
                    self.shown(list);
                    self.tell(said);
                    self.turned_off();
                }
                Done::Updates(n) => {
                    self.updates = n;
                    self.read_extras();
                }
                Done::Updated(said) => {
                    self.updating = false;
                    self.kept = true;
                    self.read_extras();
                    if let Some(list) = self.registry.as_ref().filter(|_| self.list.is_some()).map(|r| r.list()) {
                        self.shown(list);
                    }
                    self.tell(said);
                }
                Done::Failed(kind) => self.failed(kind),
            }
        }
    }

    /// Browse opened: the list kept at once, then read again if it's over an hour old.
    pub fn open(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        self.pictures.ask_again();
        let list = self.registry(plugins).list();
        self.shown(list);
        self.refresh(ctx, plugins, false);
    }

    pub fn refresh(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>, force: bool) {
        if !self.reading {
            self.reading = true;
            self.spawn(ctx, plugins, Job::Read, move |r| Done::List(r.refresh(force)));
        }
    }

    /// Check for updates: the list and the installed plugins' releases read again, and how many
    /// updates there are told.
    pub fn check_updates(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        if !self.reading {
            self.reading = true;
            self.spawn(ctx, plugins, Job::Check, |r| {
                let said = r.check_updates();
                Done::Checked(said, r.list())
            });
        }
    }

    /// The updates known, counted on a thread of its own, the first time the Plugins page shows
    /// (a test's page without a folder of its own reads none, rather than the app's).
    pub fn count_updates(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        if std::mem::replace(&mut self.counted, true) || (cfg!(test) && self.folder.is_none()) {
            return;
        }
        self.read_extras_of(plugins);
        self.spawn(ctx, plugins, Job::Quiet, |r| Done::Updates(r.updates_known()));
    }

    /// The updates and notes read, the store made first if need be.
    fn read_extras_of(&mut self, plugins: &Arc<Plugins>) {
        self.registry(plugins);
        self.read_extras();
    }

    /// Installed plugin `id`'s update downloaded, to be offered on the import screen.
    pub fn update(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>, id: String) {
        if !self.fetching && !self.updating {
            self.fetching = true;
            self.spawn(ctx, plugins, Job::Fetch, move |r| Done::Offer(r.offer_update(id)));
        }
    }

    /// Update all: every update known installed, one failing not stopping the rest; what was done
    /// and which failed is told.
    pub fn update_all(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        if !self.fetching && !self.updating {
            self.updating = true;
            self.spawn(ctx, plugins, Job::UpdateAll, |r| Done::Updated(r.update_all().said));
        }
    }

    pub fn search(&mut self, plugins: &Arc<Plugins>) {
        let query = self.query.clone();
        let list = self.registry(plugins).search(query);
        self.shown(list);
    }

    pub fn sort_by(&mut self, plugins: &Arc<Plugins>, sort: RegistrySort) {
        let list = self.registry(plugins).sort_by(sort);
        self.shown(list);
    }

    /// All the plugins, those installed or those not, until Browse is opened from the Plugins page
    /// again.
    pub fn show(&mut self, plugins: &Arc<Plugins>, show: RegistryShow) {
        let list = self.registry(plugins).show(show);
        self.shown(list);
    }

    /// Browse opened from the Plugins page: it starts with all of them.
    pub fn enter(&mut self, plugins: &Arc<Plugins>) {
        self.choosing_show = false;
        if self.list.is_some() {
            self.show(plugins, RegistryShow::All);
        }
    }

    /// Plugin `id`'s page: what is kept at once, then its release and README read again.
    pub fn open_page(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>, id: String) {
        self.pictures.leave_page();
        self.page = self.registry(plugins).page(id.clone());
        self.spawn(ctx, plugins, Job::Quiet, move |r| {
            let page = r.load_page(id.clone()).map(Box::new);
            Done::Page(id, page)
        });
    }

    /// A listed plugin's newest release downloaded, to be offered on the import screen.
    pub fn install(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>, id: String) {
        if !self.fetching {
            self.fetching = true;
            self.spawn(ctx, plugins, Job::Fetch, move |r| Done::Offer(r.offer(id)));
        }
    }

    /// What Install from URL was given, downloaded, to be offered on the import screen.
    pub fn install_url(&mut self, ctx: &egui::Context, plugins: &Arc<Plugins>) {
        if !self.fetching && !self.url.trim().is_empty() {
            self.fetching = true;
            let url = self.url.clone();
            self.spawn(ctx, plugins, Job::Fetch, move |r| Done::Offer(r.offer_url(url)));
        }
    }

    /// A download to ask about on the import screen, once.
    pub fn take_offer(&mut self) -> Option<PluginOffer> {
        self.offered.take()
    }

    /// What to tell (why a download can't come in, what Check for updates found), once.
    pub fn take_told(&mut self) -> Option<String> {
        self.told.take()
    }

    /// The import screen accepted the store's download: installed (off, unless an update of one on).
    pub fn accept(&mut self, plugins: &Arc<Plugins>) -> Option<String> {
        let said = self.registry(plugins).install();
        self.changed(plugins);
        said
    }

    pub fn decline(&mut self, plugins: &Arc<Plugins>) {
        self.registry(plugins).decline();
    }

    /// Plugin `id` removed: the store forgets where it came from.
    pub fn removed(&mut self, plugins: &Arc<Plugins>, id: String) {
        self.registry(plugins).forget(id);
        self.changed(plugins);
    }

    /// A plugin installed, turned on or off or removed: Browse and the page read again.
    pub fn changed(&mut self, plugins: &Arc<Plugins>) {
        if self.registry.is_none() {
            return;
        }
        let registry = self.registry(plugins);
        self.read_extras();
        if self.list.is_some() {
            self.shown(registry.list());
        }
        if let Some(id) = self.page.as_ref().map(|p| p.card.id.clone()) {
            self.page = registry.page(id).or(self.page.take());
        }
    }
}

/// The lines of a plugin's page under its name, in their order: each its label, what it says after
/// it, and the page that opens in the browser, if it opens one.
fn page_lines(page: &RegistryPage) -> Vec<(&str, &str, Option<&str>)> {
    fn line(line: &Option<RegistryLine>) -> Option<(&str, &str)> {
        line.as_ref().map(|l| (l.label.as_str(), l.value.as_str()))
    }
    let by = Some(("", page.card.author_line.as_str()));
    let lines = [
        (line(&page.version_line), None),
        (by, page.author_url.as_deref()),
        (line(&page.repo_line), page.repo_url.as_deref()),
        (line(&page.updated_line), page.updated_url.as_deref()),
    ];
    lines.into_iter().filter_map(|(said, url)| said.map(|(label, value)| (label, value, url))).collect()
}

/// A row of Browse's controls.
#[derive(Clone, Copy)]
enum Control {
    Sort,
    SortBy(RegistrySort),
    Show,
    ShowOnly(RegistryShow),
}

/// A section's heading (Installed plugins): bold, small, over its cards.
pub(super) fn section(ui: &mut Ui, title: &str) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), SECTION_HEIGHT), Sense::hover());
    text(
        ui.painter(),
        pos2(area.left() + 13.0, area.bottom() - 6.0),
        Align2::LEFT_BOTTOM,
        title,
        14.0,
        Weight::Bold,
        argb(PANEL_TITLE),
    );
}

/// A card of rows of blue words (red for Remove), a line between; which was clicked.
fn button_rows(ui: &mut Ui, rows: &[(&str, bool, bool)], id: &str) -> Option<usize> {
    let width = ui.available_width();
    let height = rows.len() as f32 * (ROW_HEIGHT + 1.0) - 1.0;
    let (area, _) = ui.allocate_exact_size(vec2(width, height.max(0.0)), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let mut clicked = None;
    for (i, (label, red, enabled)) in rows.iter().enumerate() {
        let top = area.top() + i as f32 * (ROW_HEIGHT + 1.0);
        if i > 0 {
            painter.rect_filled(
                Rect::from_min_size(pos2(area.left(), top - 1.0), vec2(width, 1.0)),
                0,
                argb(ACTIONS_SEPARATOR),
            );
        }
        let row = Rect::from_min_size(pos2(area.left(), top), vec2(width, ROW_HEIGHT));
        let ink = if !enabled {
            argb(ACTIONS_DISABLED)
        } else if *red {
            Color32::from_rgb(0xFF, 0x45, 0x3A)
        } else {
            argb(pc::ACCENT)
        };
        text(
            &painter,
            pos2(row.left() + PLUGIN_INSET, row.center().y),
            Align2::LEFT_CENTER,
            label,
            17.0,
            Weight::Regular,
            ink,
        );
        if *enabled && ui.interact(row, ui.scope_id().with((id, i)), Sense::click()).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The Community section's card into the store: Browse plugins (and the updates known), Check for
/// updates, and Update all while an update is known (not while Restricted mode is on, `restricted`).
/// Which was clicked: 0 Browse, 1 Check, 2 Update all.
pub(super) fn browse_card(ui: &mut Ui, look: &mut Look, store: &StoreUi, restricted: bool) -> Option<usize> {
    let width = ui.available_width();
    let all = store.update_all_shows(restricted);
    let (area, _) = ui.allocate_exact_size(vec2(width, browse_height(all)), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let browse = Rect::from_min_size(area.min, vec2(width, 52.0));
    text(
        &painter,
        pos2(browse.left() + PLUGIN_INSET, browse.center().y),
        Align2::LEFT_CENTER,
        tr("Browse plugins"),
        17.0,
        Weight::SemiBold,
        argb(PANEL_TITLE),
    );
    look.icon(ui, &crate::icons::CHEVRON_RIGHT, pos2(browse.right() - 22.0, browse.center().y), 20.0, argb(TAB_IDLE));
    if store.updates > 0 {
        let words = if store.updates == 1 {
            tr("1 update").to_owned()
        } else {
            procraft_core::trf("{0} updates", &[("0", &store.updates)])
        };
        text(
            &painter,
            pos2(browse.right() - 40.0, browse.center().y),
            Align2::RIGHT_CENTER,
            &words,
            15.0,
            Weight::Regular,
            argb(pc::ACCENT),
        );
    }
    painter.rect_filled(
        Rect::from_min_size(pos2(area.left(), browse.bottom()), vec2(width, 1.0)),
        0,
        argb(ACTIONS_SEPARATOR),
    );
    let check = Rect::from_min_size(pos2(area.left(), browse.bottom() + 1.0), vec2(width, ROW_HEIGHT));
    let words = if store.reading { tr("Checking…") } else { tr("Check for updates") };
    let ink = if store.reading { argb(ACTIONS_DISABLED) } else { argb(pc::ACCENT) };
    text(
        &painter,
        pos2(check.left() + PLUGIN_INSET, check.center().y),
        Align2::LEFT_CENTER,
        words,
        17.0,
        Weight::Regular,
        ink,
    );
    let busy = store.fetching || store.updating;
    let mut update_all = None;
    if all {
        let line = Rect::from_min_size(pos2(area.left(), check.bottom()), vec2(width, 1.0));
        painter.rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
        let row = Rect::from_min_size(pos2(area.left(), check.bottom() + 1.0), vec2(width, ROW_HEIGHT));
        let words = if store.updating { tr("Updating…") } else { tr("Update all") };
        let ink = if busy { argb(ACTIONS_DISABLED) } else { argb(pc::ACCENT) };
        text(
            &painter,
            pos2(row.left() + PLUGIN_INSET, row.center().y),
            Align2::LEFT_CENTER,
            words,
            17.0,
            Weight::Regular,
            ink,
        );
        update_all = Some(row);
    }
    if ui.interact(browse, ui.scope_id().with("browse-plugins"), Sense::click()).clicked() {
        return Some(0);
    }
    if !busy
        && update_all.is_some_and(|row| ui.interact(row, ui.scope_id().with("update-all"), Sense::click()).clicked())
    {
        return Some(2);
    }
    (!store.reading && ui.interact(check, ui.scope_id().with("check-for-updates"), Sense::click()).clicked())
        .then_some(1)
}

/// A search field in a card of its own, over `query` (at most 200 characters), with a mark at the
/// right to clear it once there are words. Whether the words changed.
pub(super) fn search_box(ui: &mut Ui, query: &mut String, hint: &str, id: &str) -> bool {
    let width = ui.available_width();
    let (field, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    ui.painter().rect_filled(field, 10, Color32::from_rgba_unmultiplied(0x76, 0x76, 0x80, 0x1F));
    // (room for the mark that clears it, once there are words)
    let room = if query.is_empty() { 0.0 } else { 28.0 };
    let typed = egui::TextEdit::singleline(query)
        .id(ui.make_persistent_id(id))
        .font(Weight::Regular.font(17.0))
        .text_color(argb(PANEL_TITLE))
        .hint_text(egui::RichText::new(hint).color(Color32::from_rgba_unmultiplied(0xEB, 0xEB, 0xF5, 0x4D)))
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .desired_width(width - 32.0 - room)
        .char_limit(200)
        .show(&mut ui.new_child(UiBuilder::new().max_rect(field.shrink2(vec2(16.0, 9.0)))));
    let mut changed = typed.response.changed();
    // once there are words, a mark at the right clears them
    if !query.is_empty() {
        let at = pos2(field.right() - 20.0, field.center().y);
        let tap = Rect::from_center_size(at, vec2(40.0, 40.0));
        clear_mark(ui.painter(), at);
        if ui.interact(tap, ui.scope_id().with((id, "clear")), Sense::click()).clicked() {
            query.clear();
            changed = true;
        }
    }
    changed
}

/// A small download mark (an arrow into a tray), our own, its top left at `at`.
fn download_mark(painter: &egui::Painter, at: Pos2, ink: Color32) {
    let stroke = egui::Stroke::new(1.4, ink);
    let (x, s) = (at.x + 6.5, 13.0);
    painter.line_segment([pos2(x, at.y + 1.0), pos2(x, at.y + 8.6)], stroke);
    painter.line_segment([pos2(x - 3.4, at.y + 5.2), pos2(x, at.y + 8.6)], stroke);
    painter.line_segment([pos2(x + 3.4, at.y + 5.2), pos2(x, at.y + 8.6)], stroke);
    painter.line_segment([pos2(at.x + 1.3, at.y + s * 0.92), pos2(at.x + s - 1.3, at.y + s * 0.92)], stroke);
}

/// "Installed" in a small pill at `at` (its left, centred on the line); how wide it is.
fn installed_flair(painter: &egui::Painter, at: Pos2) -> f32 {
    let words = tr("Installed");
    let w = text_width(painter, words, 11.0, Weight::SemiBold) + 12.0;
    let pill = Rect::from_center_size(pos2(at.x + w / 2.0, at.y), vec2(w, 17.0));
    painter.rect_filled(pill, 6, argb(TAB_IDLE).gamma_multiply(0.22));
    text(painter, pill.center(), Align2::CENTER_CENTER, words, 11.0, Weight::SemiBold, argb(pc::ACCENT));
    w
}

/// Clears Browse's search: a round mark with a cross cut out of it, our own, centred on `at`.
fn clear_mark(painter: &egui::Painter, at: Pos2) {
    painter.circle_filled(at, 8.5, Color32::from_rgba_unmultiplied(0xEB, 0xEB, 0xF5, 0x4D));
    let d = 3.4;
    let cut = egui::Stroke::new(1.6, Color32::from_black_alpha(190));
    painter.line_segment([at + vec2(-d, -d), at + vec2(d, d)], cut);
    painter.line_segment([at + vec2(d, -d), at + vec2(-d, d)], cut);
}

/// The room a card gives its picture, at its right.
const CARD_PICTURE: egui::Vec2 = vec2(112.0, 70.0);

/// A plugin's card in Browse: its name (and Installed), by whom, its downloads, when it was
/// updated and what it does, and its picture at the right if it has one; an update's badge at its
/// corner. Whether it was clicked.
fn store_card(ui: &mut Ui, card: &RegistryCard, pictures: &mut Pictures) -> bool {
    let picture = card.picture.as_deref().filter(|p| !pictures.missing(p, Size::Card));
    let width = ui.available_width();
    let inside = width - 2.0 * PLUGIN_INSET;
    let said = wrapped(ui.painter(), &card.description, 14.0, Weight::Regular, argb(ACTIONS_ROW), inside);
    let lines = 1 + u8::from(card.downloads_count.is_some()) + u8::from(card.updated_text.is_some());
    let mut head = 24.0 + f32::from(lines) * 18.0;
    if picture.is_some() {
        head = head.max(CARD_PICTURE.y);
    }
    let height = 12.0 + head + 6.0 + said.size().y + 12.0;
    let (area, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let left = area.left() + PLUGIN_INSET;
    let mut y = area.top() + 12.0;
    if let Some(address) = picture {
        let place = Rect::from_min_size(pos2(area.right() - PLUGIN_INSET - CARD_PICTURE.x, y), CARD_PICTURE);
        ui.painter().rect_filled(place, 10, code_fill());
        // (asked for once the card is in sight)
        if ui.is_rect_visible(place)
            && let At::Here(picture) = pictures.at(ui.ctx(), address, Size::Card)
        {
            store_pictures::draw_filling(ui, &picture, place);
        }
    }
    let name = text(&painter, pos2(left, y), Align2::LEFT_TOP, &card.name, 17.0, Weight::SemiBold, argb(PANEL_TITLE));
    if card.installed.is_some() {
        installed_flair(&painter, pos2(name.right() + 6.0, name.center().y));
    }
    if card.update {
        let words = tr("Update");
        let w = text_width(&painter, words, 12.0, Weight::SemiBold) + 16.0;
        let badge = Rect::from_min_size(pos2(area.right() - 12.0 - w, area.top() + 12.0), vec2(w, 20.0));
        painter.rect_filled(badge, 9, argb(pc::ACCENT));
        text(&painter, badge.center(), Align2::CENTER_CENTER, words, 12.0, Weight::SemiBold, Color32::WHITE);
    }
    y += 24.0;
    text(&painter, pos2(left, y), Align2::LEFT_TOP, &card.author_line, 13.0, Weight::Regular, argb(TAB_IDLE));
    y += 18.0;
    if let Some(count) = &card.downloads_count {
        download_mark(&painter, pos2(left, y + 1.0), argb(TAB_IDLE));
        text(&painter, pos2(left + 17.0, y), Align2::LEFT_TOP, count, 13.0, Weight::Regular, argb(TAB_IDLE));
        y += 18.0;
    }
    if let Some(updated) = &card.updated_text {
        text(&painter, pos2(left, y), Align2::LEFT_TOP, updated, 13.0, Weight::Regular, argb(TAB_IDLE));
        y += 18.0;
    }
    let y = y.max(area.top() + 12.0 + head);
    crate::look::draw_layout(&painter, pos2(left, y + 6.0), said, argb(ACTIONS_ROW));
    response.clicked()
}

/// Words wrapped `width` wide at `left`, from `y`; how far down they go.
fn words_at(ui: &mut Ui, words: &str, size: f32, weight: Weight, ink: Color32, left: f32, y: f32, width: f32) -> f32 {
    let laid = wrapped(ui.painter(), words, size, weight, ink, width);
    let h = laid.size().y;
    crate::look::draw_layout(ui.painter(), pos2(left, y), laid, ink);
    h
}

/// Behind code, and where a picture is on its way.
fn code_fill() -> Color32 {
    if crate::look::light() { Color32::from_black_alpha(20) } else { Color32::from_white_alpha(20) }
}

/// The line across a plugin's page, over its README.
pub(super) fn readme_rule() -> Color32 {
    argb(TAB_IDLE).gamma_multiply(0.3)
}

/// The tallest a README's picture shows on its page.
const TALLEST_PICTURE: f32 = 420.0;

/// A README's picture, no wider than the page or than it is, and its caption under it; clicked, it
/// shows over the window. One that can't be had isn't there.
fn readme_picture(ui: &mut Ui, caption: &str, address: &str, pictures: &mut Pictures) {
    let width = ui.available_width();
    let picture = match pictures.at(ui.ctx(), address, Size::Page) {
        At::Missing => return,
        At::Coming => None,
        At::Here(picture) => Some(picture),
    };
    let size = match &picture {
        Some(picture) => store_pictures::fitted(picture.size_vec2(), vec2(width, TALLEST_PICTURE)),
        None => vec2(width, width / 1.6),
    };
    ui.add_space(4.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
    let place = Rect::from_min_size(area.min, size);
    match &picture {
        Some(picture) => {
            store_pictures::draw_whole(ui, picture, place);
            let shown = ui.interact(place, ui.scope_id().with(("picture", address)), Sense::click());
            if shown.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pictures.open(address);
            }
        }
        None => {
            ui.painter().rect_filled(place, 10, code_fill());
        }
    }
    let said = wrapped(ui.painter(), caption, 13.0, Weight::Regular, argb(TAB_IDLE), width);
    let h = if caption.is_empty() { 0.0 } else { said.size().y };
    let (under, _) = ui.allocate_exact_size(vec2(width, 4.0 + h + 12.0), Sense::hover());
    crate::look::draw_layout(ui.painter(), pos2(under.left(), under.top() + 4.0), said, argb(TAB_IDLE));
}

/// A README's blocks, as the page shows them, with its pictures.
fn readme(ui: &mut Ui, blocks: &[ReadmeBlock], pictures: &mut Pictures) {
    let width = ui.available_width();
    for block in blocks {
        if let ReadmeBlock::Picture { caption, address } = block {
            readme_picture(ui, caption, address, pictures);
            continue;
        }
        let (size, weight, ink, indent, mark, gap) = match block {
            ReadmeBlock::Heading { level, .. } => (
                match level {
                    1 => 22.0,
                    2 => 19.0,
                    _ => 17.0,
                },
                Weight::Bold,
                argb(PANEL_TITLE),
                0.0,
                None,
                12.0,
            ),
            ReadmeBlock::Paragraph { .. } => (15.0, Weight::Regular, argb(ACTIONS_ROW), 0.0, None, 8.0),
            ReadmeBlock::Item { depth, number, .. } => (
                15.0,
                Weight::Regular,
                argb(ACTIONS_ROW),
                f32::from(*depth) * 16.0 + 24.0,
                Some(number.map_or_else(|| "\u{2022}".to_owned(), |n| format!("{n}."))),
                4.0,
            ),
            ReadmeBlock::Quote { .. } => (15.0, Weight::Regular, argb(ACTIONS_ROW), 13.0, None, 8.0),
            ReadmeBlock::Code { .. } | ReadmeBlock::Rule | ReadmeBlock::Picture { .. } => {
                (13.0, Weight::Regular, argb(ACTIONS_ROW), 0.0, None, 8.0)
            }
        };
        match block {
            ReadmeBlock::Picture { .. } => {}
            ReadmeBlock::Rule => {
                let (area, _) = ui.allocate_exact_size(vec2(width, 17.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(area.left(), area.center().y), vec2(width, 1.0)),
                    0,
                    argb(TAB_IDLE).gamma_multiply(0.4),
                );
            }
            ReadmeBlock::Code { text: code } => {
                let galley = ui.painter().layout(code.clone(), egui::FontId::monospace(13.0), ink, width - 20.0);
                let (area, _) = ui.allocate_exact_size(vec2(width, galley.size().y + 20.0 + gap), Sense::hover());
                let fill = Rect::from_min_size(area.min, vec2(width, galley.size().y + 20.0));
                ui.painter().rect_filled(fill, 8, code_fill());
                ui.painter().galley(fill.min + vec2(10.0, 10.0), galley, ink);
            }
            ReadmeBlock::Heading { text: words, .. }
            | ReadmeBlock::Paragraph { text: words }
            | ReadmeBlock::Item { text: words, .. }
            | ReadmeBlock::Quote { text: words } => {
                let laid = wrapped(ui.painter(), words, size, weight, ink, width - indent);
                let h = laid.size().y;
                let (area, _) = ui.allocate_exact_size(vec2(width, h + gap), Sense::hover());
                if let Some(mark) = &mark {
                    text(
                        ui.painter(),
                        pos2(area.left() + indent - 24.0, area.top()),
                        Align2::LEFT_TOP,
                        mark,
                        size,
                        weight,
                        ink,
                    );
                }
                if matches!(block, ReadmeBlock::Quote { .. }) {
                    ui.painter().rect_filled(Rect::from_min_size(area.min, vec2(3.0, h)), 0, argb(TAB_IDLE));
                }
                crate::look::draw_layout(ui.painter(), pos2(area.left() + indent, area.top()), laid, ink);
            }
        }
    }
}

impl Actions {
    /// A store page's head: back (to `back`), the title, and a word at the right; whether that
    /// word was clicked.
    fn store_head(
        &mut self,
        ui: &Ui,
        look: &mut Look,
        body: Rect,
        title: &str,
        back: Page,
        action: Option<&str>,
    ) -> bool {
        let tapped = self.page_header(ui, look, body, title);
        if tapped {
            self.page = back;
            // back to the tabs from the store is back to its Plugins tab
            if back == Page::Tabs {
                self.tab = Some(super::PLUGINS_TAB);
            }
        }
        let Some(action) = action else { return false };
        let button = Rect::from_min_size(pos2(body.right() - 12.0 - 100.0, body.top() + 12.0 + 5.0), vec2(100.0, 34.0));
        text(
            ui.painter(),
            pos2(button.right() - 4.0, button.center().y),
            Align2::RIGHT_CENTER,
            action,
            17.0,
            Weight::Regular,
            argb(pc::ACCENT),
        );
        !tapped && ui.interact(button, ui.scope_id().with("store-action"), Sense::click()).clicked()
    }

    /// Actions › Plugins › Browse plugins.
    pub(super) fn browse_page(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        body: Rect,
        plugins: &Arc<Plugins>,
    ) -> Option<Tapped> {
        let ctx = ui.ctx().clone();
        self.store.poll();
        if self.store.list.is_none() {
            self.store.open(&ctx, plugins);
        }
        if std::mem::take(&mut self.store.away) {
            let list = self.store.registry(plugins).come_back();
            self.store.shown(list);
        }
        self.store.poll_pictures(&ctx, plugins);
        let action = if self.store.reading { tr("Reading…") } else { tr("Refresh") };
        if self.store_head(ui, look, body, tr("Browse plugins"), Page::Tabs, Some(action)) {
            self.store.refresh(&ctx, plugins, true);
        }
        let list = Rect::from_min_max(
            pos2(body.left() + 12.0, body.top() + 12.0 + 44.0 + 8.0),
            pos2(body.right() - 12.0, body.bottom()),
        );
        let mut open = None;
        let names = registry_sort_names();
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("plugin-store")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    // the search field
                    if search_box(ui, &mut self.store.query, tr("Search plugins"), "store-search") {
                        self.store.search(plugins);
                    }
                    ui.add_space(12.0);
                    // the order, and which show by whether they are installed: each a row, its choices
                    // under it once clicked
                    let sort = self.store.list.as_ref().map_or(RegistrySort::Downloads, |l| l.sort);
                    let show = self.store.list.as_ref().map_or(RegistryShow::All, |l| l.show);
                    let order =
                        [RegistrySort::Downloads, RegistrySort::Updated, RegistrySort::Listed, RegistrySort::Name];
                    let which = [RegistryShow::All, RegistryShow::Installed, RegistryShow::NotInstalled];
                    let mut rows: Vec<(String, Control)> = Vec::new();
                    let name = |names: &[String], i: usize| names.get(i).cloned().unwrap_or_default();
                    let ticked = |on: bool, name: String| {
                        if on { format!("\u{2713} {name}") } else { format!("    {name}") }
                    };
                    rows.push((format!("{}: {}", tr("Sort by"), name(&names, sort as usize)), Control::Sort));
                    if self.store.choosing_sort {
                        let choice = |(i, by): (usize, &RegistrySort)| {
                            (ticked(*by == sort, name(&names, i)), Control::SortBy(*by))
                        };
                        rows.extend(order.iter().enumerate().map(choice));
                    }
                    let shows = registry_show_names();
                    rows.push((format!("{}: {}", tr("Show"), name(&shows, show as usize)), Control::Show));
                    if self.store.choosing_show {
                        let choice = |(i, only): (usize, &RegistryShow)| {
                            (ticked(*only == show, name(&shows, i)), Control::ShowOnly(*only))
                        };
                        rows.extend(which.iter().enumerate().map(choice));
                    }
                    let shown: Vec<(&str, bool, bool)> = rows.iter().map(|(r, _)| (r.as_str(), false, true)).collect();
                    match button_rows(ui, &shown, "store-controls").and_then(|i| rows.get(i)).map(|(_, c)| *c) {
                        Some(Control::Sort) => self.store.choosing_sort = !self.store.choosing_sort,
                        Some(Control::SortBy(by)) => {
                            self.store.choosing_sort = false;
                            self.store.sort_by(plugins, by);
                        }
                        Some(Control::Show) => self.store.choosing_show = !self.store.choosing_show,
                        Some(Control::ShowOnly(only)) => {
                            self.store.choosing_show = false;
                            self.store.show(plugins, only);
                        }
                        None => {}
                    }
                    ui.add_space(12.0);
                    let inside = width - 8.0;
                    if let Some(listed) = self.store.list.clone() {
                        if let Some(note) = &listed.note {
                            let h = words_at(
                                ui,
                                note,
                                14.0,
                                Weight::Regular,
                                argb(SLIDE_VALUE),
                                ui.min_rect().left() + 4.0,
                                ui.next_widget_position().y,
                                inside,
                            );
                            ui.add_space(h + 8.0);
                        }
                        if listed.cards.is_empty() {
                            let words = if self.store.reading {
                                tr("Reading the plugin list…")
                            } else {
                                listed.empty.as_str()
                            };
                            let h = words_at(
                                ui,
                                words,
                                15.0,
                                Weight::Regular,
                                argb(ACTIONS_ROW),
                                ui.min_rect().left() + 16.0,
                                ui.next_widget_position().y + 8.0,
                                inside - 24.0,
                            );
                            ui.add_space(h + 24.0);
                        } else {
                            let h = words_at(
                                ui,
                                &listed.summary,
                                13.0,
                                Weight::Regular,
                                argb(TAB_IDLE),
                                ui.min_rect().left() + 4.0,
                                ui.next_widget_position().y,
                                inside,
                            );
                            ui.add_space(h + 8.0);
                        }
                        for card in &listed.cards {
                            if store_card(ui, card, &mut self.store.pictures) {
                                open = Some(card.id.clone());
                            }
                            ui.add_space(12.0);
                        }
                    }
                    // Install from URL: a repository or a file's address, and Install
                    let (field, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
                    ui.painter().rect_filled(field, 22, argb(ACTIONS_GROUP));
                    egui::TextEdit::singleline(&mut self.store.url)
                        .font(Weight::Regular.font(15.0))
                        .text_color(argb(PANEL_TITLE))
                        .hint_text(egui::RichText::new(tr("owner/name or https://…")).color(argb(TAB_IDLE)))
                        .frame(egui::Frame::NONE)
                        .margin(vec2(0.0, 0.0))
                        .desired_width(width - 32.0)
                        .char_limit(2000)
                        .show(&mut ui.new_child(UiBuilder::new().max_rect(field.shrink2(vec2(16.0, 12.0)))));
                    ui.add_space(8.0);
                    let words = if self.store.fetching { tr("Downloading…") } else { tr("Install from URL") };
                    let ready = !self.store.fetching && !self.store.url.trim().is_empty();
                    if button_rows(ui, &[(words, false, ready)], "install-from-url") == Some(0) {
                        self.store.install_url(&ctx, plugins);
                    }
                    ui.add_space(13.0);
                });
        });
        if let Some(id) = open {
            self.store.open_page(&ctx, plugins, id);
            self.page = Page::PluginDetail;
        }
        None
    }

    /// A plugin's page in the store.
    pub(super) fn store_page(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        body: Rect,
        plugins: &Arc<Plugins>,
    ) -> Option<Tapped> {
        let ctx = ui.ctx().clone();
        self.store.poll();
        self.store.poll_pictures(&ctx, plugins);
        let Some(page) = self.store.page.clone() else {
            self.page = Page::PluginBrowse;
            return None;
        };
        self.store.away = true;
        let card = page.card.clone();
        if self.store_head(ui, look, body, &card.name, Page::PluginBrowse, None) {
            self.store.page = None;
            self.store.pictures.leave_page();
            return None;
        }
        let list = Rect::from_min_max(
            pos2(body.left() + 12.0, body.top() + 12.0 + 44.0 + 8.0),
            pos2(body.right() - 12.0, body.bottom()),
        );
        let mut changed = false;
        let mut remove = None;
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("plugin-store-page")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    let inside = width - 2.0 * PLUGIN_INSET;
                    // what it is
                    let painter = ui.painter().clone();
                    let mut laid: Vec<(TextLayout, Color32)> = Vec::new();
                    // the lines that open a page in the browser, with where they lead: the link itself
                    // blue, the words before it as the other lines
                    let mut links: Vec<(usize, String)> = Vec::new();
                    let (grey, blue) = (argb(ACTIONS_ROW), argb(pc::ACCENT));
                    if let Some(count) = &card.downloads_count {
                        laid.push((wrapped(&painter, count, 14.0, Weight::Regular, grey, inside), grey));
                    }
                    for (label, value, url) in page_lines(&page) {
                        let ink = if url.is_some() { blue } else { grey };
                        laid.push((wrapped_labelled(&painter, (label, grey), (value, ink), 14.0, inside), ink));
                        if let Some(url) = url {
                            links.push((laid.len() - 1, url.to_owned()));
                        }
                    }
                    let title = argb(PANEL_TITLE);
                    laid.push((wrapped(&painter, &card.description, 15.0, Weight::Regular, title, inside), title));
                    for note in [&page.restricted_note, &page.note].into_iter().flatten() {
                        let tint = argb(SLIDE_VALUE);
                        laid.push((wrapped(&painter, note, 14.0, Weight::Medium, tint, inside), tint));
                    }
                    let height = 12.0 + 30.0 + laid.iter().map(|(l, _)| l.size().y + 4.0).sum::<f32>() + 12.0;
                    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
                    let left = area.left() + PLUGIN_INSET;
                    let name = text(
                        &painter,
                        pos2(left, area.top() + 12.0),
                        Align2::LEFT_TOP,
                        &card.name,
                        19.0,
                        Weight::SemiBold,
                        argb(PANEL_TITLE),
                    );
                    if card.installed.is_some() {
                        installed_flair(&painter, pos2(name.right() + 6.0, name.center().y));
                    }
                    let mut y = area.top() + 12.0 + 30.0;
                    for (i, (l, ink)) in laid.into_iter().enumerate() {
                        let h = l.size().y;
                        if i == 0 && card.downloads_count.is_some() {
                            download_mark(&painter, pos2(left, y + 1.0), argb(TAB_IDLE));
                            crate::look::draw_layout(&painter, pos2(left + 17.0, y), l, ink);
                        } else {
                            crate::look::draw_layout(&painter, pos2(left, y), l, ink);
                        }
                        if let Some((_, url)) = links.iter().find(|(at, _)| *at == i) {
                            let link = Rect::from_min_size(pos2(left, y), vec2(inside, h));
                            if ui.interact(link, ui.scope_id().with(("page-link", i)), Sense::click()).clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                            }
                        }
                        y += h + 4.0;
                    }
                    ui.add_space(GROUP_GAP);
                    // Install or Update, the switch and Remove
                    let busy = self.store.fetching;
                    let mut rows: Vec<(&str, bool, bool)> = Vec::new();
                    match page.on {
                        None => rows.push((if busy { tr("Downloading…") } else { tr("Install") }, false, !busy)),
                        Some(on) => {
                            if card.update {
                                rows.push((if busy { tr("Downloading…") } else { tr("Update") }, false, !busy));
                            }
                            rows.push((if on { tr("Turn off") } else { tr("Turn on") }, false, true));
                            rows.push((tr("Remove"), true, true));
                        }
                    }
                    // the address Install from URL takes, to pass on; where to support its author
                    let copied = self.store.copied.as_deref() == Some(card.id.as_str());
                    if page.repo_url.is_some() {
                        rows.push((if copied { tr("Link copied") } else { tr("Copy link") }, false, true));
                    }
                    if page.funding_url.is_some() {
                        rows.push((tr("Support the author"), false, true));
                    }
                    let clicked = button_rows(ui, &rows, "store-buttons").and_then(|i| rows.get(i).map(|r| r.0));
                    if let Some(url) = page
                        .repo_url
                        .as_ref()
                        .filter(|_| clicked == Some(tr("Copy link")) || clicked == Some(tr("Link copied")))
                    {
                        ui.ctx().copy_text(url.clone());
                        self.store.copied = Some(card.id.clone());
                    } else if let Some(url) =
                        page.funding_url.as_ref().filter(|_| clicked == Some(tr("Support the author")))
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                    }
                    if clicked == Some(tr("Install")) || clicked == Some(tr("Update")) {
                        self.store.install(&ctx, plugins, card.id.clone());
                    } else if clicked == Some(tr("Turn on")) || clicked == Some(tr("Turn off")) {
                        changed |= plugins.set_on(card.id.clone(), clicked == Some(tr("Turn on")));
                    } else if clicked == Some(tr("Remove")) {
                        remove = plugins.plugins().into_iter().find(|p| p.id == card.id);
                    }
                    // what it can do, what's new, and its README
                    if let Some(can_do) = &page.can_do {
                        ui.add_space(GROUP_GAP);
                        let said = wrapped(ui.painter(), can_do, 14.0, Weight::Regular, argb(ACTIONS_ROW), inside);
                        let (area, _) =
                            ui.allocate_exact_size(vec2(width, 12.0 + 22.0 + said.size().y + 12.0), Sense::hover());
                        ui.painter().rect_filled(area, 22, argb(ACTIONS_GROUP));
                        text(
                            ui.painter(),
                            pos2(area.left() + PLUGIN_INSET, area.top() + 12.0),
                            Align2::LEFT_TOP,
                            tr("What it can do"),
                            15.0,
                            Weight::SemiBold,
                            argb(PANEL_TITLE),
                        );
                        crate::look::draw_layout(
                            ui.painter(),
                            pos2(area.left() + PLUGIN_INSET, area.top() + 34.0),
                            said,
                            argb(ACTIONS_ROW),
                        );
                    }
                    if !page.notes.is_empty() {
                        ui.add_space(GROUP_GAP);
                        section(ui, tr("What's new"));
                        readme(ui, &page.notes, &mut self.store.pictures);
                    }
                    ui.add_space(GROUP_GAP);
                    // a line across, over the README it has
                    if !page.readme.is_empty() {
                        let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                        ui.painter().rect_filled(rule, 0, readme_rule());
                        ui.add_space(12.0);
                    }
                    if let Some(none) = &page.no_readme {
                        let h = words_at(
                            ui,
                            none,
                            14.0,
                            Weight::Regular,
                            argb(TAB_IDLE),
                            ui.min_rect().left() + 4.0,
                            ui.next_widget_position().y,
                            inside,
                        );
                        ui.add_space(h);
                    }
                    readme(ui, &page.readme, &mut self.store.pictures);
                    ui.add_space(13.0);
                });
        });
        self.store.pictures.over(&ctx);
        if let Some(plugin) = remove {
            self.ask_remove(&plugin);
        }
        if changed {
            self.store.changed(plugins);
            return Some(Tapped::Act(Act::Prefs));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use procraft_core::{PluginRequest, PluginResponse, RegistryNetwork};

    use super::*;

    /// A network that panics at every ask.
    struct Panics;

    impl RegistryNetwork for Panics {
        fn fetch(&self, request: PluginRequest) -> PluginResponse {
            panic!("asked for {}", request.url)
        }
    }

    /// The store over no plugins, its every ask of the network a panic.
    fn panicking(name: &str) -> (StoreUi, Arc<Plugins>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("procraft-store-panics-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plugins = Plugins::with_store(dir.join("plugins").to_string_lossy().into_owned());
        let at = dir.join("plugin-store").to_string_lossy().into_owned();
        let registry = PluginRegistry::new(Arc::clone(&plugins), at, Arc::new(Panics));
        (StoreUi { registry: Some(registry), ..StoreUi::default() }, plugins, dir)
    }

    /// Polled until nothing is under way; false if something still is after ten seconds.
    fn ends(store: &mut StoreUi) -> bool {
        for _ in 0..1000 {
            store.poll();
            if !(store.reading || store.fetching || store.updating) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_store_thread_that_panics_ends_what_it_showed_as_under_way_and_says_so() {
        let (mut store, plugins, dir) = panicking("jobs");
        let ctx = egui::Context::default();
        // Check for updates: "Checking…" ends, told
        store.check_updates(&ctx, &plugins);
        assert!(store.reading);
        assert!(ends(&mut store), "Checking… for good");
        assert_eq!(store.take_told().as_deref(), Some("Couldn't check for updates."));
        // Browse's read of the list, which nobody asked for: ended, nothing told
        store.refresh(&ctx, &plugins, true);
        assert!(ends(&mut store), "Reading… for good");
        assert_eq!(store.take_told(), None);
        // a download: "Downloading…"
        store.url = "jane/hello".to_owned();
        store.install_url(&ctx, &plugins);
        assert!(store.fetching);
        assert!(ends(&mut store), "Downloading… for good");
        assert_eq!(store.take_told().as_deref(), Some("This plugin couldn't be downloaded."));
        // Update all: "Updating…"; those it did before it broke off are kept
        store.updating = true;
        store.spawn(&ctx, &plugins, Job::UpdateAll, |_| panic!("an update"));
        assert!(ends(&mut store), "Updating… for good");
        assert_eq!(store.take_told().as_deref(), Some("The plugins couldn't be updated."));
        assert!(store.take_kept());
        // and each can be asked for again
        store.check_updates(&ctx, &plugins);
        assert!(store.reading && ends(&mut store));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
