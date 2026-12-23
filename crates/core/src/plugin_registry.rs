//! The plugin store on the Plugins page (`docs/plugin-store.md`): Browse's list, a plugin's page,
//! Install, Update and Install from URL, in the app's words, over the shared store
//! (`craft_plugin_host::registry`). A download is offered on the import screen a file gets
//! ([`PluginOffer`]: what it can do, Restricted mode's note) and installed as an import is, off.
//!
//! The calls that read the network wait for it: an interface makes them off its own thread. The rest
//! read what is kept, and are quick.

use std::sync::{Arc, Mutex, PoisonError};

use craft_plugin_host::app::{Request, Response};
use craft_plugin_host::registry::{
    self as shared, Ago, Browse, Catalogue, Counted, Download, Entry, Home, Installed, Listing, Origin, Problem,
    Release, Show, Sort, Source, Store, Update, readme,
};

use crate::plugin_notices::Notices;
use crate::plugins::{PluginHeader, PluginOffer, PluginRequest, PluginResponse, Plugins};

/// ProCraft's plugin list: a GitHub repository of its own (every app reads its own list), holding
/// `plugins.json` and `stats.json` on its `main` branch, and the plugins kept in it, a folder each.
pub(crate) const REGISTRY_REPO: &str = "bearcraft-studios/procraft-plugins";

/// Whether the store shows how often a plugin was downloaded, and has the order by it. Off for now:
/// it comes back later. The counts are read and kept all the same ([`RegistryCard::downloads`]).
pub(crate) const SHOW_DOWNLOADS: bool = false;

/// Where the store reads from: ProCraft's list on GitHub.
pub(crate) fn sources() -> shared::Sources {
    shared::Sources::github(REGISTRY_REPO)
}

/// The app's way to the network for the store: a request made whole, following no redirect (the
/// store follows those it may). Android's is the one plugins' requests go through; the desktop's
/// runs `curl`.
#[uniffi::export(with_foreign)]
pub trait RegistryNetwork: Send + Sync {
    fn fetch(&self, request: PluginRequest) -> PluginResponse;
}

/// How Browse orders the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum RegistrySort {
    /// The most downloaded first.
    #[default]
    Downloads,
    /// The most recently updated first.
    Updated,
    /// The most recently listed first.
    Listed,
    /// By name, A to Z.
    Name,
}

impl From<RegistrySort> for Sort {
    fn from(sort: RegistrySort) -> Sort {
        match sort {
            RegistrySort::Downloads => Sort::Downloads,
            RegistrySort::Updated => Sort::Updated,
            RegistrySort::Listed => Sort::Listed,
            RegistrySort::Name => Sort::Name,
        }
    }
}

impl From<Sort> for RegistrySort {
    fn from(sort: Sort) -> RegistrySort {
        match sort {
            Sort::Downloads => RegistrySort::Downloads,
            Sort::Updated => RegistrySort::Updated,
            Sort::Listed => RegistrySort::Listed,
            Sort::Name => RegistrySort::Name,
        }
    }
}

impl RegistrySort {
    /// This order, or the most recently updated first for the one by downloads while they aren't shown.
    fn offered(self) -> RegistrySort {
        if self == RegistrySort::Downloads && !SHOW_DOWNLOADS { RegistrySort::Updated } else { self }
    }
}

/// Browse's sort choices, in their order.
#[uniffi::export]
pub fn registry_sorts() -> Vec<RegistrySort> {
    let all = [RegistrySort::Downloads, RegistrySort::Updated, RegistrySort::Listed, RegistrySort::Name];
    all.into_iter().filter(|sort| sort.offered() == *sort).collect()
}

/// What Browse's sort choices ([`registry_sorts`]) are called.
#[uniffi::export]
pub fn registry_sort_names() -> Vec<String> {
    let name = |sort| match sort {
        RegistrySort::Downloads => crate::tr("Most downloaded"),
        RegistrySort::Updated => crate::tr("Recently updated"),
        RegistrySort::Listed => crate::tr("Recently listed"),
        RegistrySort::Name => crate::tr("Name"),
    };
    registry_sorts().into_iter().map(|sort| name(sort).to_owned()).collect()
}

/// Which plugins Browse shows, by whether they are installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum RegistryShow {
    #[default]
    All,
    Installed,
    NotInstalled,
}

impl From<RegistryShow> for Show {
    fn from(show: RegistryShow) -> Show {
        match show {
            RegistryShow::All => Show::All,
            RegistryShow::Installed => Show::Installed,
            RegistryShow::NotInstalled => Show::NotInstalled,
        }
    }
}

impl From<Show> for RegistryShow {
    fn from(show: Show) -> RegistryShow {
        match show {
            Show::All => RegistryShow::All,
            Show::Installed => RegistryShow::Installed,
            Show::NotInstalled => RegistryShow::NotInstalled,
        }
    }
}

/// What Browse's Show choices are called, in their order.
#[uniffi::export]
pub fn registry_show_names() -> Vec<String> {
    vec![crate::tr("All").to_owned(), crate::tr("Installed only").to_owned(), crate::tr("Not installed").to_owned()]
}

/// A plugin's card in Browse.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RegistryCard {
    pub id: String,
    pub name: String,
    pub author: String,
    /// "By Jane Doe".
    pub author_line: String,
    pub description: String,
    /// `owner/name` on GitHub: its author's, or the list's own for a plugin kept in it; nothing for
    /// one the app comes with that the list doesn't have.
    pub repo: String,
    /// How often it was downloaded; none for one the app comes with that the list doesn't have: nobody
    /// counted. Not for showing: the two below are, and are none while the store shows no downloads.
    pub downloads: Option<u64>,
    /// Its downloads as a number set apart by thousands: "1,234".
    pub downloads_count: Option<String>,
    /// Its downloads in words: "1,234 downloads".
    pub downloads_text: Option<String>,
    /// When it was last updated, if known: "Updated 3 days ago".
    pub updated_text: Option<String>,
    pub tags: Vec<String>,
    /// The version installed, if it is.
    pub installed: Option<String>,
    /// A newer release than the version installed is known.
    pub update: bool,
    /// "Installed" or "Update", if either.
    pub badge: Option<String>,
}

/// What Browse shows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RegistryList {
    pub cards: Vec<RegistryCard>,
    /// "Showing 12 plugins".
    pub summary: String,
    /// A line above the list: why the list couldn't be read, and how old the one shown is.
    pub note: Option<String>,
    /// What the list says while it has no card: nothing found, or nothing to show yet.
    pub empty: String,
    /// The updates known for the plugins installed.
    pub updates: u32,
    /// The search, the order and which show by whether they are installed, as now.
    pub query: String,
    pub sort: RegistrySort,
    pub show: RegistryShow,
}

/// Some of a README's words, all in one style.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct ReadmeRun {
    pub text: String,
    #[uniffi(default = false)]
    pub bold: bool,
    #[uniffi(default = false)]
    pub italic: bool,
    /// Code among the words, in a fixed-width face.
    #[uniffi(default = false)]
    pub code: bool,
    /// The web page they open in the system's browser (http or https), if they are a link.
    #[uniffi(default = None)]
    pub link: Option<String>,
}

impl From<readme::Run> for ReadmeRun {
    fn from(run: readme::Run) -> ReadmeRun {
        ReadmeRun { text: run.text, bold: run.bold, italic: run.italic, code: run.code, link: run.link }
    }
}

/// A block of a README, as a plugin's page draws it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ReadmeBlock {
    /// A heading, 1 (the largest) to 6.
    Heading {
        level: u8,
        words: Vec<ReadmeRun>,
    },
    Paragraph {
        words: Vec<ReadmeRun>,
    },
    /// A list item: how deep, and its number in a numbered list.
    Item {
        depth: u8,
        number: Option<u32>,
        words: Vec<ReadmeRun>,
    },
    Quote {
        words: Vec<ReadmeRun>,
    },
    /// Code, its lines as written, in a fixed-width face.
    Code {
        text: String,
    },
    /// A line across.
    Rule,
    /// A picture: its caption (maybe empty), and what [`PluginRegistry::load_picture`] takes.
    Picture {
        caption: String,
        address: String,
    },
}

/// A picture of a plugin's page, read and checked: a PNG, JPEG or WebP as it came, at most
/// 2 MB and 4096 pixels a side, and its size in pixels.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RegistryPicture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl From<shared::pictures::Picture> for RegistryPicture {
    fn from(p: shared::pictures::Picture) -> RegistryPicture {
        RegistryPicture { bytes: p.bytes, width: p.width, height: p.height }
    }
}

/// A line of a plugin's page: what it says of the plugin, up to and with its colon and the space
/// after it ("Repository: "), that (its address), which is what a line that opens a page shows as
/// its link, and what comes after it, if anything (" (currently installed: 1.0.0)").
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RegistryLine {
    pub label: String,
    pub value: String,
    #[uniffi(default = "")]
    pub after: String,
}

/// The line `words` (in the app's language, "Version: {0}") with `value` at its `{0}`.
pub(crate) fn page_line(words: &str, value: &str) -> RegistryLine {
    let (label, after) = words.split_once("{0}").unwrap_or((words, ""));
    RegistryLine { label: label.to_owned(), value: value.to_owned(), after: after.to_owned() }
}

/// A plugin's page.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RegistryPage {
    pub card: RegistryCard,
    /// Its newest version, and the one installed: "Version: 1.2.0 (currently installed: 1.0.0)".
    pub version_line: Option<RegistryLine>,
    /// "By Jane Doe", and its author's page, which the name opens: on GitHub as the list knows it,
    /// else as its manifest says, once it's installed or if the app comes with it.
    pub author_line: RegistryLine,
    pub author_url: Option<String>,
    /// Where it lives: "Repository: https://github.com/owner/name", and that for the system's browser; none for
    /// one the app comes with that the list doesn't have.
    pub repo_line: Option<RegistryLine>,
    pub repo_url: Option<String>,
    /// When it was last updated: "Last update: 3 days ago".
    pub updated_line: Option<RegistryLine>,
    /// While Restricted mode keeps it from being turned on: why.
    pub restricted_note: Option<String>,
    pub readme: Vec<ReadmeBlock>,
    /// While an update is waiting: its release's notes.
    pub notes: Vec<ReadmeBlock>,
    /// Why its page couldn't be read again.
    pub note: Option<String>,
}

/// An installed plugin that has an update.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginUpdate {
    pub id: String,
    pub name: String,
    /// "1.0.0 to 1.2.0".
    pub versions: String,
}

/// What Update all did: the plugins updated and those that weren't, with why, and the words to tell.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UpdateReport {
    pub updated: Vec<String>,
    pub failed: Vec<UpdateFailure>,
    pub said: String,
}

/// A plugin Update all couldn't update, and why.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UpdateFailure {
    pub name: String,
    pub why: String,
}

/// A plugin turned off as broken, to tell once. That it is off is the interface's to keep, as where
/// a card turns it off.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginTurnedOff {
    pub id: String,
    /// Where on and off are kept: `false` is to be written under it.
    pub on_key: String,
    /// "Name 1.0.2 was turned off: why."
    pub said: String,
}

/// A line on an installed plugin's row: the plugin and what is said of it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PluginNote {
    pub id: String,
    pub text: String,
}

/// A plugin's version and author on its row: "Version 1.2.0 · By Jane Doe" (the author left out
/// when none is given).
#[uniffi::export]
pub fn plugin_byline(version: String, publisher: String) -> String {
    let version = crate::trf("Version {0}", &[("0", &version)]);
    match publisher.trim() {
        "" => version,
        author => format!("{version} \u{b7} {}", crate::trf("By {0}", &[("0", &author)])),
    }
}

/// Whether the installed plugin called `name` and described `description` shows for the search
/// `query`: each of its words is in the name or the description, in capitals or not. No words, all.
#[uniffi::export]
pub fn plugin_matches(name: String, description: String, query: String) -> bool {
    let (name, description) = (name.to_lowercase(), description.to_lowercase());
    query.to_lowercase().split_whitespace().all(|word| name.contains(word) || description.contains(word))
}

/// A download, offered on the import screen; `refused` (in `offer`) if it can't come in.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RegistryOffer {
    pub offer: PluginOffer,
    /// Its id, once read.
    pub id: String,
}

/// A download waiting on the import screen.
struct Pending {
    bytes: Vec<u8>,
    /// Where it came from; none for the app's own file.
    origin: Option<Origin>,
    id: String,
}

/// The plugin store over the plugins `plugins`, kept in a folder of its own.
#[derive(uniffi::Object)]
pub struct PluginRegistry {
    plugins: Arc<Plugins>,
    store: Store,
    network: Arc<dyn RegistryNetwork>,
    /// The list as last read or kept, read once from the disk.
    catalogue: Mutex<Option<Catalogue>>,
    /// What Browse shows of it: the search, the order (kept between runs) and whether only what is
    /// installed.
    browse: Mutex<Browse>,
    /// Why the list couldn't be read, the last time it was asked.
    problem: Mutex<Option<Problem>>,
    pending: Mutex<Option<Pending>>,
    /// `removed.json` and `broken.json`, as kept beside the list.
    notices: Notices,
    /// What was turned off as broken, on its way to being told and kept.
    turned_off: Mutex<TurnedOff>,
}

/// The plugins turned off as broken since the app started.
#[derive(Default)]
struct TurnedOff {
    /// Not yet told, each with its version.
    waiting: Vec<(PluginTurnedOff, String)>,
    /// Given to be told and kept as off: `(id, version)`. Written down as done only once the
    /// interface has kept them ([`PluginRegistry::off_kept`]); not turned off again meanwhile.
    given: Vec<(String, String)>,
}

impl std::fmt::Debug for PluginRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRegistry").field("store", &self.store).finish_non_exhaustive()
    }
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What went wrong, in the app's words.
pub(crate) fn problem_words(problem: &Problem) -> String {
    match problem {
        Problem::Unreachable(_) => crate::tr("Couldn't connect. Check your internet connection.").to_owned(),
        Problem::NotFound => crate::tr("Nothing was found at that address.").to_owned(),
        Problem::RateLimited => {
            crate::tr("GitHub has had too many requests from here. Try again in an hour.").to_owned()
        }
        Problem::Status(status) => crate::trf("The server answered {0}.", &[("0", status)]),
        Problem::Unreadable => crate::tr("What came back can't be read.").to_owned(),
        Problem::TooBig => crate::tr("This plugin is too big to download.").to_owned(),
        Problem::NotHttps => crate::tr("Only https addresses can be used.").to_owned(),
        Problem::Redirected => crate::tr("The download was sent somewhere it may not go.").to_owned(),
        Problem::NotAnAddress => crate::tr("That isn't a web address or a GitHub repository.").to_owned(),
        Problem::NoPluginFile => crate::tr("This release has no plugin file.").to_owned(),
        Problem::Size => crate::tr("The downloaded file isn't the size its release says.").to_owned(),
        Problem::Digest => crate::tr("The downloaded file doesn't match its release.").to_owned(),
        Problem::OtherPlugin => crate::tr("This file is a different plugin than the list says.").to_owned(),
    }
}

/// A day as `YYYY-MM-DD`, from seconds since 1970.
pub(crate) fn day_of(seconds: u64) -> String {
    // days since 1970 to a civil date (proleptic Gregorian)
    let days = i64::try_from(seconds / 86_400).unwrap_or(0) + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `n` with its thousands set apart: "1,234".
pub(crate) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    grouped
}

/// `n` downloads in words, its thousands set apart.
pub(crate) fn downloads_text(n: u64) -> String {
    if n == 1 {
        return crate::tr("1 download").to_owned();
    }
    crate::trf("{0} downloads", &[("0", &grouped(n))])
}

/// How long ago, in words: "3 days ago".
pub(crate) fn ago_words(ago: Ago) -> String {
    match ago {
        Ago::Moments => crate::tr("a few seconds ago").to_owned(),
        Ago::Minutes(1) => crate::tr("a minute ago").to_owned(),
        Ago::Minutes(n) => crate::trf("{0} minutes ago", &[("0", &n)]),
        Ago::Hours(1) => crate::tr("an hour ago").to_owned(),
        Ago::Hours(n) => crate::trf("{0} hours ago", &[("0", &n)]),
        Ago::Days(1) => crate::tr("a day ago").to_owned(),
        Ago::Days(n) => crate::trf("{0} days ago", &[("0", &n)]),
        Ago::Months(1) => crate::tr("a month ago").to_owned(),
        Ago::Months(n) => crate::trf("{0} months ago", &[("0", &n)]),
        Ago::Years(1) => crate::tr("a year ago").to_owned(),
        Ago::Years(n) => crate::trf("{0} years ago", &[("0", &n)]),
    }
}

/// How long ago `time` (as GitHub writes it) was, now, in words.
fn ago_of(time: &str) -> Option<String> {
    shared::seconds_of(time).map(|then| ago_words(shared::ago(then, shared::now())))
}

fn card(listing: &Listing) -> RegistryCard {
    let badge = if listing.update {
        Some(crate::tr("Update").to_owned())
    } else {
        listing.installed.as_ref().map(|_| crate::tr("Installed").to_owned())
    };
    let e = &listing.entry;
    let downloads = (!e.repo.is_empty()).then_some(listing.downloads);
    let shown = downloads.filter(|_| SHOW_DOWNLOADS);
    RegistryCard {
        id: e.id.clone(),
        name: e.name.clone(),
        author: e.author.clone(),
        author_line: crate::trf("By {0}", &[("0", &e.author)]),
        description: e.description.clone(),
        repo: e.repo.clone(),
        downloads,
        downloads_count: shown.map(grouped),
        downloads_text: shown.map(downloads_text),
        updated_text: listing.updated.as_deref().and_then(ago_of).map(|ago| crate::trf("Updated {0}", &[("0", &ago)])),
        tags: e.tags.clone(),
        installed: listing.installed.clone(),
        update: listing.update,
        badge,
    }
}

/// A release's notes (Markdown) as a page's blocks, without pictures.
pub(crate) fn notes_blocks(markdown: &str) -> Vec<ReadmeBlock> {
    page_blocks(readme::blocks(markdown).into_iter().filter(|b| b.kind != readme::Kind::Picture))
}

/// The README of the plugin at `home` as its page's blocks, with its pictures.
pub(crate) fn readme_blocks(markdown: &str, home: &Home) -> Vec<ReadmeBlock> {
    page_blocks(readme::page(markdown, home).into_iter())
}

fn page_blocks(blocks: impl Iterator<Item = readme::Block>) -> Vec<ReadmeBlock> {
    let words = |runs: Vec<readme::Run>| runs.into_iter().map(ReadmeRun::from).collect();
    blocks
        .map(|b| match b.kind {
            readme::Kind::Heading(level) => ReadmeBlock::Heading { level, words: words(b.runs) },
            readme::Kind::Paragraph => ReadmeBlock::Paragraph { words: words(b.runs) },
            readme::Kind::Item { depth, number } => ReadmeBlock::Item { depth, number, words: words(b.runs) },
            readme::Kind::Quote => ReadmeBlock::Quote { words: words(b.runs) },
            readme::Kind::Code => ReadmeBlock::Code { text: b.text },
            readme::Kind::Rule => ReadmeBlock::Rule,
            readme::Kind::Picture => ReadmeBlock::Picture { caption: b.text, address: b.picture },
        })
        .collect()
}

/// Why a plugin with nowhere to look for its updates isn't updated.
fn no_home() -> &'static str {
    crate::tr("This plugin doesn't come from a place it can be updated from.")
}

fn refused(words: String) -> RegistryOffer {
    RegistryOffer {
        offer: PluginOffer { name: String::new(), message: String::new(), refused: Some(words) },
        id: String::new(),
    }
}

impl PluginRegistry {
    /// The app's network as the shared store asks it.
    fn fetch(&self, request: Request) -> Response {
        let headers = request.headers.into_iter().map(|(name, value)| PluginHeader { name, value }).collect();
        let answer =
            self.network.fetch(PluginRequest { method: request.method, url: request.url, headers, body: request.body });
        Response {
            status: answer.status,
            headers: answer.headers.into_iter().map(|h| (h.name, h.value)).collect(),
            body: answer.body,
            error: answer.error,
        }
    }

    /// The plugins installed, as the store knows them.
    fn installed(&self) -> Vec<Installed> {
        self.plugins
            .plugins()
            .into_iter()
            .map(|p| Installed { apps_own: self.plugins.is_shipped(&p.id), id: p.id, version: p.version })
            .collect()
    }

    /// The list as kept, read from the disk the first time.
    fn catalogue(&self) -> Option<Catalogue> {
        let mut kept = locked(&self.catalogue);
        if kept.is_none() {
            *kept = self.store.kept();
        }
        kept.clone()
    }

    /// The list `kept` (none: never read) with the plugins the app comes with in it, which Browse
    /// shows whether or not the list has them, each once: by the list's entry if it lives in a folder
    /// of the list's repository, else (or if that doesn't run here) by the app's own file. Its newest
    /// version is the list's only where that is newer than the app's own and may be installed
    /// ([`PluginRegistry::offer`]).
    fn browsed(&self, kept: Option<&Catalogue>) -> Catalogue {
        let mut all = kept.cloned().unwrap_or_default();
        let here = self.installed();
        let restricted = self.plugins.restricted();
        let broken = self.notices.broken();
        for own in self.plugins.shipped().iter().filter(|own| !own.id.is_empty()) {
            let app = self.store.app();
            let entries = &mut all.registry.entries;
            if !entries.iter().any(|e| e.id == own.id && e.folder.is_some() && e.runs_in(app)) {
                entries.retain(|e| e.id != own.id);
                entries.push(Entry {
                    id: own.id.clone(),
                    name: own.name.clone(),
                    author: own.author.clone(),
                    description: own.description.clone(),
                    repo: String::new(),
                    folder: None,
                    author_url: None,
                    apps: vec![app.id.to_owned()],
                    min_app_version: Default::default(),
                    tags: Vec::new(),
                    at: 0,
                });
                all.stats.plugins.remove(&own.id);
            }
            let counted = all.stats.plugins.entry(own.id.clone()).or_default();
            let listed = counted.latest.as_ref().is_some_and(|latest| {
                shared::newer(latest, &own.version)
                    && !broken.iter().any(|b| b.id == own.id && b.versions.contains(latest))
            });
            // (removed, in Restricted mode: the app's own file, the one that runs in it)
            let held = restricted && !here.iter().any(|i| i.id == own.id);
            if (!listed || held) && counted.latest.as_ref() != Some(&own.version) {
                // (its downloads and when the list last had a new one of it stay; that one's file and
                // notes aren't this version's)
                *counted = Counted {
                    downloads: counted.downloads,
                    updated: counted.updated.take(),
                    latest: Some(own.version.clone()),
                    ..Counted::default()
                };
            }
        }
        all
    }

    /// The plugins of `catalogue` ([`PluginRegistry::browsed`]) that `browse` finds.
    fn listings(&self, catalogue: &Catalogue, browse: &Browse) -> Vec<Listing> {
        let mut installed = self.installed();
        // (those the app comes with are each in it once already, by an entry that may stand for them)
        for i in &mut installed {
            i.apps_own &= !self.plugins.shipped().iter().any(|own| own.id == i.id);
        }
        self.store.listings(catalogue, &installed, browse)
    }

    /// Browse's list from `catalogue`, as it shows now.
    fn list_of(&self, catalogue: Option<&Catalogue>) -> RegistryList {
        let browse = locked(&self.browse).clone();
        let browsed = self.browsed(catalogue);
        let cards: Vec<RegistryCard> = self.listings(&browsed, &browse).iter().map(card).collect();
        let updates = u32::try_from(self.known_updates(catalogue).len()).unwrap_or(u32::MAX);
        let note = locked(&self.problem).as_ref().map(|_| match catalogue {
            Some(c) if c.read_at > 0 => {
                crate::trf("Couldn't reach the plugin list. This is the list from {0}.", &[("0", &day_of(c.read_at))])
            }
            Some(_) => crate::tr("Couldn't reach the plugin list. This is the list kept from before.").to_owned(),
            None => crate::tr("Couldn't reach the plugin list.").to_owned(),
        });
        let empty = if catalogue.is_none() && browsed.registry.entries.is_empty() {
            crate::tr("The plugin list isn't here yet.").to_owned()
        } else if !browse.query.trim().is_empty() {
            crate::tr("No plugins found.").to_owned()
        } else {
            let any = browse.show != Show::All && !self.listings(&browsed, &Browse::default()).is_empty();
            match browse.show {
                Show::Installed if any => crate::tr("None of these plugins is installed yet.").to_owned(),
                Show::NotInstalled if any => crate::tr("All of these plugins are installed already.").to_owned(),
                _ => crate::tr("No plugins for this app yet.").to_owned(),
            }
        };
        let summary = if cards.len() == 1 {
            crate::tr("Showing 1 plugin").to_owned()
        } else {
            crate::trf("Showing {0} plugins", &[("0", &grouped(cards.len() as u64))])
        };
        RegistryList {
            cards,
            summary,
            note,
            empty,
            updates,
            query: browse.query,
            sort: browse.sort.into(),
            show: browse.show.into(),
        }
    }

    /// The listing of plugin `id`, as Browse shows it now.
    fn listing(&self, id: &str) -> Option<Listing> {
        let catalogue = self.browsed(self.catalogue().as_ref());
        let mut all = self.listings(&catalogue, &Browse { sort: Sort::Name, ..Browse::default() });
        let at = all.iter().position(|l| l.entry.id == id)?;
        Some(all.swap_remove(at))
    }

    /// The newest release of `entry` as last read: its repository's, or for a plugin in a folder of
    /// the list's, what the downloads file says.
    fn kept_release(&self, entry: &Entry) -> Option<Release> {
        match entry.folder {
            Some(_) => self.browsed(self.catalogue().as_ref()).folder_release(entry),
            None => self.store.kept_release(&entry.repo),
        }
    }

    /// Plugin `id`'s page from `release` and `readme` (none: it has none, or it was never read),
    /// and why they couldn't be read again.
    fn page_of(
        &self,
        listing: &Listing,
        release: Option<Release>,
        readme: Option<String>,
        note: Option<String>,
    ) -> RegistryPage {
        let id = &listing.entry.id;
        let info = self.plugins.plugins().into_iter().find(|p| &p.id == id);
        let newest = release.as_ref().map(|r| r.version.clone()).or_else(|| listing.latest.clone());
        let version_line = match (&newest, &info) {
            (Some(newest), Some(p)) => {
                let words = crate::tr("Version: {0} (currently installed: {1})").replace("{1}", &p.version);
                Some(page_line(&words, newest))
            }
            (Some(newest), None) => Some(page_line(crate::tr("Version: {0}"), newest)),
            (None, Some(p)) => Some(page_line(crate::tr("Installed: {0}"), &p.version)),
            (None, None) => None,
        };
        let updated = release.as_ref().and_then(|r| r.published.clone()).or_else(|| listing.updated.clone());
        let restricted_note = info
            .as_ref()
            .filter(|p| !p.on && self.plugins.restricted() && !self.plugins.is_apps_own(&p.id))
            .map(|_| crate::tr("Restricted mode is on, so community plugins don't run. Turn it off on the Plugins page to use this one.").to_owned());
        let home = listing.entry.home();
        let mut readme_blocks_read = readme.as_deref().map(|r| readme_blocks(r, &home)).unwrap_or_default();
        // none there, or not to be had: the one in the app's own file of it, its words (its pictures
        // aren't in the file)
        if readme_blocks_read.is_empty() {
            readme_blocks_read = self.plugins.shipped_readme(id).map(|r| notes_blocks(&r)).unwrap_or_default();
        }
        let updated_line =
            updated.as_deref().and_then(ago_of).map(|ago| page_line(crate::tr("Last update: {0}"), &ago));
        let listed = !listing.entry.repo.is_empty();
        let card = card(listing);
        let notes = release.as_ref().filter(|_| card.update).map(|r| notes_blocks(&r.notes)).unwrap_or_default();
        RegistryPage {
            version_line,
            author_line: page_line(crate::tr("By {0}"), &card.author),
            author_url: listing.entry.author_url.clone().or_else(|| self.plugins.author_url_of(id)),
            card,
            repo_line: listed.then(|| page_line(&format!("{}{{0}}", crate::tr("Repository: ")), &home.web())),
            repo_url: listed.then(|| home.web()),
            updated_line,
            restricted_note,
            readme: readme_blocks_read,
            notes,
            note,
        }
    }

    /// What `broken.json` as kept says, done: each installed plugin at a listed version that is on
    /// (or, in Restricted mode, kept on though not running) is turned off now and noted, once for
    /// each id and version. One that is off when its version is listed isn't marked as done: turned
    /// on by hand later, it is turned off once at the next read, and then stays on. It is marked as
    /// done only once its being off is kept ([`PluginRegistry::off_kept`]): the app closed before
    /// that, the next start does it again, rather than let it run with nothing said.
    fn turn_off_kept(&self) {
        let broken = self.notices.broken();
        if broken.is_empty() {
            return;
        }
        // (held to the end: a start and a read of the list at once turn each off once)
        let mut turned_off = locked(&self.turned_off);
        let TurnedOff { waiting, given } = &mut *turned_off;
        let applied = self.notices.applied();
        for p in self.plugins.plugins() {
            let Some(b) = broken.iter().find(|b| b.id == p.id).filter(|b| b.versions.contains(&p.version)) else {
                continue;
            };
            if !(p.on || self.plugins.kept_on_while_restricted(&p.id)) {
                continue;
            }
            let this = (p.id.clone(), p.version.clone());
            let done = applied.contains(&this)
                || given.contains(&this)
                || waiting.iter().any(|(off, version)| off.id == p.id && *version == p.version);
            if done || !self.plugins.set_on(p.id.clone(), false) {
                continue;
            }
            let said =
                crate::trf("{0} {1} was turned off: {2}", &[("0", &p.name), ("1", &p.version), ("2", &b.reason)]);
            waiting.push((PluginTurnedOff { id: p.id, on_key: p.on_key, said }, p.version));
        }
    }

    /// The updates known from what is kept, but one to a version `broken.json` lists, or of a plugin
    /// whose entry says it needs a newer app than this.
    fn known_updates(&self, catalogue: Option<&Catalogue>) -> Vec<Update> {
        let mut updates = self.store.kept_updates(catalogue, &self.installed());
        if !updates.is_empty() {
            let broken = self.notices.broken();
            updates.retain(|u| !broken.iter().any(|b| b.id == u.id && b.versions.contains(&u.latest)));
            // (an entry of its id in another repository says nothing of it)
            let app = crate::plugin_v2::app();
            let too_new = |e: &Entry, repo: &str| e.repo.eq_ignore_ascii_case(repo) && !e.runs_in(&app);
            let entry = |id: &str| catalogue.and_then(|c| c.registry.entry(id));
            updates.retain(|u| !entry(&u.id).is_some_and(|e| too_new(e, &u.repo)));
        }
        updates
    }

    /// The newest release of `entry` downloaded, and the words saying where from.
    fn download_listed(&self, entry: &Entry) -> (Result<Download, Problem>, String) {
        let source = match &entry.folder {
            Some(folder) => Source::Folder { id: entry.id.clone(), folder: folder.clone() },
            None => Source::Repo(entry.repo.clone()),
        };
        let fetch = |r: Request| self.fetch(r);
        let download = self.store.download(&source, Some(&entry.id), true, shared::now(), &fetch);
        (download, crate::trf("From github.com/{0}.", &[("0", &entry.repo)]))
    }

    /// Installed plugin `id`'s newest release downloaded from where its updates are looked for:
    /// where it came from, else its entry in the list. (An entry of the same id that is another
    /// repository's never takes its place.) None if there is no such place.
    fn download_update(&self, id: &str) -> Option<(Result<Download, Problem>, String)> {
        let catalogue = self.catalogue();
        let home = self.store.update_homes(catalogue.as_ref(), &self.installed()).remove(id)?;
        let same = |e: &&Entry| {
            let listed = e.home();
            listed.repo.eq_ignore_ascii_case(&home.repo) && listed.folder == home.folder
        };
        if let Some(entry) = catalogue.as_ref().and_then(|c| c.registry.entry(id)).filter(same) {
            return Some(self.download_listed(entry));
        }
        let from = crate::trf("From github.com/{0} (not on the plugin list).", &[("0", &home.repo)]);
        let source = match home.folder {
            Some(folder) => Source::Folder { id: id.to_owned(), folder },
            None => Source::Repo(home.repo),
        };
        let fetch = |r: Request| self.fetch(r);
        Some((self.store.download(&source, Some(id), false, shared::now(), &fetch), from))
    }

    /// Plugin `id` updated without the import screen; why not, if it wasn't. What waits on the
    /// import screen meanwhile is left as it is.
    fn update_one(&self, id: &str) -> Option<String> {
        let Some((download, from)) = self.download_update(id) else { return Some(no_home().to_owned()) };
        let waiting = match self.read_download(download, from) {
            Ok((_, waiting)) => waiting,
            Err(offer) => return Some(offer.offer.refused.unwrap_or_default()),
        };
        // (what came is another version than the one known: never an older one, nor a broken one)
        if !self.may_update_to(id, &waiting.bytes) {
            return Some(crate::tr("No updates found.").to_owned());
        }
        // (asked last: turned on, or the plugin removed, as it downloaded)
        if self.plugins.restricted() {
            return Some(crate::tr("Restricted mode is on. Turn it off to update plugins.").to_owned());
        }
        if self.plugins.update_asks(id, &waiting.bytes) {
            return Some(
                crate::tr("Its new version can do something its old one couldn't. Update it from its page.").to_owned(),
            );
        }
        self.take_in(waiting)
    }

    /// Whether the plugin file `bytes` is newer than plugin `id` here, and not at a version
    /// `broken.json` lists.
    fn may_update_to(&self, id: &str, bytes: &[u8]) -> bool {
        let Ok(package) = crate::plugin_file::read_package(bytes) else { return false };
        let version = package.manifest.version;
        self.installed().iter().any(|i| i.id == id && shared::newer(&version, &i.version))
            && !self.notices.broken().iter().any(|b| b.id == id && b.versions.contains(&version))
    }

    /// The download `waiting` installed as an import, and where it came from noted for its updates;
    /// the app's own file added again, off. What to say if it couldn't be.
    fn take_in(&self, Pending { bytes, origin, id }: Pending) -> Option<String> {
        let Some(origin) = origin else { return self.plugins.add_shipped(&id) };
        let said = self.plugins.install(bytes);
        if said.is_none() {
            self.store.installed(&id, origin);
        }
        said
    }

    /// The app's own file of the plugin `id` offered on the import screen, no network asked; none if
    /// the app doesn't come with it.
    fn offer_shipped(&self, id: &str) -> Option<RegistryOffer> {
        let bytes = self.plugins.shipped_file(id)?.to_vec();
        let offer = self.plugins.inspect(bytes.clone());
        if offer.refused.is_none() {
            *locked(&self.pending) = Some(Pending { bytes, origin: None, id: id.to_owned() });
        }
        Some(RegistryOffer { offer, id: id.to_owned() })
    }

    /// Whether the plugin file `bytes` is the plugin `id` the app comes with, newer than its own.
    fn beats_shipped(&self, id: &str, bytes: &[u8]) -> bool {
        let Ok(package) = crate::plugin_file::read_package(bytes) else { return false };
        let newer = |own: &crate::plugins::AppsOwn| shared::newer(&package.manifest.version, &own.version);
        package.manifest.id == id && self.plugins.shipped().iter().any(|own| own.id == id && newer(own))
    }

    /// A download read as an import is, checked against the id it must have, and offered: the
    /// import screen's words with where it came from, or why it can't come in.
    fn offer_download(&self, download: Result<Download, Problem>, from: String) -> RegistryOffer {
        match self.read_download(download, from) {
            Ok((offer, waiting)) => {
                let id = waiting.id.clone();
                *locked(&self.pending) = Some(waiting);
                RegistryOffer { offer, id }
            }
            Err(refused) => refused,
        }
    }

    /// A download read and checked, and the import screen's words for it; what is said if it can't
    /// come in.
    fn read_download(
        &self,
        download: Result<Download, Problem>,
        from: String,
    ) -> Result<(PluginOffer, Pending), RegistryOffer> {
        let download = match download {
            Ok(download) => download,
            Err(problem) => {
                log::warn!("a plugin wasn't downloaded from the store: {problem:?}");
                return Err(refused(problem_words(&problem)));
            }
        };
        let id = match crate::plugin_file::read_package(&download.bytes) {
            Ok(package) => package.manifest.id,
            // the import screen's own words for what it is
            Err(_) => return Err(RegistryOffer { offer: self.plugins.inspect(download.bytes), id: String::new() }),
        };
        if let Err(problem) = download.check_id(&id) {
            log::warn!("a download from the store was another plugin: {id}");
            return Err(refused(problem_words(&problem)));
        }
        let mut offer = self.plugins.inspect(download.bytes.clone());
        if offer.refused.is_some() {
            return Err(RegistryOffer { offer, id });
        }
        offer.message.push('\n');
        offer.message.push_str(&from);
        Ok((offer, Pending { bytes: download.bytes, origin: Some(download.origin), id }))
    }
}

#[uniffi::export]
impl PluginRegistry {
    /// The store over `plugins`, kept in the folder `folder` (made as needed), reaching the network
    /// through `network`.
    #[uniffi::constructor]
    pub fn new(plugins: Arc<Plugins>, folder: String, network: Arc<dyn RegistryNetwork>) -> Arc<PluginRegistry> {
        let store = Store::new(&folder, crate::plugin_v2::app(), sources());
        Arc::new(PluginRegistry::with_store(plugins, store, network, folder))
    }

    /// What Browse shows from what is kept (quick), as its search, order and choice are now. A plugin
    /// installed or removed says so on its card, but comes or goes by the choice only as the person
    /// comes back to the list ([`PluginRegistry::come_back`]) or changes what it shows.
    pub fn list(&self) -> RegistryList {
        let catalogue = self.catalogue();
        self.list_of(catalogue.as_ref())
    }

    /// Browse searched for `query` (quick): each word of it in a plugin's name, author, description,
    /// id or tags.
    pub fn search(&self, query: String) -> RegistryList {
        locked(&self.browse).query = query;
        self.come_back()
    }

    /// Browse in the order `sort` (quick), kept for the next run.
    pub fn sort_by(&self, sort: RegistrySort) -> RegistryList {
        let sort = sort.offered();
        locked(&self.browse).sort = sort.into();
        self.store.set_sort(sort.into());
        self.come_back()
    }

    /// Browse showing all the plugins, those installed or those not (quick): for this visit, so
    /// [`RegistryShow::All`] as it is opened from the Plugins page.
    pub fn show(&self, show: RegistryShow) -> RegistryList {
        locked(&self.browse).show = show.into();
        self.come_back()
    }

    /// What Browse shows as the person comes to it, or back from a plugin's page (quick): what was
    /// installed or removed meanwhile now comes or goes by its choice.
    pub fn come_back(&self) -> RegistryList {
        self.count_installed();
        self.list()
    }

    /// The list read again (if `force`, or the copy kept is over an hour old) and the installed
    /// plugins' releases read for updates (each at most every 6 hours, or every time if `force`),
    /// then what Browse shows. Reads the network: not on the interface's thread.
    pub fn refresh(&self, force: bool) -> RegistryList {
        let now = shared::now();
        let fetch = |r: Request| self.fetch(r);
        let refreshed = self.store.refresh(now, force, &fetch);
        if let Some(problem) = &refreshed.problem {
            log::info!("the plugin list wasn't read: {problem:?}");
        }
        let refreshed_now =
            refreshed.problem.is_none() && refreshed.catalogue.as_ref().is_some_and(|c| c.read_at == now);
        *locked(&self.problem) = refreshed.problem;
        if let Some(catalogue) = &refreshed.catalogue {
            *locked(&self.catalogue) = Some(catalogue.clone());
        }
        let catalogue = self.catalogue();
        // the list was read just now: its two notice files too, and what they say done
        if refreshed_now {
            self.notices.read_again(self.store.sources(), self.store.app(), &fetch);
            self.turn_off_kept();
        }
        if force {
            self.count_installed();
        }
        let age = if force { 1 } else { shared::RELEASE_AGE };
        self.store.check_updates(catalogue.as_ref(), &self.installed(), now, age, &fetch);
        self.list_of(catalogue.as_ref())
    }

    /// Check for updates (the Plugins page's): the list and every installed plugin's release read
    /// again; the words to tell, "No updates found." or how many. Reads the network: not on the
    /// interface's thread.
    pub fn check_updates(&self) -> String {
        let list = self.refresh(true);
        match list.updates {
            _ if list.note.is_some() && list.updates == 0 => list.note.unwrap_or_default(),
            0 => crate::tr("No updates found.").to_owned(),
            1 => crate::tr("1 plugin has an update.").to_owned(),
            n => crate::trf("{0} plugins have an update.", &[("0", &n)]),
        }
    }

    /// How many updates are known (quick): for the Plugins page's Browse row.
    pub fn updates_known(&self) -> u32 {
        u32::try_from(self.known_updates(self.catalogue().as_ref()).len()).unwrap_or(u32::MAX)
    }

    /// Plugin `id`'s page from what is kept (quick); none if the list doesn't show it.
    pub fn page(&self, id: String) -> Option<RegistryPage> {
        let listing = self.listing(&id)?;
        let release = self.kept_release(&listing.entry);
        let readme = self.store.kept_readme(&listing.entry.home());
        Some(self.page_of(&listing, release, readme, None))
    }

    /// Plugin `id`'s page with its release and README read again (what is kept if they can't be;
    /// nothing is asked for one the app comes with that the list doesn't have). Reads the network: not on the interface's thread.
    pub fn load_page(&self, id: String) -> Option<RegistryPage> {
        let listing = self.listing(&id)?;
        let (now, fetch) = (shared::now(), |r: Request| self.fetch(r));
        let entry = &listing.entry;
        if entry.repo.is_empty() {
            return Some(self.page_of(&listing, None, None, None));
        }
        let release = if entry.folder.is_some() {
            // (unchanged, or not to be had: as it was)
            if let Some(stats) = self.store.stats_again(now, &fetch)
                && let Some(catalogue) = locked(&self.catalogue).as_mut()
            {
                catalogue.stats = stats;
            }
            self.kept_release(entry).ok_or(Problem::NotFound)
        } else {
            self.store.release(&entry.repo, now, 0, false, &fetch)
        };
        let readme = self.store.readme(&entry.home(), now, &fetch);
        let note = match (&release, &readme) {
            (Err(problem), _) | (_, Err(problem)) if !matches!(problem, Problem::NotFound) => {
                Some(problem_words(problem))
            }
            _ => None,
        };
        // (the listing again: its update known now)
        let listing = self.listing(&id).unwrap_or(listing);
        Some(self.page_of(&listing, release.ok(), readme.ok(), note))
    }

    /// The picture at `address` (a page's): as kept if it was read in the last day, else
    /// read again; none if it can't be had or isn't a picture the store shows. Reads the network:
    /// not on the interface's thread.
    pub fn load_picture(&self, address: String) -> Option<RegistryPicture> {
        match self.store.picture(&address, shared::now(), &|r: Request| self.fetch(r)) {
            Ok(picture) => Some(picture.into()),
            Err(problem) => {
                log::info!("the plugin store's picture {address} wasn't read: {problem:?}");
                None
            }
        }
    }

    /// Listed plugin `id`'s newest release downloaded, checked and offered on the import screen;
    /// nothing kept until [`PluginRegistry::install`]. For one the app comes with, the app's own file,
    /// unless the list has a newer one that can be had. Reads the network: not on the interface's
    /// thread.
    pub fn offer(&self, id: String) -> RegistryOffer {
        let browsed = self.browsed(self.catalogue().as_ref());
        let Some(entry) = browsed.registry.entry(&id) else {
            return refused(crate::tr("This plugin isn't on the plugin list.").to_owned());
        };
        let own = self.plugins.shipped().iter().find(|own| own.id == id).map(|own| own.version.as_str());
        let newest = browsed.stats.plugins.get(&id).and_then(|c| c.latest.as_deref());
        if own.is_some()
            && newest == own
            && let Some(offered) = self.offer_shipped(&id)
        {
            return offered;
        }
        let (download, from) = self.download_listed(entry);
        // a removed one is there to install whatever becomes of the download
        let removed = own.is_some() && !self.installed().iter().any(|i| i.id == id);
        if removed
            && !download.as_ref().is_ok_and(|d| self.beats_shipped(&id, &d.bytes))
            && let Some(offered) = self.offer_shipped(&id)
        {
            return offered;
        }
        self.offer_download(download, from)
    }

    /// What Install from URL was given (`owner/name`, a GitHub address or a file's address)
    /// downloaded, checked and offered on the import screen. Reads the network: not on the
    /// interface's thread.
    pub fn offer_url(&self, text: String) -> RegistryOffer {
        // the list's own repository: a plugin in a folder of it, as listed
        let list_repo = &self.store.sources().repo;
        if let Some(folder) = shared::folder_of(&text, list_repo) {
            let entry = self.catalogue().and_then(|c| c.registry.entry_of_folder(&folder).map(|e| e.id.clone()));
            return self.offer(entry.unwrap_or_default());
        }
        let source = match shared::source_of(&text) {
            Ok(source) => source,
            Err(problem) => return refused(problem_words(&problem)),
        };
        let fetch = |r: Request| self.fetch(r);
        let catalogue = self.catalogue();
        let (download, from) = match &source {
            // the list's repository itself is no one plugin
            Source::Repo(repo) if repo.eq_ignore_ascii_case(list_repo) => return self.offer(String::new()),
            // (what was typed is never read as one)
            Source::Folder { id, .. } => return self.offer(id.clone()),
            Source::Repo(repo) => {
                let entry = catalogue.as_ref().and_then(|c| c.registry.entry_of_repo(repo));
                let from = if entry.is_some() {
                    crate::trf("From github.com/{0}.", &[("0", repo)])
                } else {
                    crate::trf("From github.com/{0} (not on the plugin list).", &[("0", repo)])
                };
                let expect = entry.map(|e| e.id.clone());
                (self.store.download(&source, expect.as_deref(), entry.is_some(), shared::now(), &fetch), from)
            }
            Source::File(url) => {
                let host = craft_plugin_host::network::host_of(url).unwrap_or_default();
                let from = crate::trf("From {0} (not on the plugin list).", &[("0", &host)]);
                (self.store.download(&source, None, false, shared::now(), &fetch), from)
            }
        };
        self.offer_download(download, from)
    }

    /// Installs the download offered, as an import (off, unless it is an update of one that is
    /// on), and notes where it came from for its updates; what to say if it couldn't be.
    pub fn install(&self) -> Option<String> {
        let Some(waiting) = locked(&self.pending).take() else {
            return Some(crate::tr("Nothing is waiting to be installed.").to_owned());
        };
        self.take_in(waiting)
    }

    /// The installed plugins an owner took off the plugin list, each with its line for the Plugins
    /// page: "Taken off the plugin list on 2026-12-01: why." They stay installed and usable.
    pub fn removed_notes(&self) -> Vec<PluginNote> {
        let removed = self.notices.removed();
        self.plugins
            .plugins()
            .into_iter()
            .filter_map(|p| {
                let r = removed.iter().find(|r| r.id == p.id)?;
                let text = crate::trf("Taken off the plugin list on {0}: {1}", &[("0", &r.date), ("1", &r.reason)]);
                Some(PluginNote { id: p.id, text })
            })
            .collect()
    }

    /// The installed plugins whose version `broken.json` (as last kept: no network) lists turned
    /// off, once for each id and version, and what to tell. A plugin turned on by hand afterwards
    /// stays on; a newer version isn't listed. Call at the app's start, once the plugins are as they
    /// were kept and before any artwork takes them up (that starts them): so none listed runs. Quick
    /// (two small files read, nothing written), so it can be waited for.
    pub fn turn_off_broken(&self) -> Vec<PluginTurnedOff> {
        self.turn_off_kept();
        self.take_turned_off()
    }

    /// What was turned off as broken since it was last asked, to tell once and to keep as off (a
    /// read of the list does it too). Say so once they are kept ([`PluginRegistry::off_kept`]):
    /// until then they are turned off again at the next start.
    pub fn take_turned_off(&self) -> Vec<PluginTurnedOff> {
        let mut turned_off = locked(&self.turned_off);
        let off = std::mem::take(&mut turned_off.waiting);
        turned_off.given.extend(off.iter().map(|(p, version)| (p.id.clone(), version.clone())));
        off.into_iter().map(|(p, _)| p).collect()
    }

    /// The plugins `ids`, given to be told as turned off, are kept as off on the disk: done, so
    /// turned on by hand they stay on, in the starts after this one too.
    pub fn off_kept(&self, ids: Vec<String>) {
        let turned_off = locked(&self.turned_off);
        let kept: Vec<_> = turned_off.given.iter().filter(|(id, _)| ids.contains(id)).cloned().collect();
        if !kept.is_empty() {
            let mut applied = self.notices.applied();
            applied.extend(kept);
            self.notices.keep_applied(&applied);
        }
    }

    /// The installed plugins with an update known (quick), by name.
    pub fn updates(&self) -> Vec<PluginUpdate> {
        let catalogue = self.catalogue();
        let names: Vec<(String, String)> = self.plugins.plugins().into_iter().map(|p| (p.id, p.name)).collect();
        let mut updates: Vec<PluginUpdate> = self
            .known_updates(catalogue.as_ref())
            .into_iter()
            .map(|u| PluginUpdate {
                name: names.iter().find(|(id, _)| *id == u.id).map(|(_, n)| n.clone()).unwrap_or_else(|| u.id.clone()),
                versions: crate::trf("{0} to {1}", &[("0", &u.installed), ("1", &u.latest)]),
                id: u.id,
            })
            .collect();
        updates.sort_by_key(|u| u.name.to_lowercase());
        updates
    }

    /// Installed plugin `id`'s newest release downloaded, checked and offered on the import
    /// screen: from where it came from, or its entry in the list. Reads the network: not on the
    /// interface's thread.
    pub fn offer_update(&self, id: String) -> RegistryOffer {
        match self.download_update(&id) {
            Some((download, from)) => self.offer_download(download, from),
            None => refused(no_home().to_owned()),
        }
    }

    /// Every update known installed, one after the other, each as the import screen would have
    /// it, but without asking: one whose new version can do something its old one couldn't, or takes
    /// another plugin's place, is left for its page. One failing doesn't stop the rest. Not while
    /// Restricted mode is on. Reads the network: not on the interface's thread.
    pub fn update_all(&self) -> UpdateReport {
        let (mut updated, mut failed) = (Vec::new(), Vec::new());
        if self.plugins.restricted() {
            let said = crate::tr("Restricted mode is on. Turn it off to update plugins.").to_owned();
            return UpdateReport { updated, failed, said };
        }
        let updates = self.updates();
        if updates.is_empty() {
            return UpdateReport { updated, failed, said: crate::tr("No updates found.").to_owned() };
        }
        for update in updates {
            match self.update_one(&update.id) {
                None => updated.push(update.name),
                Some(why) => failed.push(UpdateFailure { name: update.name, why }),
            }
        }
        let mut lines = Vec::new();
        match updated.len() {
            0 => {}
            1 => lines.push(crate::tr("1 plugin updated.").to_owned()),
            n => lines.push(crate::trf("{0} plugins updated.", &[("0", &n)])),
        }
        for f in &failed {
            lines.push(crate::trf("{0} wasn't updated: {1}", &[("0", &f.name), ("1", &f.why)]));
        }
        UpdateReport { updated, failed, said: lines.join("\n") }
    }

    /// The download offered let go.
    pub fn decline(&self) {
        *locked(&self.pending) = None;
    }

    /// Plugin `id` removed on the Plugins page: where it came from forgotten.
    pub fn forget(&self, id: String) {
        self.store.forget(&id);
    }
}

impl PluginRegistry {
    /// The plugins installed now are those Browse's Show choice goes by.
    fn count_installed(&self) {
        let now = self.plugins.plugins().into_iter().map(|p| p.id).collect();
        locked(&self.browse).installed_then = Some(now);
    }

    /// The store over `plugins` kept in `folder`, reading from `sources` rather than GitHub: a list
    /// of one's own, or a test's server.
    pub fn reading_from(
        plugins: Arc<Plugins>,
        folder: String,
        network: Arc<dyn RegistryNetwork>,
        sources: shared::Sources,
    ) -> Arc<PluginRegistry> {
        let store = Store::new(&folder, crate::plugin_v2::app(), sources);
        Arc::new(PluginRegistry::with_store(plugins, store, network, folder))
    }

    /// The store `store` over `plugins`.
    pub(crate) fn with_store(
        plugins: Arc<Plugins>,
        store: Store,
        network: Arc<dyn RegistryNetwork>,
        folder: String,
    ) -> PluginRegistry {
        let sort = RegistrySort::from(store.sort()).offered().into();
        PluginRegistry {
            plugins,
            store,
            network,
            browse: Mutex::new(Browse { sort, ..Browse::default() }),
            catalogue: Mutex::new(None),
            problem: Mutex::new(None),
            pending: Mutex::new(None),
            notices: Notices::new(folder),
            turned_off: Mutex::default(),
        }
    }
}
