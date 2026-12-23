//! The plugin store on the desktop (`docs/plugin-store.md`), as on the Android app: Browse plugins, a
//! window over the whole app, with its list (a search, the order, which by whether they are installed,
//! cards in columns, Install from URL) and beside it a plugin's page (what it is, Install, Update,
//! Remove, its README), laid out by the core's [`store_window`] over the core's [`PluginRegistry`]. The calls that wait for the network are made on a thread of their
//! own, and the window is drawn again when one is done.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::emath::TSTransform;
use egui::{Align2, Color32, Id, LayerId, Order, Pos2, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use procraft_core::{
    PluginInfo, PluginOffer, PluginRegistry, PluginTurnedOff, Plugins, ReadmeBlock, ReadmeRun, RegistryCard,
    RegistryLine, RegistryList, RegistryOffer, RegistryPage, RegistryShow, RegistrySort, RegistrySources,
    StoreWindowPlace, plugin_byline, registry_show_names, registry_sort_names, registry_sorts, store_list_row,
    store_window,
};

use super::store_pictures::{self, At, Pictures, Size};
use super::{
    ACTIONS_DISABLED, ACTIONS_GROUP, ACTIONS_ROW, ACTIONS_SEPARATOR, Actions, PLUGIN_INSET, ROW_HEIGHT, SLIDE_VALUE,
    TAB_IDLE, choice_menu,
};
use crate::icons;
use crate::look::{
    Look, Span, TextLayout, Themed, Weight, argb, pc, text, text_in, text_width, wrapped, wrapped_rows, wrapped_spans,
};
use crate::menu::Menu;
use crate::panel::{PANEL_TITLE, POPOVER_CORNER};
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
    /// What it can do, while its row has it shown.
    pub can_do: Option<String>,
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

/// Where the window's list is, for it to stay there as its columns change: how many went across, how
/// far it was scrolled and where each row started; where it was before a page opened beside it, and
/// where it was put then.
#[derive(Default)]
struct ListPlace {
    columns: usize,
    offset: f32,
    rows: Vec<f32>,
    /// How tall what is over the cards is, where it scrolls with them.
    head: f32,
    before: Option<(usize, f32)>,
    put: f32,
    /// To start from its top again: other words searched for, another order, others shown.
    from_top: bool,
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
    /// Browse plugins' window: open, growing or going as a menu does.
    window: Menu,
    /// The choices of the order or of which show, open under the control's row; which of the two.
    choices: Menu,
    choosing: Option<(Control, Rect)>,
    place: ListPlace,
    /// A plugin's page is over Browse: come back from it, the list is read as what is installed is now.
    away: bool,
    /// The plugin whose link was copied from its page, which then says so.
    pub copied: Option<String>,
    /// The plugin whose card on the Plugins page says what it can do, and those words.
    can_do: Option<(String, String)>,
    /// The pictures on the page open.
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
            can_do: self.can_do.as_ref().filter(|(id, _)| *id == plugin.id).map(|(_, words)| words.clone()),
        }
    }

    /// What plugin `id` can do shown under its row on its card, or no more.
    pub fn show_can_do(&mut self, plugins: &Plugins, id: String) {
        let shown = self.can_do.take().is_some_and(|(shown, _)| shown == id);
        self.can_do = plugins.what_it_can_do(id.clone()).filter(|_| !shown).map(|words| (id, words));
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
        self.place.from_top = true;
        let list = self.registry(plugins).search(query);
        self.shown(list);
    }

    pub fn sort_by(&mut self, plugins: &Arc<Plugins>, sort: RegistrySort) {
        self.place.from_top = true;
        let list = self.registry(plugins).sort_by(sort);
        self.shown(list);
    }

    /// All the plugins, those installed or those not, until Browse is opened from the Plugins page
    /// again.
    pub fn show(&mut self, plugins: &Arc<Plugins>, show: RegistryShow) {
        self.place.from_top = true;
        let list = self.registry(plugins).show(show);
        self.shown(list);
    }

    /// The Plugins page's Browse plugins: its window comes up over the app, on the list, with all of them.
    pub fn open_window(&mut self, plugins: &Arc<Plugins>) {
        self.close_page();
        self.choices.close();
        if self.list.is_some() {
            self.show(plugins, RegistryShow::All);
        }
        self.window.open();
        #[cfg(test)]
        self.window.open_whole();
    }

    /// A control's choices, and which one is on.
    fn control(&self, control: Control) -> (Vec<String>, usize) {
        let list = self.list.as_ref();
        match control {
            Control::Sort => (registry_sort_names(), {
                let on = |l: &RegistryList| registry_sorts().iter().position(|sort| *sort == l.sort);
                list.and_then(on).unwrap_or(0)
            }),
            Control::Show => (registry_show_names(), list.map_or(0, |l| l.show as usize)),
        }
    }

    /// Where the list is to scroll now that `columns` cards go across, card `chosen` having its page
    /// open and the rows starting at `tops`: where it was as far as its cards go (back from a page, right where it was unless it was
    /// scrolled meanwhile), or to its top once asked for others. None: it stays.
    fn list_moves(&mut self, columns: usize, chosen: Option<usize>, tops: Vec<f32>) -> Option<f32> {
        let place = &mut self.place;
        let was = std::mem::replace(&mut place.columns, columns);
        let rows = std::mem::replace(&mut place.rows, tops);
        if std::mem::take(&mut place.from_top) {
            place.before = None;
            return Some(0.0);
        }
        if was == 0 || was == columns {
            return None;
        }
        let back = place
            .before
            .take()
            .filter(|(across, _)| chosen.is_none() && *across == columns && (place.offset - place.put).abs() < 1.0);
        if chosen.is_some() {
            place.before = Some((was, place.offset));
        }
        if let Some((_, offset)) = back {
            return Some(offset);
        }
        let row = rows.iter().rposition(|top| *top <= place.offset + 1.0).unwrap_or(0);
        let row = store_list_row((row * was) as u32, chosen.map(|c| c as u32), columns as u32) as usize;
        Some(if row == 0 { 0.0 } else { place.rows.get(row).copied().unwrap_or_default() })
    }

    /// Tests: the window is there in full, its coming in over.
    #[cfg(test)]
    pub fn window_whole(&self) -> bool {
        self.window.presence().is_some_and(|(alpha, scale)| alpha > 0.999 && (scale - 1.0).abs() < 0.001)
    }

    /// Tests: how far down the list is.
    #[cfg(test)]
    pub fn list_offset(&self) -> f32 {
        self.place.offset
    }

    /// Browse plugins' window is over the app.
    pub fn window_open(&self) -> bool {
        self.window.is_open()
    }

    pub fn close_window(&mut self) {
        self.window.close();
        self.choices.close();
        // (its going goes by the clock)
        #[cfg(test)]
        {
            self.window = Menu::default();
        }
    }

    /// Back on the list from a plugin's page.
    fn close_page(&mut self) {
        self.page = None;
        self.pictures.leave_page();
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

/// The lines of a plugin's page under its name, in their order, each with the page it opens in the
/// browser, if it opens one.
fn page_lines(page: &RegistryPage) -> Vec<(&RegistryLine, Option<&str>)> {
    let lines = [
        (page.version_line.as_ref(), None),
        (Some(&page.author_line), page.author_url.as_deref()),
        (page.repo_line.as_ref(), page.repo_url.as_deref()),
        (page.updated_line.as_ref(), None),
    ];
    lines.into_iter().filter_map(|(line, url)| line.map(|line| (line, url))).collect()
}

/// Browse's two controls: the order, and which show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Sort,
    Show,
}

const SHOWS: [RegistryShow; 3] = [RegistryShow::All, RegistryShow::Installed, RegistryShow::NotInstalled];

/// The window's fill: a panel's, solid.
pub(super) const WINDOW_FILL: Themed = Themed(0xFF383838, 0xFFE6E6E6);
/// What a search field says while empty, and the mark that clears it.
const SEARCH_HINT: Themed = Themed(0x4DEBEBF5, 0x4D3C3C43);
/// How much the app is dimmed behind it, of 255.
const WINDOW_DIM: f32 = 153.0;
/// A pane's head, its sides, and between two cards.
const HEAD: f32 = 64.0;
const SIDE: f32 = 12.0;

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

/// A card of rows of blue words, each with whether it can be clicked, a line between; which was.
fn button_rows(ui: &mut Ui, rows: &[(&str, bool)], id: &str) -> Option<usize> {
    let width = ui.available_width();
    let height = rows.len() as f32 * (ROW_HEIGHT + 1.0) - 1.0;
    let (area, _) = ui.allocate_exact_size(vec2(width, height.max(0.0)), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, argb(ACTIONS_GROUP));
    let mut clicked = None;
    for (i, (label, enabled)) in rows.iter().enumerate() {
        let top = area.top() + i as f32 * (ROW_HEIGHT + 1.0);
        if i > 0 {
            painter.rect_filled(
                Rect::from_min_size(pos2(area.left(), top - 1.0), vec2(width, 1.0)),
                0,
                argb(ACTIONS_SEPARATOR),
            );
        }
        let row = Rect::from_min_size(pos2(area.left(), top), vec2(width, ROW_HEIGHT));
        let ink = if *enabled { argb(pc::ACCENT) } else { argb(ACTIONS_DISABLED) };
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

/// One line to type `words` in (at most `limit` characters), across `inside` and in the middle of its
/// height as a row's words are, `hint` (and its ink) while empty. Whether the words changed.
fn line_field(
    ui: &mut Ui,
    inside: Rect,
    words: &mut String,
    (hint, ink): (&str, Color32),
    size: f32,
    id: &str,
    limit: usize,
) -> bool {
    let changed = egui::TextEdit::singleline(words)
        .id(ui.make_persistent_id(id))
        .font(Weight::Regular.font(size))
        .text_color(argb(PANEL_TITLE))
        .align(Align2::LEFT_CENTER)
        .min_size(vec2(0.0, inside.height()))
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .desired_width(inside.width())
        .char_limit(limit)
        .show(&mut ui.new_child(UiBuilder::new().max_rect(inside)))
        .response
        .changed();
    // (drawn here: the field's own hint has a size and an ink of the style's)
    if words.is_empty() {
        let at = inside.left_center();
        text_in(ui.painter(), at, Align2::LEFT_CENTER, hint, size, Weight::Regular, ink, inside.width());
    }
    changed
}

/// A search field in a card of its own, over `query` (at most 200 characters), with a mark at the
/// right to clear it once there are words. Whether the words changed.
pub(super) fn search_box(ui: &mut Ui, query: &mut String, hint: &str, id: &str) -> bool {
    let width = ui.available_width();
    let (field, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    ui.painter().rect_filled(field, 10, Color32::from_rgba_unmultiplied(0x76, 0x76, 0x80, 0x1F));
    // (room for the mark that clears it, once there are words)
    let room = if query.is_empty() { 0.0 } else { 28.0 };
    let inside = Rect::from_min_max(field.min + vec2(16.0, 0.0), field.max - vec2(16.0 + room, 0.0));
    let mut changed = line_field(ui, inside, query, (hint, argb(SEARCH_HINT)), 17.0, id, 200);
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

/// "Installed"'s ink, but on the chosen card.
pub(super) const FLAIR: Themed = PANEL_TITLE;
/// How much of the faint ink its ground is.
pub(super) const FLAIR_GROUND: f32 = 0.22;

/// "Installed" in a small pill at `at` (its left, centred on the line), in `ink` on a tint of `faint`.
fn installed_flair(painter: &egui::Painter, at: Pos2, faint: Color32, ink: Color32) {
    let w = flair_width(painter);
    let pill = Rect::from_center_size(pos2(at.x + w / 2.0, at.y), vec2(w, 17.0));
    painter.rect_filled(pill, 6, faint.gamma_multiply(FLAIR_GROUND));
    text(painter, pill.center(), Align2::CENTER_CENTER, tr("Installed"), 11.0, Weight::SemiBold, ink);
}

fn flair_width(painter: &egui::Painter) -> f32 {
    text_width(painter, tr("Installed"), 11.0, Weight::SemiBold) + 12.0
}

/// Clears Browse's search: a round mark with a cross cut out of it, our own, centred on `at`.
fn clear_mark(painter: &egui::Painter, at: Pos2) {
    painter.circle_filled(at, 8.5, argb(SEARCH_HINT));
    let d = 3.4;
    let cut = egui::Stroke::new(1.6, argb(WINDOW_FILL));
    painter.line_segment([at + vec2(-d, -d), at + vec2(d, d)], cut);
    painter.line_segment([at + vec2(d, -d), at + vec2(-d, d)], cut);
}

/// A card's fill in the window. (The panel's rows' own is all but the
/// panel's in the light interface: apart from each other in columns, they must show.)
fn card_fill() -> Color32 {
    if crate::look::light() { code_fill() } else { argb(ACTIONS_GROUP) }
}

/// How tall a plugin's card is, `width` across: as [`store_card`] draws it, its description at most three
/// lines.
fn card_height(ui: &Ui, card: &RegistryCard, width: f32) -> f32 {
    let said = card_words(ui, card, width, argb(ACTIONS_ROW));
    let lines = 1 + u8::from(card.downloads_count.is_some()) + u8::from(card.updated_text.is_some());
    12.0 + 24.0 + f32::from(lines) * 18.0 + 6.0 + said.size().y + 12.0
}

fn card_words(ui: &Ui, card: &RegistryCard, width: f32, ink: Color32) -> TextLayout {
    wrapped_rows(ui.painter(), &card.description, 14.0, Weight::Regular, ink, width - 2.0 * PLUGIN_INSET, 3)
}

/// A plugin's card in `area`: its name (and Installed), by whom, its downloads, when it was updated
/// and what it does; an update's badge at its corner; the `chosen` one in the accent colour. Whether it
/// was clicked.
fn store_card(ui: &Ui, card: &RegistryCard, area: Rect, chosen: bool) -> bool {
    let response = ui.interact(area, ui.scope_id().with(("store-card", &card.id)), Sense::click());
    if !ui.is_rect_visible(area) {
        return false;
    }
    let white = Color32::WHITE;
    let (fill, bright, words, faint) = if chosen {
        (argb(pc::ACCENT), white, white, white.gamma_multiply(0.8))
    } else {
        (card_fill(), argb(PANEL_TITLE), argb(ACTIONS_ROW), argb(TAB_IDLE))
    };
    let painter = ui.painter().clone();
    painter.rect_filled(area, 22, fill);
    let left = area.left() + PLUGIN_INSET;
    let mut y = area.top() + 12.0;
    let mut right = area.right() - PLUGIN_INSET;
    if card.update {
        let words = tr("Update");
        let w = text_width(&painter, words, 12.0, Weight::SemiBold) + 16.0;
        let badge = Rect::from_min_size(pos2(area.right() - 12.0 - w, area.top() + 12.0), vec2(w, 20.0));
        painter.rect_filled(badge, 9, if chosen { white } else { argb(pc::ACCENT) });
        let ink = if chosen { argb(pc::ACCENT) } else { white };
        text(&painter, badge.center(), Align2::CENTER_CENTER, words, 12.0, Weight::SemiBold, ink);
        right = badge.left() - 6.0;
    }
    let flair = if card.installed.is_some() { flair_width(&painter) + 6.0 } else { 0.0 };
    let at = pos2(left, y);
    let room = right - left - flair;
    let name = text_in(&painter, at, Align2::LEFT_TOP, &card.name, 17.0, Weight::SemiBold, bright, room);
    if card.installed.is_some() {
        let ink = if chosen { white } else { argb(FLAIR) };
        installed_flair(&painter, pos2(name.right() + 6.0, name.center().y), faint, ink);
    }
    y += 24.0;
    let room = area.right() - PLUGIN_INSET - left;
    text_in(&painter, pos2(left, y), Align2::LEFT_TOP, &card.author_line, 13.0, Weight::Regular, faint, room);
    y += 18.0;
    if let Some(count) = &card.downloads_count {
        download_mark(&painter, pos2(left, y + 1.0), faint);
        text(&painter, pos2(left + 17.0, y), Align2::LEFT_TOP, count, 13.0, Weight::Regular, faint);
        y += 18.0;
    }
    if let Some(updated) = &card.updated_text {
        text(&painter, pos2(left, y), Align2::LEFT_TOP, updated, 13.0, Weight::Regular, faint);
        y += 18.0;
    }
    crate::look::draw_layout(&painter, pos2(left, y + 6.0), card_words(ui, card, area.width(), words), words);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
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

/// A README's picture, as wide as the page if it is that large, and its caption under it; clicked, it
/// shows over the window. One that can't be had isn't there.
fn readme_picture(ui: &mut Ui, caption: &str, address: &str, pictures: &mut Pictures) {
    let width = ui.available_width();
    let picture = match pictures.at(ui.ctx(), address, Size::Page) {
        At::Missing => return,
        At::Coming => None,
        At::Here(picture) => Some(picture),
    };
    let size = match &picture {
        Some(picture) => store_pictures::fitted(picture.size_vec2(), vec2(width, f32::INFINITY)),
        None => vec2(width, width / 1.6),
    };
    ui.add_space(4.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
    let place = Rect::from_min_size(area.min, size);
    match &picture {
        Some(picture) => {
            store_pictures::draw(ui, picture, place);
            let shown = ui.interact(place, ui.auto_id_with("picture"), Sense::click());
            if shown.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pictures.open(address);
            }
        }
        None => {
            ui.painter().rect_filled(place, 0, code_fill());
        }
    }
    let said = wrapped(ui.painter(), caption, 13.0, Weight::Regular, argb(TAB_IDLE), width);
    let h = if caption.is_empty() { 0.0 } else { said.size().y };
    let (under, _) = ui.allocate_exact_size(vec2(width, 4.0 + h + 14.0), Sense::hover());
    crate::look::draw_layout(ui.painter(), pos2(under.left(), under.top() + 4.0), said, argb(TAB_IDLE));
}

/// Whether `url` is a web page's address, http or https: all a plugin's page opens.
fn is_web_page(url: &str) -> bool {
    ["https://", "http://"].iter().any(|scheme| {
        url.len() > scheme.len() && url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// The web page `url` opened in the system's browser; nothing if it isn't one.
fn open_web_page(ctx: &egui::Context, url: &str) {
    if is_web_page(url) {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
}

/// Words in runs of a style each, `indent` in, their links blue and underlined, each opening its page
/// when clicked; `gap` left under them. Where they are.
fn runs(ui: &mut Ui, words: &[ReadmeRun], (size, line): (f32, f32), bold: bool, indent: f32, gap: f32) -> Rect {
    let (ink, blue) = (argb(PANEL_TITLE), argb(pc::ACCENT));
    let leads = |run: &ReadmeRun| run.link.as_deref().is_some_and(is_web_page);
    let styled = words.iter().map(|run| Span {
        italic: run.italic,
        underline: leads(run),
        code: run.code.then(code_fill),
        ..Span::new(
            &run.text,
            if bold || run.bold { Weight::Bold } else { Weight::Regular },
            if leads(run) { blue } else { ink },
        )
    });
    let spans: Vec<Span> = styled.collect();
    let width = ui.available_width();
    let laid = wrapped_spans(ui.painter(), &spans, size, line, width - indent);
    let (area, _) = ui.allocate_exact_size(vec2(width, laid.size().y + gap), Sense::hover());
    let place = Rect::from_min_size(area.min + vec2(indent, 0.0), laid.size());
    let links: Vec<&ReadmeRun> = words.iter().filter(|run| leads(run)).collect();
    if !links.is_empty() {
        let over = ui.interact(place, ui.auto_id_with("links"), Sense::click());
        let at = |pointer: Pos2| match laid.char_at(pointer - place.min) {
            Some(mut at) => words.iter().find(|run| {
                let within = at < run.text.chars().count();
                at = at.saturating_sub(if within { 0 } else { run.text.chars().count() });
                within
            }),
            // (words drawn by the system's shaping don't say where each is: a lone link is all of them)
            None if matches!(laid, crate::look::TextLayout::Shaped { .. }) && links.len() == 1 => {
                links.first().copied()
            }
            None => None,
        };
        let link = over.hover_pos().and_then(at).filter(|run| leads(run)).and_then(|run| run.link.as_deref());
        if let Some(link) = link {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if over.clicked() {
                open_web_page(ui.ctx(), link);
            }
        }
    }
    crate::look::draw_layout(ui.painter(), place.min, laid, ink);
    place
}

/// A README's words: their size, and how far apart their lines are.
const README: (f32, f32) = (15.0, 23.0);

/// A README's blocks, as the page shows them, with its pictures.
fn readme(ui: &mut Ui, blocks: &[ReadmeBlock], pictures: &mut Pictures) {
    let width = ui.available_width();
    let ink = argb(PANEL_TITLE);
    for block in blocks {
        match block {
            ReadmeBlock::Picture { caption, address } => readme_picture(ui, caption, address, pictures),
            ReadmeBlock::Rule => {
                let (area, _) = ui.allocate_exact_size(vec2(width, 29.0), Sense::hover());
                let line = Rect::from_min_size(area.min + vec2(0.0, 8.0), vec2(width, 1.0));
                ui.painter().rect_filled(line, 0, readme_rule());
            }
            ReadmeBlock::Code { text: code } => {
                let galley = ui.painter().layout(code.clone(), egui::FontId::monospace(13.0), ink, width - 24.0);
                let (area, _) = ui.allocate_exact_size(vec2(width, galley.size().y + 40.0), Sense::hover());
                let fill = Rect::from_min_size(area.min + vec2(0.0, 2.0), vec2(width, galley.size().y + 24.0));
                ui.painter().rect_filled(fill, 8, code_fill());
                ui.painter().galley(fill.min + vec2(12.0, 12.0), galley, ink);
            }
            ReadmeBlock::Heading { level, words } => {
                let size = match level {
                    1 => 25.0,
                    2 => 21.0,
                    3 => 18.0,
                    _ => 16.0,
                };
                ui.add_space(12.0);
                runs(ui, words, (size, size * 1.25), true, 0.0, 10.0);
            }
            ReadmeBlock::Paragraph { words } => {
                runs(ui, words, README, false, 0.0, 12.0);
            }
            ReadmeBlock::Item { depth, number, words } => {
                let indent = f32::from(*depth) * 22.0 + 24.0;
                let place = runs(ui, words, README, false, indent, 6.0);
                let (mark, faint) = match number {
                    Some(number) => (format!("{number}."), ink),
                    None => ("\u{2022}".to_owned(), argb(TAB_IDLE)),
                };
                let at = pos2(place.left() - 6.0, place.top() + README.1 / 2.0);
                text(ui.painter(), at, Align2::RIGHT_CENTER, &mark, README.0, Weight::Regular, faint);
            }
            ReadmeBlock::Quote { words } => {
                let place = runs(ui, words, README, false, 15.0, 12.0);
                let bar = Rect::from_min_size(pos2(place.left() - 15.0, place.top()), vec2(3.0, place.height()));
                ui.painter().rect_filled(bar, 0, argb(TAB_IDLE));
            }
        }
    }
}

/// A button of a plugin's page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PageButton {
    /// Install, or Update: its newest release downloaded for the import screen.
    Get,
    Remove,
    CopyLink,
}

/// A plugin's page's buttons, each its words and their ink on a fill, side by side and on more lines
/// where they don't fit; which was clicked (one whose last is false does nothing).
fn page_buttons(ui: &mut Ui, buttons: &[(PageButton, &str, Color32, Color32, bool)]) -> Option<PageButton> {
    let (width, tall, between) = (ui.available_width(), 34.0, 8.0);
    let mut places = Vec::new();
    let mut at = vec2(0.0, 0.0);
    for (_, words, ..) in buttons {
        let w = (text_width(ui.painter(), words, 15.0, Weight::Medium) + 28.0).min(width);
        if at.x > 0.0 && at.x + w > width {
            at = vec2(0.0, at.y + tall + between);
        }
        places.push(Rect::from_min_size(Pos2::ZERO + at, vec2(w, tall)));
        at.x += w + between;
    }
    let (area, _) = ui.allocate_exact_size(vec2(width, at.y + tall), Sense::hover());
    let mut clicked = None;
    for ((i, (button, words, ink, fill, enabled)), place) in buttons.iter().enumerate().zip(places) {
        let place = place.translate(area.min.to_vec2());
        ui.painter().rect_filled(place, 8, *fill);
        text(ui.painter(), place.center(), Align2::CENTER_CENTER, words, 15.0, Weight::Medium, *ink);
        if *enabled && ui.interact(place, ui.scope_id().with(("page-button", i)), Sense::click()).clicked() {
            clicked = Some(*button);
        }
    }
    clicked
}

impl Actions {
    /// Browse plugins' window while it is open (and as it goes): over the whole app, which it dims and
    /// which takes no press meanwhile. A click beside it, its cross and Escape close it; Escape on a
    /// plugin's page goes back to the list first. While something over it asks (`asked`), Escape is that's.
    pub(crate) fn store_window(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        plugins: &Arc<Plugins>,
        asked: bool,
        backdrops: &mut Vec<f32>,
    ) {
        let Some((alpha, scale)) = self.store.window.presence() else {
            if self.store.page.is_some() {
                self.store.close_page();
            }
            return;
        };
        if alpha < 1.0 || scale != 1.0 {
            ctx.request_repaint();
        }
        let open = self.store.window_open();
        if self.store.list.is_none() {
            self.store.open(ctx, plugins);
        }
        if self.store.page.is_some() {
            self.store.away = true;
        } else if std::mem::take(&mut self.store.away) {
            let list = self.store.registry(plugins).come_back();
            self.store.shown(list);
        }
        self.store.poll_pictures(ctx, plugins);
        let screen = ctx.content_rect();
        let taken = asked || self.modal_over_store();
        if open && !taken && crate::ui::escape(ctx) {
            if self.store.page.is_some() { self.store.close_page() } else { self.store.close_window() }
        }
        let place = store_window(screen.width(), screen.height(), self.store.page.is_some());
        let one_pane = store_window(screen.width(), screen.height(), true).list_width <= 0.0;
        let window = Rect::from_center_size(screen.center(), vec2(place.width, place.height));
        // the app behind it
        let dim = Id::unique("store dim"); // i18n: literal (an id)
        let area = Id::unique("store window"); // i18n: literal (an id)
        egui::Area::new(dim).fixed_pos(screen.min).order(Order::Foreground).fade_in(false).interactable(open).show(
            ctx,
            |ui| {
                let beside = ui.allocate_rect(screen, Sense::click_and_drag());
                let black = Color32::from_black_alpha((WINDOW_DIM * alpha) as u8);
                ui.painter().rect_filled(screen, 0, black);
                if beside.clicked() {
                    self.store.close_window();
                }
            },
        );
        // it grows from the Actions button's corner, and shrinks back a little as it fades
        let pivot = window.left_top() + vec2(window.width() * 0.06, 0.0);
        let layer = LayerId::new(Order::Foreground, area);
        let grown = TSTransform::from_translation(pivot.to_vec2())
            * TSTransform::from_scaling(scale)
            * TSTransform::from_translation(-pivot.to_vec2());
        ctx.set_transform_layer(layer, grown);
        ctx.set_sublayer(LayerId::new(Order::Foreground, dim), layer);
        egui::Area::new(area).fixed_pos(window.min).order(Order::Foreground).fade_in(false).interactable(open).show(
            ctx,
            |ui| {
                ui.multiply_opacity(alpha);
                ui.allocate_rect(window, Sense::click_and_drag());
                let corner = if place.full_screen { 0.0 } else { POPOVER_CORNER };
                ui.painter().rect_filled(window, corner, argb(WINDOW_FILL));
                ui.set_clip_rect(window);
                let split = window.left() + place.list_width;
                if place.list_width > 0.0 {
                    let list = Rect::from_min_max(window.min, pos2(split, window.bottom()));
                    ui.scope_builder(UiBuilder::new().id_salt("store list pane").max_rect(list), |ui| {
                        self.list_pane(ui, look, list, &place, plugins);
                    });
                }
                if place.page_width > 0.0 {
                    let page = Rect::from_min_max(pos2(split, window.top()), window.max);
                    if !one_pane {
                        let line = Rect::from_min_size(page.min, vec2(1.0, page.height()));
                        ui.painter().rect_filled(line, 0, readme_rule());
                    }
                    ui.scope_builder(UiBuilder::new().id_salt("store page pane").max_rect(page), |ui| {
                        self.page_pane(ui, look, page, place.reading_width, one_pane, plugins);
                    });
                }
            },
        );
        self.store.pictures.over(ctx);
        self.store_choices(ctx, look, plugins, backdrops);
    }

    /// Something of the store's own is up over its window: the choices of a control, a picture, the
    /// question before a plugin is removed.
    fn modal_over_store(&self) -> bool {
        self.store.choices.is_open() || self.store.pictures.is_open() || self.removing.is_open()
    }

    /// The choices of the control clicked, hanging under its row, one picked taking effect at once.
    fn store_choices(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        plugins: &Arc<Plugins>,
        backdrops: &mut Vec<f32>,
    ) {
        let Some((control, row)) = self.store.choosing else { return };
        let (names, at) = self.store.control(control);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        // (under the row, its right end over the row's)
        let under = row.translate(vec2(-200.0, row.height() + 12.0));
        let id = "store choices"; // i18n: literal (an id)
        let picked = choice_menu(&mut self.store.choices, ctx, look, backdrops, id, under, &names, at);
        let Some(i) = picked else { return };
        self.store.choices.close();
        #[cfg(test)]
        {
            self.store.choices = Menu::default();
        }
        match control {
            Control::Sort => {
                if let Some(sort) = registry_sorts().get(i) {
                    self.store.sort_by(plugins, *sort);
                }
            }
            Control::Show => {
                if let Some(show) = SHOWS.get(i) {
                    self.store.show(plugins, *show);
                }
            }
        }
    }

    /// A pane's cross at its right end, which closes the window; where it is.
    fn store_close(&mut self, ui: &Ui, look: &mut Look, pane: Rect) -> Rect {
        let cross = Rect::from_min_size(pos2(pane.right() - 8.0 - 44.0, pane.top() + 12.0), vec2(44.0, 44.0));
        look.icon(ui, &icons::CROSS, cross.center(), 22.0, argb(PANEL_TITLE));
        if ui.interact(cross, ui.scope_id().with("store-close"), Sense::click()).clicked() {
            self.store.close_window();
        }
        cross
    }

    /// The list's pane: its head with Refresh, the controls, how many show, then the cards in columns
    /// and Install from URL.
    fn list_pane(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        pane: Rect,
        place: &StoreWindowPlace,
        plugins: &Arc<Plugins>,
    ) {
        let ctx = ui.ctx().clone();
        // its head: the title, Refresh, and the cross where no page is beside it
        let end = if place.page_width > 0.0 { pane.right() - 8.0 } else { self.store_close(ui, look, pane).left() };
        let action = if self.store.reading { tr("Reading…") } else { tr("Refresh") };
        let wide = text_width(ui.painter(), action, 17.0, Weight::Regular) + 24.0;
        let button = Rect::from_min_size(pos2(end - wide, pane.top() + 12.0), vec2(wide, 44.0));
        let ink = argb(pc::ACCENT);
        text(ui.painter(), button.center(), Align2::CENTER_CENTER, action, 17.0, Weight::Regular, ink);
        if ui.interact(button, ui.scope_id().with("store-refresh"), Sense::click()).clicked() {
            self.store.refresh(&ctx, plugins, true);
        }
        let at = pos2(pane.left() + 20.0, button.center().y);
        let (title, ink) = (tr("Browse plugins"), argb(PANEL_TITLE));
        text_in(ui.painter(), at, Align2::LEFT_CENTER, title, 22.0, Weight::Bold, ink, button.left() - at.x);
        // (over the window's rounding, which a card would stick out of)
        let foot = if place.full_screen { 0.0 } else { 10.0 };
        let mut body = Rect::from_min_max(pane.min + vec2(SIDE, HEAD), pane.max - vec2(SIDE, foot));
        if place.head_stays {
            ui.scope_builder(UiBuilder::new().id_salt("store head").max_rect(body), |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                self.store_controls(ui, place.one_row, plugins);
                body.min.y = ui.min_rect().bottom();
            });
        }
        let cards = self.store.list.as_ref().map(|l| l.cards.clone()).unwrap_or_default();
        let chosen = self.store.page.as_ref().map(|p| p.card.id.clone());
        let columns = (place.columns as usize).max(1);
        // each row as tall as its tallest card; from the list's top, how far down each starts
        let across = (body.width() - SIDE * (columns - 1) as f32) / columns as f32;
        let tall = |row: &[RegistryCard]| row.iter().map(|c| card_height(ui, c, across)).fold(0.0, f32::max);
        let tall: Vec<f32> = cards.chunks(columns).map(tall).collect();
        let head = if place.head_stays { 0.0 } else { self.store.place.head };
        let tops = tall.iter().scan(head, |y, tall| Some(std::mem::replace(y, *y + tall + SIDE))).collect();
        let at = cards.iter().position(|c| Some(&c.id) == chosen.as_ref());
        let jump = self.store.list_moves(columns, at, tops);
        let mut open = None;
        ui.scope_builder(UiBuilder::new().id_salt("store cards").max_rect(body), |ui| {
            let mut area = ScrollArea::vertical()
                .id_salt("plugin-store")
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            if let Some(to) = jump {
                area = area.vertical_scroll_offset(to);
            }
            let shown = area.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let start = ui.next_widget_position().y;
                if !place.head_stays {
                    self.store_controls(ui, place.one_row, plugins);
                    self.store.place.head = ui.next_widget_position().y - start;
                }
                let width = ui.available_width();
                for (row, tall) in cards.chunks(columns).zip(tall) {
                    let (line, _) = ui.allocate_exact_size(vec2(width, tall), Sense::hover());
                    for (i, card) in row.iter().enumerate() {
                        let left = line.left() + i as f32 * (across + SIDE);
                        let at = Rect::from_min_size(pos2(left, line.top()), vec2(across, tall));
                        if store_card(ui, card, at, Some(&card.id) == chosen.as_ref()) {
                            open = Some(card.id.clone());
                        }
                    }
                    ui.add_space(SIDE);
                }
                self.install_from_url(ui, plugins);
                ui.add_space(13.0);
            });
            self.store.place.offset = shown.state.clamped_offset().y;
            if jump.is_some() {
                self.store.place.put = shown.state.clamped_offset().y;
            }
        });
        if let Some(id) = open {
            self.store.open_page(&ctx, plugins, id);
        }
    }

    /// What is over the cards: the search with the order and which show beside it (`one_row`) or under
    /// it, then how many show, or why none do.
    fn store_controls(&mut self, ui: &mut Ui, one_row: bool, plugins: &Arc<Plugins>) {
        let width = ui.available_width();
        let mut rows = Vec::new();
        if one_row {
            let (line, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
            let show = Rect::from_min_max(pos2(line.right() - 212.0, line.top()), line.max);
            let sort = Rect::from_min_size(pos2(show.left() - SIDE - 264.0, line.top()), vec2(264.0, ROW_HEIGHT));
            let field = Rect::from_min_max(line.min + vec2(0.0, 2.0), pos2(sort.left() - SIDE, line.bottom() - 2.0));
            ui.scope_builder(UiBuilder::new().id_salt("store search").max_rect(field), |ui| {
                self.store_search(ui, plugins);
            });
            for card in [sort, show] {
                ui.painter().rect_filled(card, 22, card_fill());
            }
            rows.extend([(Control::Sort, sort), (Control::Show, show)]);
        } else {
            self.store_search(ui, plugins);
            ui.add_space(SIDE);
            let (card, _) = ui.allocate_exact_size(vec2(width, 2.0 * ROW_HEIGHT + 1.0), Sense::hover());
            ui.painter().rect_filled(card, 22, card_fill());
            let sort = Rect::from_min_size(card.min, vec2(width, ROW_HEIGHT));
            let line = Rect::from_min_size(sort.left_bottom(), vec2(width, 1.0));
            ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
            rows.extend([(Control::Sort, sort), (Control::Show, sort.translate(vec2(0.0, ROW_HEIGHT + 1.0)))]);
        }
        for (control, row) in rows {
            let (names, at) = self.store.control(control);
            let label = if control == Control::Sort { tr("Sort by") } else { tr("Show") };
            let value = names.get(at).map_or("", String::as_str);
            let y = row.center().y;
            let (left, right) = (row.left() + PLUGIN_INSET, row.right() - PLUGIN_INSET);
            let ink = argb(TAB_IDLE);
            let named = text(ui.painter(), pos2(right, y), Align2::RIGHT_CENTER, value, 15.0, Weight::Regular, ink);
            let (ink, room) = (argb(ACTIONS_ROW), named.left() - 8.0 - left);
            text_in(ui.painter(), pos2(left, y), Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink, room);
            let id = ui.scope_id().with(("store-control", control == Control::Sort));
            if ui.interact(row, id, Sense::click()).clicked() {
                self.store.choosing = Some((control, row));
                self.store.choices.open();
                #[cfg(test)]
                self.store.choices.open_whole();
            }
        }
        ui.add_space(SIDE);
        let left = ui.max_rect().left() + 4.0;
        let Some(listed) = self.store.list.clone() else { return };
        if let Some(note) = &listed.note {
            let y = ui.next_widget_position().y;
            let h = words_at(ui, note, 14.0, Weight::Regular, argb(SLIDE_VALUE), left, y, width - 8.0);
            ui.add_space(h + 8.0);
        }
        let y = ui.next_widget_position().y;
        if listed.cards.is_empty() {
            let words = if self.store.reading { tr("Reading the plugin list…") } else { listed.empty.as_str() };
            let ink = argb(ACTIONS_ROW);
            let h = words_at(ui, words, 15.0, Weight::Regular, ink, left + 12.0, y + 8.0, width - 32.0);
            ui.add_space(h + 24.0);
        } else {
            let h = words_at(ui, &listed.summary, 13.0, Weight::Regular, argb(TAB_IDLE), left, y, width - 8.0);
            ui.add_space(h + SIDE);
        }
    }

    fn store_search(&mut self, ui: &mut Ui, plugins: &Arc<Plugins>) {
        if search_box(ui, &mut self.store.query, tr("Search plugins"), "store-search") {
            self.store.search(plugins);
        }
    }

    /// Install from URL at the list's end: a repository or a file's address, and Install.
    fn install_from_url(&mut self, ui: &mut Ui, plugins: &Arc<Plugins>) {
        let width = ui.available_width().min(560.0);
        ui.scope(|ui| {
            ui.set_max_width(width);
            let (field, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
            ui.painter().rect_filled(field, 22, card_fill());
            let hint = (tr("owner/name or https://…"), argb(TAB_IDLE));
            let inside = field.shrink2(vec2(16.0, 0.0));
            line_field(ui, inside, &mut self.store.url, hint, 15.0, "store-url", 2000);
            ui.add_space(8.0);
            let words = if self.store.fetching { tr("Downloading…") } else { tr("Install from URL") };
            let ready = !self.store.fetching && !self.store.url.trim().is_empty();
            if button_rows(ui, &[(words, ready)], "install-from-url") == Some(0) {
                let ctx = ui.ctx().clone();
                self.store.install_url(&ctx, plugins);
            }
        });
    }

    /// A plugin's page in `pane`, scrolling on its own, its words at most `reading` wide: back to the
    /// list, the cross, then all the page has. `alone`: with the list not beside it, so named.
    fn page_pane(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        pane: Rect,
        reading: f32,
        alone: bool,
        plugins: &Arc<Plugins>,
    ) {
        let ctx = ui.ctx().clone();
        let Some(page) = self.store.page.clone() else { return };
        let card = page.card.clone();
        let cross = self.store_close(ui, look, pane);
        let back = Rect::from_min_size(pane.min + vec2(8.0, 12.0), vec2(44.0, 44.0));
        look.icon(ui, &icons::CHEVRON_LEFT, back.center(), 22.0, argb(PANEL_TITLE));
        if alone {
            let (at, title) = (pos2(back.right(), back.center().y), tr("Browse plugins"));
            let (ink, room) = (argb(PANEL_TITLE), cross.left() - back.right());
            text_in(ui.painter(), at, Align2::LEFT_CENTER, title, 22.0, Weight::Bold, ink, room);
        }
        if ui.interact(back, ui.scope_id().with("store-back"), Sense::click()).clicked() {
            self.store.close_page();
            return;
        }
        let width = (pane.width() - 48.0).min(reading - 48.0);
        let list = Rect::from_min_max(
            pos2(pane.center().x - width / 2.0, pane.top() + HEAD),
            pos2(pane.center().x + width / 2.0, pane.bottom()),
        );
        let mut remove = None;
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt(("plugin-store-page", card.id.as_str()))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    let (grey, bright, blue) = (argb(ACTIONS_ROW), argb(PANEL_TITLE), argb(pc::ACCENT));
                    ui.add_space(12.0);
                    // its name, and Installed
                    let room = if card.installed.is_some() { 80.0 } else { 0.0 };
                    let name = wrapped(ui.painter(), &card.name, 24.0, Weight::SemiBold, bright, width - room);
                    let size = name.size();
                    let (area, _) = ui.allocate_exact_size(vec2(width, size.y + 14.0), Sense::hover());
                    crate::look::draw_layout(ui.painter(), area.min, name, bright);
                    if card.installed.is_some() {
                        installed_flair(
                            ui.painter(),
                            area.min + vec2(size.x + 8.0, size.y / 2.0),
                            argb(TAB_IDLE),
                            argb(FLAIR),
                        );
                    }
                    // its downloads and its lines, one that opens a page clicked anywhere
                    if let Some(count) = &card.downloads_count {
                        let (area, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
                        download_mark(ui.painter(), area.min + vec2(0.0, 3.0), grey);
                        let at = pos2(area.left() + 17.0, area.center().y);
                        text(ui.painter(), at, Align2::LEFT_CENTER, count, 15.0, Weight::Regular, grey);
                    }
                    for (line, url) in page_lines(&page) {
                        let plain = |words| Span::new(words, Weight::Regular, grey);
                        let value = match url {
                            Some(_) => Span { ink: blue, underline: true, ..plain(&line.value) },
                            None => plain(&line.value),
                        };
                        let laid = wrapped_spans(
                            ui.painter(),
                            &[plain(&line.label), value, plain(&line.after)],
                            14.0,
                            19.0,
                            width,
                        );
                        let sense = if url.is_some() { Sense::click() } else { Sense::hover() };
                        let (area, tapped) = ui.allocate_exact_size(vec2(width, laid.size().y), sense);
                        crate::look::draw_layout(ui.painter(), area.min, laid, grey);
                        if let Some(url) = url
                            && tapped.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        {
                            open_web_page(ui.ctx(), url);
                        }
                    }
                    // what it does, and why it can't be turned on or its page couldn't be read
                    let told = [&page.restricted_note, &page.note].into_iter().flatten();
                    let told = told.map(|note| (note, 14.0, 19.0, Weight::Medium, grey));
                    for (words, size, line, weight, ink) in
                        std::iter::once((&card.description, 16.0, 22.0, Weight::Regular, bright)).chain(told)
                    {
                        ui.add_space(8.0);
                        let laid = wrapped_spans(ui.painter(), &[Span::new(words, weight, ink)], size, line, width);
                        let (area, _) = ui.allocate_exact_size(vec2(width, laid.size().y), Sense::hover());
                        crate::look::draw_layout(ui.painter(), area.min, laid, ink);
                    }
                    ui.add_space(20.0);
                    // Install, or Remove with Update before it; the address Install from URL takes, to pass on
                    // (a card's fill is the panel's own, or nearly)
                    let fill = code_fill();
                    let busy = self.store.fetching;
                    let mut buttons = Vec::new();
                    if card.installed.is_none() || card.update {
                        let words = if card.update { tr("Update") } else { tr("Install") };
                        buttons.push(if busy {
                            (PageButton::Get, tr("Downloading…"), argb(ACTIONS_DISABLED), fill, false)
                        } else {
                            (PageButton::Get, words, Color32::WHITE, blue, true)
                        });
                    }
                    if card.installed.is_some() {
                        let red = Color32::from_rgb(0xFF, 0x45, 0x3A);
                        buttons.push((PageButton::Remove, tr("Remove"), red, fill, true));
                    }
                    if page.repo_url.is_some() {
                        let copied = self.store.copied.as_deref() == Some(card.id.as_str());
                        let words = if copied { tr("Link copied") } else { tr("Copy link") };
                        buttons.push((PageButton::CopyLink, words, bright, fill, true));
                    }
                    match page_buttons(ui, &buttons) {
                        Some(PageButton::Get) => self.store.install(&ctx, plugins, card.id.clone()),
                        Some(PageButton::Remove) => {
                            remove = plugins.plugins().into_iter().find(|p| p.id == card.id);
                        }
                        Some(PageButton::CopyLink) => {
                            ui.ctx().copy_text(page.repo_url.clone().unwrap_or_default());
                            self.store.copied = Some(card.id.clone());
                        }
                        None => {}
                    }
                    // what's new while an update is waiting
                    if !page.notes.is_empty() {
                        ui.add_space(28.0);
                        let (area, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                        let words = tr("What's new");
                        text(ui.painter(), area.min, Align2::LEFT_TOP, words, 18.0, Weight::SemiBold, bright);
                        readme(ui, &page.notes, &mut self.store.pictures);
                    }
                    // a line across, over the README it has
                    if !page.readme.is_empty() {
                        ui.add_space(28.0);
                        let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                        ui.painter().rect_filled(rule, 0, readme_rule());
                        ui.add_space(20.0);
                        readme(ui, &page.readme, &mut self.store.pictures);
                    }
                    ui.add_space(13.0);
                });
        });
        if let Some(plugin) = remove {
            self.ask_remove(&plugin);
        }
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
    fn only_a_web_page_opens() {
        assert!(is_web_page("https://example.com") && is_web_page("HTTP://example.com/a"));
        for url in ["javascript:alert(1)", "file:///C:/x", "https://", "shell:x", "C:/x", ""] {
            assert!(!is_web_page(url), "{url}");
        }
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
