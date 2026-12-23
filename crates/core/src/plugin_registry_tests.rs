//! The plugin store in the app: Browse from a list served by a fake network (as a local server would
//! serve it), a plugin's page, Install showing what it can do before anything is kept and keeping it
//! off, Update, Install from URL, offline, and Remove forgetting where it came from.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::plugin_registry::{
    PluginRegistry, PluginTurnedOff, ReadmeBlock, ReadmeRun, RegistryLine, RegistryList, RegistryNetwork, RegistryShow,
    RegistrySort, day_of, downloads_text, page_line, plugin_byline, plugin_matches, registry_sort_names,
    registry_sorts,
};
use crate::plugins::{PluginHeader, PluginRequest, PluginResponse, Plugins};

/// A network of fixed answers by address; one it doesn't know answers 404, and while it is down
/// nothing answers.
#[derive(Default)]
struct Net {
    answers: Mutex<HashMap<String, PluginResponse>>,
    down: AtomicBool,
    asked: Mutex<Vec<String>>,
}

impl Net {
    fn answer(&self, url: &str, status: u16, headers: &[(&str, &str)], body: &[u8]) {
        let headers =
            headers.iter().map(|(n, v)| PluginHeader { name: (*n).to_owned(), value: (*v).to_owned() }).collect();
        let answer = PluginResponse { status, headers, body: body.to_vec(), error: None };
        self.answers.lock().unwrap().insert(url.to_owned(), answer);
    }
}

impl RegistryNetwork for Net {
    fn fetch(&self, request: PluginRequest) -> PluginResponse {
        self.asked.lock().unwrap().push(request.url.clone());
        if self.down.load(Ordering::SeqCst) {
            return PluginResponse {
                status: 0,
                headers: Vec::new(),
                body: Vec::new(),
                error: Some("offline".to_owned()),
            };
        }
        self.answers.lock().unwrap().get(&request.url).cloned().unwrap_or(PluginResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
            error: None,
        })
    }
}

// ProCraft's own list, not another app's
const LIST: &str = "https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/plugins.json";
const STATS: &str = "https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/stats.json";
const REMOVED: &str = "https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/removed.json";
const BROKEN: &str = "https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/broken.json";
/// Words in no style of their own.
fn plain(text: &str) -> Vec<ReadmeRun> {
    vec![ReadmeRun { text: text.to_owned(), ..ReadmeRun::default() }]
}

/// A page's line as it reads.
fn said(line: &Option<RegistryLine>) -> Option<String> {
    line.as_ref().map(|l| format!("{}{}{}", l.label, l.value, l.after))
}

const RELEASE: &str = "https://api.github.com/repos/jane/hello/releases/latest";
const README: &str = "https://raw.githubusercontent.com/jane/hello/HEAD/README.md";
const HELLO: &str = "jane.hello";

fn dir(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-registry-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

/// A version 2 plugin file of `id` at `version`, doing nothing.
fn plugin_file(id: &str, version: &str) -> Vec<u8> {
    plugin_file_with(id, version, json!({}))
}

/// [plugin_file]'s, its manifest given the fields of `more` as well.
fn plugin_file_with(id: &str, version: &str, more: serde_json::Value) -> Vec<u8> {
    let mut manifest = json!({
        "id": id, "name": "Hello", "version": version, "minAppVersion": "0.0.1", "api": 1,
        "author": "Jane Doe", "description": "Says hello.", "apps": { "procraft": "0.0.1" }
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        manifest[key] = value.clone();
    }
    let module = crate::plugin_host::tests::module(
        r#"(func (export "procraft_start") (result i32) i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32) i32.const 0)"#,
    );
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, &module);
    zip.finish()
}

/// The list with `jane.hello`, its downloads, its README, and its release `version` carrying `file`
/// (its size and SHA-256 as they are).
fn serve(net: &Net, version: &str, file: &[u8]) {
    let list = json!({ "schema": 1, "plugins": [{
        "id": HELLO, "name": "Hello", "author": "Jane Doe", "description": "Says hello.",
        "repo": "jane/hello", "apps": ["procraft", "tooncraft"], "tags": ["example"]
    }]});
    net.answer(LIST, 200, &[], list.to_string().as_bytes());
    net.answer(
        STATS,
        200,
        &[],
        br#"{"plugins": {"jane.hello": {"downloads": 1234, "updated": "2026-12-01T10:00:00Z"}}}"#,
    );
    net.answer(README, 200, &[], b"# Hello\n\nSays **hello**.\n\n- one\n- two");
    let asset = format!("https://github.com/jane/hello/releases/download/v{version}/hello.craft-plugin");
    let release = json!({
        "tag_name": format!("v{version}"), "published_at": "2026-12-01T10:00:00Z", "body": "Better hello.",
        "assets": [{ "name": "hello.craft-plugin", "browser_download_url": asset, "size": file.len(),
            "digest": format!("sha256:{}", craft_plugin_host::digest::sha256(file)) }]
    });
    // (a new release has a new ETag)
    net.answer(RELEASE, 200, &[("ETag", &format!("\"{version}\""))], release.to_string().as_bytes());
    net.answer(&asset, 302, &[("Location", "https://release-assets.githubusercontent.com/hello")], b"");
    net.answer("https://release-assets.githubusercontent.com/hello", 200, &[], file);
}

fn registry(name: &str) -> (Arc<PluginRegistry>, Arc<Plugins>, Arc<Net>, String) {
    let folder = dir(name);
    let plugins = Plugins::with_store(format!("{folder}/plugins"));
    let net = Arc::new(Net::default());
    let registry = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    (registry, plugins, net, folder)
}

#[test]
fn the_store_reads_procraft_s_own_list_and_its_downloads() {
    assert_eq!(crate::plugin_registry::REGISTRY_REPO, "bearcraft-studios/procraft-plugins");
    let sources = crate::plugin_registry::sources();
    assert_eq!((sources.list.as_str(), sources.stats.as_str()), (LIST, STATS));
    let (registry, _plugins, net, folder) = registry("own-list");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    let list = registry.refresh(true);
    assert_eq!((list.note, list.cards.len()), (None, 1));
    // the list and its downloads, from ProCraft's repository and nowhere else
    let asked = net.asked.lock().unwrap().clone();
    let lists: Vec<&str> = asked.iter().map(String::as_str).filter(|u| u.ends_with(".json")).collect();
    assert_eq!(lists, [LIST, STATS, REMOVED, BROKEN]);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn browse_lists_the_plugins_for_this_app_with_their_downloads_found_and_sorted() {
    let (registry, _plugins, net, folder) = registry("browse");
    // nothing read yet: nothing to show, and why
    let empty = registry.list();
    assert!(empty.cards.is_empty());
    assert_eq!(empty.empty, "The plugin list isn't here yet.");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    let list = registry.refresh(false);
    assert_eq!(list.note, None);
    let card = &list.cards[0];
    assert_eq!((card.id.as_str(), card.author_line.as_str(), card.badge.as_deref()), (HELLO, "By Jane Doe", None));
    // its downloads read, but not for showing
    assert_eq!((card.downloads, &card.downloads_count, &card.downloads_text), (Some(1234), &None, &None));
    assert!(card.updated_text.as_deref().is_some_and(|u| u.starts_with("Updated ") && u.ends_with(" ago")), "{card:?}");
    assert_eq!(card.tags, ["example"]);
    assert_eq!(list.summary, "Showing 1 plugin");
    // the order kept for the next run, and only what is installed
    assert_eq!(registry.sort_by(RegistrySort::Name).sort, RegistrySort::Name);
    let only = registry.show(RegistryShow::Installed);
    assert!(only.cards.is_empty() && only.show == RegistryShow::Installed);
    assert_eq!(only.empty, "None of these plugins is installed yet.");
    registry.show(RegistryShow::All);
    // searched, from what is kept, at once
    assert_eq!(registry.search("HELLO jane".to_owned()).cards.len(), 1);
    let none = registry.search("nothing like it".to_owned());
    assert!(none.cards.is_empty());
    assert_eq!(none.empty, "No plugins found.");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn no_order_goes_by_the_downloads_while_they_aren_t_shown_and_browse_starts_with_the_recently_updated() {
    use RegistrySort::{Downloads, Listed, Name, Updated};
    assert_eq!(registry_sorts(), [Updated, Listed, Name]);
    assert_eq!(registry_sort_names(), ["Recently updated", "Recently listed", "Name"]);
    let (registry, plugins, net, folder) = registry("orders");
    assert_eq!(registry.list().sort, Updated, "a store never opened, whose own first order is by downloads");
    assert_eq!(registry.sort_by(Downloads).sort, Updated);
    // one kept is the next run's
    registry.sort_by(Listed);
    let again = PluginRegistry::new(plugins, format!("{folder}/plugin-store"), net);
    assert_eq!(again.list().sort, Listed);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn install_shows_what_it_can_do_first_keeps_nothing_until_accepted_and_keeps_it_off() {
    let (registry, plugins, net, folder) = registry("install");
    let file = plugin_file(HELLO, "1.0.0");
    serve(&net, "1.0.0", &file);
    registry.refresh(true);
    plugins.set_restricted(true);
    let offered = registry.offer(HELLO.to_owned());
    assert_eq!(offered.offer.refused, None);
    assert_eq!((offered.id.as_str(), offered.offer.name.as_str()), (HELLO, "Hello"));
    // what it can do, Restricted mode's note (on as the app is installed) and where it's from
    let words = &offered.offer.message;
    assert!(words.contains("anything ProCraft can do"), "{words}");
    assert!(words.contains("Restricted mode is on"), "{words}");
    assert!(words.ends_with("From github.com/jane/hello."), "{words}");
    // nothing kept until it is accepted; let go, nothing waits
    assert!(plugins.plugins().iter().all(|p| p.id != HELLO));
    registry.decline();
    assert_eq!(registry.install().as_deref(), Some("Nothing is waiting to be installed."));
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    let hello = plugins.plugins().into_iter().find(|p| p.id == HELLO).unwrap();
    assert!(!hello.on, "installed off");
    // its page: installed, off, and why it can't be turned on; what it can do, for its card
    let page = registry.load_page(HELLO.to_owned()).unwrap();
    assert_eq!(page.card.installed.as_deref(), Some("1.0.0"));
    let can_do = plugins.what_it_can_do(HELLO.to_owned()).unwrap();
    assert!(can_do.contains("anything ProCraft can do") && words.contains(&can_do), "{can_do}");
    assert!(page.restricted_note.is_some());
    assert_eq!(page.card.badge.as_deref(), Some("Installed"));
    assert_eq!(said(&page.version_line).as_deref(), Some("Version: 1.0.0 (currently installed: 1.0.0)"));
    assert!(
        page.updated_line.as_ref().is_some_and(|u| u.label == "Last update: " && u.value.ends_with(" ago")),
        "{:?}",
        page.updated_line
    );
    assert_eq!(
        (said(&page.repo_line).unwrap().as_str(), page.repo_url.as_deref().unwrap()),
        ("Repository: https://github.com/jane/hello", "https://github.com/jane/hello")
    );
    assert_eq!((page.author_line.label.as_str(), page.author_line.value.as_str()), ("By ", "Jane Doe"));
    assert_eq!(page.readme.first(), Some(&ReadmeBlock::Heading { level: 1, words: plain("Hello") }));
    assert_eq!(page.readme.get(1), Some(&ReadmeBlock::Paragraph { words: hello_words() }));
    // what's new is said only while an update waits
    assert!(page.notes.is_empty(), "{:?}", page.notes);
    // turned on once Restricted mode is off
    assert!(!plugins.set_on(HELLO.to_owned(), true));
    plugins.set_restricted(false);
    assert!(plugins.set_on(HELLO.to_owned(), true));
    let page = registry.page(HELLO.to_owned()).unwrap();
    assert_eq!(page.restricted_note, None);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_download_that_isn_t_the_listed_plugin_or_its_release_is_refused() {
    let (registry, plugins, net, folder) = registry("refused");
    serve(&net, "1.0.0", &plugin_file("mallory.hello", "1.0.0"));
    registry.refresh(true);
    let offered = registry.offer(HELLO.to_owned());
    assert_eq!(offered.offer.refused.as_deref(), Some("This file is a different plugin than the list says."));
    assert_eq!(registry.install().as_deref(), Some("Nothing is waiting to be installed."));
    // a file changed after its release was made
    let file = plugin_file(HELLO, "1.0.0");
    serve(&net, "1.0.0", &file);
    net.answer("https://release-assets.githubusercontent.com/hello", 200, &[], &plugin_file(HELLO, "1.0.1"));
    let offered = registry.offer(HELLO.to_owned());
    assert!(offered.offer.refused.is_some());
    // not a plugin at all: the import screen's own words
    net.answer("https://example.com/x.craft-plugin", 200, &[], b"not a zip");
    let offered = registry.offer_url("https://example.com/x.craft-plugin".to_owned());
    assert_eq!(offered.offer.refused.as_deref(), Some(crate::plugin_file::Refusal::NotAPlugin.text()));
    // an address that isn't https, nothing asked of the network
    net.asked.lock().unwrap().clear();
    let offered = registry.offer_url("http://example.com/x.craft-plugin".to_owned());
    assert_eq!(offered.offer.refused.as_deref(), Some("Only https addresses can be used."));
    assert!(net.asked.lock().unwrap().is_empty());
    assert!(plugins.plugins().is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_update_is_known_shown_and_installed_keeping_the_plugin_on() {
    let (registry, plugins, net, folder) = registry("update");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    registry.refresh(true);
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    plugins.set_restricted(false);
    assert!(plugins.set_on(HELLO.to_owned(), true));
    assert_eq!(registry.updates_known(), 0);
    // a new release
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    let page = registry.load_page(HELLO.to_owned()).unwrap();
    assert!(page.card.update);
    assert_eq!(said(&page.version_line).as_deref(), Some("Version: 1.1.0 (currently installed: 1.0.0)"));
    assert_eq!(
        page.notes,
        [ReadmeBlock::Paragraph { words: plain("Better hello.") }],
        "what's new, before it is taken"
    );
    assert_eq!(page.card.badge.as_deref(), Some("Update"));
    assert_eq!(registry.updates_known(), 1);
    let list = registry.list();
    assert_eq!((list.updates, list.cards[0].badge.as_deref()), (1, Some("Update")));
    // installed by a tap, after the import screen again
    let offered = registry.offer(HELLO.to_owned());
    assert!(offered.offer.message.contains("Version 1.1.0"), "{}", offered.offer.message);
    assert_eq!(registry.install(), None);
    let hello = plugins.plugins().into_iter().find(|p| p.id == HELLO).unwrap();
    assert_eq!((hello.version.as_str(), hello.on), ("1.1.0", true));
    assert_eq!(registry.updates_known(), 0);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_page_links_its_author_and_a_funding_address_is_no_trouble() {
    let (registry, _plugins, net, folder) = registry("links");
    let links = json!({ "authorUrl": "https://example.com/jane", "fundingUrl": "https://example.com/support" });
    serve(&net, "1.0.0", &plugin_file_with(HELLO, "1.0.0", links));
    registry.refresh(true);
    let page = registry.load_page(HELLO.to_owned()).unwrap();
    assert!(page.updated_line.is_some());
    // its author's page is whose repository it is, whatever its manifest says once it's installed
    assert_eq!(page.author_url.as_deref(), Some("https://github.com/jane"));
    // the address copied from the page is one Install from URL takes
    assert_eq!(page.repo_url.as_deref(), Some("https://github.com/jane/hello"));
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    let page = registry.load_page(HELLO.to_owned()).unwrap();
    assert_eq!(page.author_url.as_deref(), Some("https://github.com/jane"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn offline_browse_shows_the_list_kept_and_says_how_old_it_is() {
    let (registry, _plugins, net, folder) = registry("offline");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    registry.refresh(true);
    assert!(registry.load_page(HELLO.to_owned()).is_some_and(|p| p.note.is_none()));
    net.down.store(true, Ordering::SeqCst);
    // a store opened again later (a new start), offline
    let plugins = Plugins::with_store(format!("{folder}/plugins"));
    let again = PluginRegistry::new(plugins, format!("{folder}/plugin-store"), net.clone());
    let list = again.refresh(true);
    assert_eq!(list.cards.len(), 1);
    let today = day_of(craft_plugin_host::registry::now());
    assert_eq!(list.note, Some(format!("Couldn't reach the plugin list. This is the list from {today}.")));
    // its page from what was kept
    assert!(again.load_page(HELLO.to_owned()).is_some_and(|p| !p.readme.is_empty()));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn install_from_url_says_where_it_came_from_and_removing_it_forgets_that() {
    let (registry, plugins, net, folder) = registry("url");
    let file = plugin_file(HELLO, "1.0.0");
    serve(&net, "1.0.0", &file);
    // a repository, before the list was ever read: not on the plugin list as far as it knows
    let offered = registry.offer_url("https://github.com/jane/hello".to_owned());
    assert!(
        offered.offer.message.ends_with("From github.com/jane/hello (not on the plugin list)."),
        "{}",
        offered.offer.message
    );
    registry.decline();
    // a file's own address
    net.answer("https://example.com/hello.craft-plugin", 200, &[], &file);
    let offered = registry.offer_url("https://example.com/hello.craft-plugin".to_owned());
    assert!(offered.offer.message.ends_with("From example.com (not on the plugin list)."), "{}", offered.offer.message);
    assert_eq!(registry.install(), None);
    assert!(plugins.plugins().iter().any(|p| p.id == HELLO));
    // a file's address gives no updates; removed, it is forgotten
    let store = craft_plugin_host::registry::Store::new(
        format!("{folder}/plugin-store"),
        crate::plugin_v2::app(),
        crate::plugin_registry::sources(),
    );
    assert_eq!(store.origin(HELLO).map(|o| o.repo), Some(None));
    assert!(plugins.remove(HELLO.to_owned()).is_some());
    registry.forget(HELLO.to_owned());
    assert_eq!(store.origin(HELLO), None);
    // what isn't an address
    let offered = registry.offer_url("jane".to_owned());
    assert_eq!(offered.offer.refused.as_deref(), Some("That isn't a web address or a GitHub repository."));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn days_and_downloads_read_as_people_write_them() {
    assert_eq!(day_of(0), "1970-01-01");
    assert_eq!(day_of(951_782_400), "2000-02-29");
    assert_eq!(day_of(1_700_000_000), "2023-11-14");
    assert_eq!(day_of(1_798_675_200), "2026-12-31");
    assert_eq!(downloads_text(1), "1 download");
    assert_eq!(downloads_text(0), "0 downloads");
    assert_eq!(downloads_text(999), "999 downloads");
    assert_eq!(downloads_text(1_000), "1,000 downloads");
    assert_eq!(downloads_text(1_234_567), "1,234,567 downloads");
}

// Plugins in folders of the list's repository, and pictures

const LIST_REPO: &str = "bearcraft-studios/procraft-plugins";
const TOOLS: &str = "org.example.tools";
const TOOLS_README: &str =
    "https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/HEAD/plugins/tools/README.md";
const TOOLS_SHOT: &str = "bearcraft-studios/procraft-plugins/HEAD/plugins/tools/screenshots/1.png";

/// A PNG's header, of 16 by 10 pixels.
fn png() -> Vec<u8> {
    [&b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR"[..], &16_u32.to_be_bytes(), &10_u32.to_be_bytes()].concat()
}

/// The list with `org.example.tools` in its folder `tools`, at `version` with `file`, its README
/// and its picture.
fn serve_folder(net: &Net, version: &str, file: &[u8]) {
    let list = json!({ "schema": 1, "plugins": [], "folders": [{
        "id": TOOLS, "name": "Tools", "author": "Bearcraft Studios", "description": "More tools.",
        "folder": "tools", "apps": ["procraft"], "authorUrl": "https://github.com/someone", "picture": "screenshots/1.png"
    }]});
    net.answer(LIST, 200, &[], list.to_string().as_bytes());
    let url = format!("https://github.com/{LIST_REPO}/releases/download/tools-{version}/tools.craft-plugin");
    let stats = json!({ "plugins": { TOOLS: {
        "downloads": 12, "latest": version, "updated": "2026-12-20T10:00:00Z", "url": url, "size": file.len(),
        "sha256": craft_plugin_host::digest::sha256(file), "notes": "- Better.\n\n![no](screenshots/1.png)"
    }}});
    net.answer(STATS, 200, &[("ETag", &format!("\"{version}\""))], stats.to_string().as_bytes());
    net.answer(&url, 302, &[("Location", "https://release-assets.githubusercontent.com/tools")], b"");
    net.answer("https://release-assets.githubusercontent.com/tools", 200, &[], file);
    let readme = b"# Tools\n\n![The panel](screenshots/1.png)\n![away](https://example.com/a.png)\n![up](../kit/a.png)";
    net.answer(TOOLS_README, 200, &[], readme);
    net.answer(&format!("https://raw.githubusercontent.com/{TOOLS_SHOT}"), 200, &[], &png());
}

#[test]
fn a_plugin_in_a_folder_of_the_list_s_repository_shows_installs_and_updates_like_any_other() {
    let (registry, plugins, net, folder) = registry("folder");
    serve_folder(&net, "1.0.0", &plugin_file(TOOLS, "1.0.0"));
    let list = registry.refresh(true);
    assert_eq!(list.cards.len(), 1);
    let card = &list.cards[0];
    assert_eq!(card.repo, LIST_REPO);
    // (the picture its entry names is nobody's to ask for)
    assert!(net.asked.lock().unwrap().iter().all(|url| !url.ends_with(".png")));
    assert_eq!((card.downloads, card.installed.as_deref()), (Some(12), None));
    // its page: its README from its folder, its own picture and no other, its notes without any
    let page = registry.load_page(TOOLS.to_owned()).unwrap();
    assert_eq!(page.author_url.as_deref(), Some("https://github.com/someone"));
    assert_eq!(page.note, None);
    assert_eq!(said(&page.version_line).as_deref(), Some("Version: 1.0.0"));
    assert_eq!(
        said(&page.repo_line),
        Some(format!("Repository: https://github.com/{LIST_REPO}/tree/HEAD/plugins/tools"))
    );
    assert_eq!(page.repo_url, Some(format!("https://github.com/{LIST_REPO}/tree/HEAD/plugins/tools")));
    assert_eq!(
        page.readme,
        [
            ReadmeBlock::Heading { level: 1, words: plain("Tools") },
            ReadmeBlock::Picture { caption: "The panel".to_owned(), address: TOOLS_SHOT.to_owned() },
        ]
    );
    assert!(page.notes.is_empty(), "{:?}", page.notes);
    let picture = registry.load_picture(TOOLS_SHOT.to_owned()).unwrap();
    assert_eq!((picture.width, picture.height, picture.bytes), (16, 10, png()));
    assert_eq!(registry.load_picture("https://example.com/a.png".to_owned()), None);
    // installed, off, after the import screen
    let offered = registry.offer(TOOLS.to_owned());
    assert_eq!(offered.offer.refused, None);
    assert!(
        offered.offer.message.ends_with("From github.com/bearcraft-studios/procraft-plugins."),
        "{}",
        offered.offer.message
    );
    assert_eq!(registry.install(), None);
    assert!(plugins.plugins().iter().any(|p| p.id == TOOLS && !p.on));
    assert_eq!(registry.updates_known(), 0);
    assert_eq!(registry.list().cards[0].badge.as_deref(), Some("Installed"));
    // a new version, known once its page is opened, and taken from the folder's address on GitHub
    serve_folder(&net, "1.1.0", &plugin_file(TOOLS, "1.1.0"));
    let page = registry.load_page(TOOLS.to_owned()).unwrap();
    assert!(page.card.update);
    assert_eq!(said(&page.version_line).as_deref(), Some("Version: 1.1.0 (currently installed: 1.0.0)"));
    assert_eq!((registry.updates_known(), registry.check_updates().as_str()), (1, "1 plugin has an update."));
    let offered = registry.offer_url(format!("https://github.com/{LIST_REPO}/tree/main/plugins/tools"));
    assert!(offered.offer.message.contains("Version 1.1.0"), "{}", offered.offer.message);
    assert_eq!(registry.install(), None);
    assert_eq!(registry.updates_known(), 0);
    // the repository as a whole is no one plugin, nor is a folder the list doesn't have
    for text in [LIST_REPO.to_owned(), format!("https://github.com/{LIST_REPO}/tree/main/plugins/kit")] {
        let offered = registry.offer_url(text);
        assert_eq!(offered.offer.refused.as_deref(), Some("This plugin isn't on the plugin list."));
    }
    // GitHub's API was never asked: its hourly allowance is for the others
    assert!(net.asked.lock().unwrap().iter().all(|u| !u.starts_with("https://api.github.com")));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_plugin_the_app_comes_with_shows_installed_and_updates_from_its_folder() {
    let folder = dir("folder-core");
    let (first, next) = (plugin_file(TOOLS, "1.0.0"), plugin_file(TOOLS, "1.1.0"));
    let store = Some(std::path::PathBuf::from(format!("{folder}/plugins")));
    let plugins = Plugins::shipping(store.clone(), &[("tools", &first)]);
    let net = Arc::new(Net::default());
    let registry = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    serve_folder(&net, "1.0.0", &first);
    let list = registry.refresh(true);
    assert_eq!((list.cards.len(), list.cards[0].badge.as_deref(), list.updates), (1, Some("Installed"), 0));
    assert!(plugins.set_on(TOOLS.to_owned(), true), "its own plugins run in Restricted mode");
    // a newer one: offered with what Restricted mode does to a file the app didn't come with
    serve_folder(&net, "1.1.0", &next);
    assert_eq!(registry.refresh(true).updates, 1);
    let offered = registry.offer(TOOLS.to_owned());
    assert!(offered.offer.message.contains("Restricted mode is on"), "{}", offered.offer.message);
    assert_eq!(registry.install(), None);
    let page = registry.page(TOOLS.to_owned()).unwrap();
    assert!(page.restricted_note.is_some() && !page.card.update, "{page:?}");
    // the app started again with the older file of its own leaves the newer one
    drop(registry);
    let again = Plugins::shipping(store, &[("tools", &first)]);
    assert_eq!(again.plugins()[0].version, "1.1.0");
    let _ = std::fs::remove_dir_all(folder);
}

/// An app coming with Tools at `version`, kept in `folder`, and its store.
fn app_with_tools(folder: &str, version: &str) -> (Arc<PluginRegistry>, Arc<Plugins>, Arc<Net>) {
    app_with(folder, plugin_file(TOOLS, version))
}

/// An app coming with the plugin file `file`, kept in `folder`, and its store.
fn app_with(folder: &str, file: Vec<u8>) -> (Arc<PluginRegistry>, Arc<Plugins>, Arc<Net>) {
    let file: &'static [u8] = Box::leak(file.into_boxed_slice());
    let files: &'static [(&'static str, &'static [u8])] = Box::leak(Box::new([("tools", file)]));
    let plugins = Plugins::shipping(Some(std::path::PathBuf::from(format!("{folder}/plugins"))), files);
    plugins.use_shipped_files(files);
    let net = Arc::new(Net::default());
    (PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone()), plugins, net)
}

#[test]
fn a_removed_plugin_of_the_app_s_is_in_browse_and_installed_from_there_with_no_network() {
    let folder = dir("own-offline");
    let (registry, plugins, _) = app_with_tools(&folder, "1.0.0");
    // here: in Browse as installed, though no list was ever read
    let list = registry.list();
    assert_eq!((list.cards.len(), list.cards[0].badge.as_deref()), (1, Some("Installed")));
    assert!(plugins.set_on(TOOLS.to_owned(), true));
    assert!(plugins.remove(TOOLS.to_owned()).is_some());
    registry.forget(TOOLS.to_owned());
    drop((registry, plugins));
    // removed, in the starts after it too: there to install, whether or not the list can be read
    let (registry, plugins, offline) = app_with_tools(&folder, "1.0.0");
    assert!(plugins.plugins().is_empty(), "it stays removed");
    let list = registry.refresh(true);
    assert_eq!(list.note.as_deref(), Some("Couldn't reach the plugin list."));
    assert_eq!((list.cards.len(), list.summary.as_str()), (1, "Showing 1 plugin"));
    let card = &list.cards[0];
    assert_eq!((card.name.as_str(), card.author_line.as_str()), ("Hello", "By Jane Doe"));
    assert_eq!((card.downloads, &card.downloads_count, &card.downloads_text), (None, &None, &None), "nobody counted");
    assert_eq!((card.installed.as_deref(), card.badge.as_deref(), card.update), (None, None, false));
    assert_eq!(registry.search("hello".to_owned()).cards.len(), 1);
    let none = registry.search("zebra".to_owned());
    assert_eq!((none.cards.len(), none.empty.as_str()), (0, "No plugins found."));
    registry.search(String::new());
    assert!(registry.show(RegistryShow::Installed).cards.is_empty());
    registry.show(RegistryShow::All);
    offline.asked.lock().unwrap().clear();
    let page = registry.load_page(TOOLS.to_owned()).unwrap();
    assert_eq!((page.card.installed, said(&page.version_line).as_deref()), (None, Some("Version: 1.0.0")));
    assert_eq!((page.repo_line, page.repo_url, page.note), (None, None, None));
    // the import screen first, then the app's own file, off, which Restricted mode lets run
    let offered = registry.offer(TOOLS.to_owned());
    assert_eq!(offered.offer.refused, None);
    assert!(!offered.offer.message.contains("Restricted mode"), "{}", offered.offer.message);
    assert!(plugins.plugins().is_empty(), "nothing kept yet");
    assert_eq!(registry.install(), None);
    assert!(offline.asked.lock().unwrap().is_empty(), "no network asked");
    assert!(plugins.plugins().iter().any(|p| p.id == TOOLS && !p.on));
    assert!(plugins.restricted() && plugins.is_apps_own(TOOLS) && plugins.set_on(TOOLS.to_owned(), true));
    // its page is still there
    assert_eq!(registry.page(TOOLS.to_owned()).unwrap().card.installed.as_deref(), Some("1.0.0"));
    // and with a list that reads but is empty, as with none
    assert!(plugins.remove(TOOLS.to_owned()).is_some());
    offline.answer(LIST, 200, &[], br#"{"schema": 1, "plugins": []}"#);
    let list = registry.refresh(true);
    assert_eq!((list.cards.len(), list.note), (1, None));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_plugin_of_the_app_s_the_list_has_too_shows_once_and_never_at_an_older_version() {
    let folder = dir("own-listed");
    let (registry, plugins, net) = app_with_tools(&folder, "1.1.0");
    assert!(plugins.remove(TOOLS.to_owned()).is_some());
    plugins.set_restricted(false);
    let version = |registry: &PluginRegistry| {
        let list = registry.refresh(true);
        assert_eq!(list.cards.len(), 1, "{:?}", list.cards);
        registry
            .page(TOOLS.to_owned())
            .unwrap()
            .version_line
            .as_ref()
            .map(|l| format!("{}{}{}", l.label, l.value, l.after))
            .unwrap()
    };
    let install = |registry: &PluginRegistry| {
        assert_eq!(registry.offer(TOOLS.to_owned()).offer.refused, None);
        assert_eq!(registry.install(), None);
        let here = plugins.plugins().into_iter().find(|p| p.id == TOOLS).unwrap();
        assert!(!here.on, "off");
        assert!(plugins.remove(TOOLS.to_owned()).is_some());
        here.version
    };
    // older on the list: its entry (downloads, picture), the app's own version
    serve_folder(&net, "1.0.0", &plugin_file(TOOLS, "1.0.0"));
    assert_eq!(version(&registry), "Version: 1.1.0");
    assert_eq!((registry.list().cards[0].downloads, registry.list().cards[0].name.as_str()), (Some(12), "Tools"));
    assert_eq!(install(&registry), "1.1.0");
    // newer there: that one
    serve_folder(&net, "1.2.0", &plugin_file(TOOLS, "1.2.0"));
    assert_eq!(version(&registry), "Version: 1.2.0");
    assert_eq!(install(&registry), "1.2.0");
    // (but in Restricted mode the app's own, which runs in it)
    plugins.set_restricted(true);
    assert_eq!(version(&registry), "Version: 1.1.0");
    assert_eq!(install(&registry), "1.1.0");
    plugins.set_restricted(false);
    // newer there, and not to be had: the app's own
    assert_eq!(version(&registry), "Version: 1.2.0");
    net.answer("https://release-assets.githubusercontent.com/tools", 404, &[], b"");
    assert_eq!(install(&registry), "1.1.0");
    // its id in a repository elsewhere never stands for it
    let list = json!({ "schema": 1, "plugins": [{
        "id": TOOLS, "name": "Not Tools", "author": "Someone", "description": "Another.",
        "repo": "someone/tools", "apps": ["procraft"]
    }]});
    net.answer(LIST, 200, &[("ETag", "\"elsewhere\"")], list.to_string().as_bytes());
    assert_eq!(version(&registry), "Version: 1.1.0");
    assert_eq!(registry.list().cards[0].name, "Hello");
    assert_eq!(install(&registry), "1.1.0");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_plugin_of_the_app_s_the_list_has_shows_its_picture_downloads_date_and_readme_at_any_version() {
    for listed in ["1.0.0", "1.1.0", "1.2.0"] {
        for removed in [false, true] {
            let what = format!("the list at {listed}, the app at 1.1.0, removed: {removed}");
            let folder = dir(&format!("own-shown-{listed}-{removed}"));
            let (registry, plugins, net) = app_with_tools(&folder, "1.1.0");
            if removed {
                assert!(plugins.remove(TOOLS.to_owned()).is_some());
            }
            serve_folder(&net, listed, &plugin_file(TOOLS, listed));
            let list = registry.refresh(true);
            assert_eq!(list.cards.len(), 1, "{what}");
            let card = &list.cards[0];
            assert_eq!(card.installed.is_some(), !removed, "{what}");
            assert_eq!((card.downloads, &card.downloads_count), (Some(12), &None), "{what}");
            assert!(card.updated_text.as_ref().is_some_and(|t| t.starts_with("Updated ")), "{what}: {card:?}");
            let page = registry.load_page(TOOLS.to_owned()).unwrap();
            assert!(page.updated_line.is_some() && page.repo_url.is_some(), "{what}: {page:?}");
            let picture = |b: &ReadmeBlock| matches!(b, ReadmeBlock::Picture { address, .. } if address == TOOLS_SHOT);
            assert!(page.readme.iter().any(picture), "{what}: {:?}", page.readme);
            assert_eq!(registry.load_picture(TOOLS_SHOT.to_owned()).unwrap().bytes, png(), "{what}");
            // what's new, only with an update waiting
            assert_eq!(page.notes.is_empty(), !page.card.update, "{what}");
            assert!(!page.card.update || (listed == "1.2.0" && !removed), "{what}");
            let _ = std::fs::remove_dir_all(folder);
        }
    }
    // listed, and never downloaded: 0
    let folder = dir("own-none-yet");
    let (registry, _, net) = app_with_tools(&folder, "1.1.0");
    serve_folder(&net, "1.1.0", &plugin_file(TOOLS, "1.1.0"));
    net.answer(STATS, 200, &[], br#"{"plugins": {}}"#);
    assert_eq!(registry.refresh(true).cards[0].downloads, Some(0));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_page_shows_the_readme_in_the_app_s_own_file_until_the_online_one_can_be_had() {
    let folder = dir("own-readme");
    // Tools' file with a README in it
    let bare = plugin_file(TOOLS, "1.0.0");
    let read = craft_plugin_host::zip::ZipReader::new(&bare).unwrap();
    let mut zip = procraft_engine::zip::ZipWriter::new();
    for name in [crate::plugin_v2::MANIFEST, crate::plugin_run::MODULE] {
        zip.add(name, &read.read(name).unwrap());
    }
    zip.add("README.md", b"# Tools inside\n\n![The panel](screenshots/1.png)\n\nIts words.");
    let file = zip.finish();
    let (registry, plugins, net) = app_with(&folder, file.clone());
    let own = [
        ReadmeBlock::Heading { level: 1, words: plain("Tools inside") },
        ReadmeBlock::Paragraph { words: plain("Its words.") },
    ];
    // not on the list, installed or removed: its own words, no picture the file doesn't hold
    assert_eq!(registry.page(TOOLS.to_owned()).unwrap().readme, own);
    assert!(plugins.remove(TOOLS.to_owned()).is_some());
    assert_eq!(registry.load_page(TOOLS.to_owned()).unwrap().readme, own);
    // on the list, its README not to be had yet: the same
    serve_folder(&net, "1.0.0", &file);
    net.answer(TOOLS_README, 404, &[], b"");
    registry.refresh(true);
    let page = registry.load_page(TOOLS.to_owned()).unwrap();
    assert_eq!(page.readme, own);
    // then the online one, with its picture
    serve_folder(&net, "1.0.0", &file);
    let page = registry.load_page(TOOLS.to_owned()).unwrap();
    assert!(page.readme.iter().any(|b| matches!(b, ReadmeBlock::Picture { .. })), "{:?}", page.readme);
    // kept, it shows with no network too
    net.down.store(true, Ordering::SeqCst);
    assert_eq!(registry.load_page(TOOLS.to_owned()).unwrap().readme, page.readme);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn browse_shows_all_the_installed_or_the_rest_and_follows_a_change_once_come_back_to() {
    let folder = dir("own-show");
    // Tools comes with the app; Hello is on the list
    let (registry, plugins, net) = app_with_tools(&folder, "1.0.0");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    let ids = |list: RegistryList| {
        let count = list.cards.len();
        let said = if count == 1 { "Showing 1 plugin".to_owned() } else { format!("Showing {count} plugins") };
        assert_eq!(list.summary, said);
        let mut ids: Vec<_> = list.cards.into_iter().map(|c| c.id).collect();
        ids.sort();
        ids
    };
    assert_eq!(registry.list().show, RegistryShow::All);
    assert_eq!(ids(registry.refresh(true)), [HELLO, TOOLS]);
    assert_eq!(ids(registry.show(RegistryShow::Installed)), [TOOLS]);
    assert_eq!(ids(registry.show(RegistryShow::NotInstalled)), [HELLO]);
    // with a search and an order
    assert_eq!(ids(registry.search("jane".to_owned())), [HELLO]);
    let none = registry.search("tools".to_owned());
    assert_eq!((none.cards.len(), none.empty.as_str()), (0, "No plugins found."));
    registry.search(String::new());
    let sorted = registry.sort_by(RegistrySort::Name);
    assert_eq!((sorted.show, ids(sorted)), (RegistryShow::NotInstalled, vec![HELLO.to_owned()]));
    // installed from its page: still there under the finger, as installed; gone once come back to
    assert_eq!(registry.offer(HELLO.to_owned()).offer.refused, None);
    assert_eq!(registry.install(), None);
    let list = registry.list();
    assert_eq!((list.cards.len(), list.cards[0].badge.as_deref()), (1, Some("Installed")));
    let list = registry.come_back();
    assert_eq!((list.cards.len(), list.empty.as_str()), (0, "All of these plugins are installed already."));
    assert_eq!(ids(registry.show(RegistryShow::Installed)), [HELLO, TOOLS]);
    // removed: the same
    assert!(plugins.remove(TOOLS.to_owned()).is_some());
    assert_eq!(ids(registry.list()), [HELLO, TOOLS]);
    assert_eq!(ids(registry.come_back()), [HELLO]);
    assert!(plugins.remove(HELLO.to_owned()).is_some());
    assert_eq!(registry.come_back().empty, "None of these plugins is installed yet.");
    // its page opens whatever the list shows
    assert!(registry.page(TOOLS.to_owned()).is_some());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_page_s_lines_are_a_label_with_a_colon_and_a_value_in_every_language() {
    let i18n = concat!(env!("CARGO_MANIFEST_DIR"), "/src/i18n");
    let mut read = 0;
    for file in std::fs::read_dir(i18n).unwrap().map(|f| f.unwrap().path()).filter(|f| f.is_file()) {
        let words = std::fs::read_to_string(&file).unwrap();
        for key in ["Version: {0}", "Last update: {0}", "Installed: {0}", "Version: {0} (currently installed: {1})"] {
            let Some(at) = words.find(&format!("(\"{key}\", \"")) else { continue };
            let shown = words[at..].lines().next().unwrap().split('"').nth(3).unwrap();
            let line = page_line(shown, "1.2.0");
            assert!(line.label.trim_end().ends_with([':', '\u{ff1a}']), "{file:?}: {line:?}");
            assert_eq!(line.value, "1.2.0", "{file:?}");
            assert_eq!(line.after.contains("{1}"), key.contains("{1}"), "{file:?}: {line:?}");
            read += 1;
        }
    }
    assert_eq!(read, 27 * 4);
}

/// Hello's README's paragraph, "Says **hello**.".
fn hello_words() -> Vec<ReadmeRun> {
    let run = |text: &str, bold| ReadmeRun { text: text.to_owned(), bold, ..ReadmeRun::default() };
    vec![run("Says ", false), run("hello", true), run(".", false)]
}

#[test]
fn a_page_s_readme_keeps_its_styles_and_links_and_none_but_a_web_page_s_opens() {
    let (registry, _plugins, net, folder) = registry("styles");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    let readme = "*Soft* and **strong** `code`, [docs](https://example.com/docs), [run](javascript:alert(1)), \
        [open](file:///C:/x)\n\n- one\n  - two";
    net.answer(README, 200, &[], readme.as_bytes());
    registry.refresh(true);
    let page = registry.load_page(HELLO.to_owned()).unwrap();
    let ReadmeBlock::Paragraph { words } = &page.readme[0] else { panic!("{:?}", page.readme) };
    let styled = |text: &str| words.iter().find(|w| w.text == text).unwrap_or_else(|| panic!("{text}: {words:?}"));
    assert!(styled("Soft").italic && styled("strong").bold && styled("code").code);
    let links: Vec<_> = words.iter().filter_map(|w| w.link.as_deref().map(|to| (w.text.as_str(), to))).collect();
    assert_eq!(links, [("docs", "https://example.com/docs")]);
    let item = |depth, text: &str| ReadmeBlock::Item { depth, number: None, words: plain(text) };
    assert_eq!(page.readme[1..], [item(0, "one"), item(1, "two")]);
    let _ = std::fs::remove_dir_all(folder);
}

/// Hello installed at `version`, kept on.
fn install_hello(registry: &PluginRegistry, plugins: &Plugins, net: &Net, version: &str) {
    serve(net, version, &plugin_file(HELLO, version));
    registry.refresh(true);
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    plugins.set_restricted(false);
    assert!(plugins.set_on(HELLO.to_owned(), true));
}

/// Check for updates, in a later second than what was read before: a release read in this one is
/// taken as it was read.
fn check_again(registry: &PluginRegistry) -> String {
    let read = craft_plugin_host::registry::now();
    while craft_plugin_host::registry::now() == read {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    registry.check_updates()
}

/// What is told of the plugins turned off.
fn told(off: Vec<PluginTurnedOff>) -> Vec<String> {
    off.into_iter().map(|p| p.said).collect()
}

fn hello_on(plugins: &Plugins) -> (String, bool) {
    let hello = plugins.plugins().into_iter().find(|p| p.id == HELLO).unwrap();
    (hello.version, hello.on)
}

#[test]
fn removed_json_says_so_on_an_installed_plugin_which_stays_installed_and_on() {
    let (registry, plugins, net, folder) = registry("removed");
    install_hello(&registry, &plugins, &net, "1.0.0");
    assert!(registry.removed_notes().is_empty());
    let removed = json!({ "schema": 1, "removed": [
        { "id": HELLO, "date": "2026-12-01", "reason": "No longer maintained." },
        { "id": "not an id", "date": "2026-12-01", "reason": "x" },
        { "id": "other.plugin", "date": "yesterday", "reason": "x" },
    ]});
    net.answer(REMOVED, 200, &[], removed.to_string().as_bytes());
    registry.refresh(true);
    let notes = registry.removed_notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, HELLO);
    assert_eq!(notes[0].text, "Taken off the plugin list on 2026-12-01: No longer maintained.");
    // nothing turns it off or takes it away
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    // a file that isn't one leaves the copy kept
    net.answer(REMOVED, 200, &[], b"<html>not json</html>");
    registry.refresh(true);
    assert_eq!(registry.removed_notes(), notes);
    // offline, at the next start: from the copy kept
    net.down.store(true, Ordering::SeqCst);
    let again = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    assert_eq!(again.removed_notes(), notes);
    net.down.store(false, Ordering::SeqCst);
    // the file taken away: nothing is listed
    net.answer(REMOVED, 404, &[], b"");
    registry.refresh(true);
    assert!(registry.removed_notes().is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn broken_json_turns_off_a_listed_version_once_by_hand_stays_on_and_a_newer_one_runs() {
    let (registry, plugins, net, folder) = registry("broken");
    install_hello(&registry, &plugins, &net, "1.0.0");
    // garbage with no copy kept: nothing listed, nothing turned off
    net.answer(BROKEN, 200, &[], b"{ nope");
    registry.refresh(true);
    assert!(registry.take_turned_off().is_empty());
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    let broken = json!({ "schema": 1, "broken": [
        { "id": HELLO, "versions": ["1.0.0"], "date": "2026-12-02", "reason": "Crashes on start." },
        { "id": HELLO, "versions": ["1.1.0"], "date": "2026-12-02", "reason": "a second entry, passed over" },
        { "id": "bad id", "versions": ["1.0.0"], "date": "2026-12-02", "reason": "x" },
    ]});
    net.answer(BROKEN, 200, &[], broken.to_string().as_bytes());
    registry.refresh(true);
    assert_eq!(told(registry.take_turned_off()), ["Hello 1.0.0 was turned off: Crashes on start."]);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // told once; turned on by hand, it stays on through the next reads
    assert!(registry.take_turned_off().is_empty());
    assert!(plugins.set_on(HELLO.to_owned(), true));
    registry.refresh(true);
    assert!(registry.turn_off_broken().is_empty());
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    // a newer version isn't the one listed: it installs and runs as usual
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    registry.refresh(true);
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    registry.refresh(true);
    assert!(registry.take_turned_off().is_empty());
    assert_eq!(hello_on(&plugins), ("1.1.0".to_owned(), true));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn broken_json_is_applied_at_start_from_the_copy_kept_with_no_network() {
    let (registry, plugins, net, folder) = registry("broken-offline");
    let broken = json!({ "schema": 1, "broken": [
        { "id": HELLO, "versions": ["1.0.0"], "date": "2026-12-02", "reason": "Loses work." },
    ]});
    net.answer(BROKEN, 200, &[], broken.to_string().as_bytes());
    // (the list read with the plugin not here yet: the copy is kept, nothing to turn off)
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    registry.refresh(true);
    install_hello_after(&registry, &plugins);
    net.down.store(true, Ordering::SeqCst);
    let started = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    assert_eq!(told(started.turn_off_broken()), ["Hello 1.0.0 was turned off: Loses work."]);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    assert!(started.turn_off_broken().is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_broken_plugin_kept_on_is_off_before_anything_starts_it() {
    let (registry, plugins, net, folder) = registry("broken-start");
    install_hello(&registry, &plugins, &net, "1.0.0");
    serve_broken_hello(&net);
    // (the copy kept, the plugin turned off here, and the app gone before that was kept)
    registry.refresh(true);
    // the next start: read back on from the settings, which starts nothing yet
    let plugins = Plugins::with_store(format!("{folder}/plugins"));
    plugins.set_restricted(false);
    plugins.read_kept("jane.hello.on".to_owned(), "true".to_owned());
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    let started = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    let asked = net.asked.lock().unwrap().len();
    assert_eq!(started.turn_off_broken().len(), 1);
    assert_eq!(net.asked.lock().unwrap().len(), asked, "decided from the disk alone");
    // nothing was written on the way: the interface waits for this call
    assert!(!std::path::Path::new(&format!("{folder}/plugin-store/broken-applied.json")).exists());
    // an artwork takes the plugins up: this one isn't among those started
    let _ = plugins.hooks();
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    let _ = std::fs::remove_dir_all(folder);
}

/// `broken.json` listing Hello at 1.0.0 is answered by the net.
fn serve_broken_hello(net: &Net) {
    let broken = json!({ "schema": 1, "broken": [
        { "id": HELLO, "versions": ["1.0.0"], "date": "2026-12-02", "reason": "Loses work." },
    ]});
    net.answer(BROKEN, 200, &[], broken.to_string().as_bytes());
}

#[test]
fn a_plugin_that_was_off_when_its_version_was_listed_is_not_marked_done_so_turned_on_it_is_turned_off_once() {
    let (registry, plugins, net, folder) = registry("broken-off");
    install_hello(&registry, &plugins, &net, "1.0.0");
    // off by hand before the listing
    assert!(plugins.set_on(HELLO.to_owned(), false));
    serve_broken_hello(&net);
    registry.refresh(true);
    assert!(registry.take_turned_off().is_empty(), "off already: nothing to tell");
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // turned on by hand afterwards: the next read turns it off, with its notice
    assert!(plugins.set_on(HELLO.to_owned(), true));
    registry.refresh(true);
    assert_eq!(told(registry.take_turned_off()), ["Hello 1.0.0 was turned off: Loses work."]);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // and once turned on again it stays on
    assert!(plugins.set_on(HELLO.to_owned(), true));
    registry.refresh(true);
    assert!(registry.turn_off_broken().is_empty());
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn in_restricted_mode_a_plugin_kept_on_is_turned_off_and_told_but_one_that_was_off_is_not() {
    let (store, plugins, net, folder) = registry("broken-restricted");
    install_hello(&store, &plugins, &net, "1.0.0");
    // on, then held off by Restricted mode (kept on, not running)
    plugins.set_restricted(true);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    assert!(plugins.kept_on_while_restricted(HELLO));
    serve_broken_hello(&net);
    store.refresh(true);
    assert_eq!(told(store.take_turned_off()), ["Hello 1.0.0 was turned off: Loses work."]);
    assert!(!plugins.kept_on_while_restricted(HELLO), "it is off, not kept on");
    plugins.set_restricted(false);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false), "still off when Restricted mode ends");
    // one that was off anyway, in Restricted mode: not told, not marked
    let (other, plugins, net, folder2) = registry("broken-restricted-off");
    install_hello(&other, &plugins, &net, "1.0.0");
    assert!(plugins.set_on(HELLO.to_owned(), false));
    plugins.set_restricted(true);
    serve_broken_hello(&net);
    other.refresh(true);
    assert!(other.take_turned_off().is_empty());
    plugins.set_restricted(false);
    assert!(plugins.set_on(HELLO.to_owned(), true));
    other.refresh(true);
    assert_eq!(told(other.take_turned_off()), ["Hello 1.0.0 was turned off: Loses work."]);
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::fs::remove_dir_all(folder2);
}

/// Hello offered and installed from what is served, then turned on, without reading the list again.
fn install_hello_after(registry: &PluginRegistry, plugins: &Plugins) {
    registry.offer(HELLO.to_owned());
    assert_eq!(registry.install(), None);
    plugins.set_restricted(false);
    assert!(plugins.set_on(HELLO.to_owned(), true));
}

/// `jane.another` ("Another", sorted before Hello) listed beside Hello, its release `version`
/// carrying `file`, which the release's digest is of unless `tampered`.
fn serve_another(net: &Net, version: &str, file: &[u8], tampered: bool) {
    let both = json!({ "schema": 1, "plugins": [
        { "id": HELLO, "name": "Hello", "author": "Jane Doe", "description": "Says hello.",
          "repo": "jane/hello", "apps": ["procraft"] },
        { "id": "jane.another", "name": "Another", "author": "Jane Doe", "description": "Another.",
          "repo": "jane/another", "apps": ["procraft"] },
    ]});
    net.answer(LIST, 200, &[], both.to_string().as_bytes());
    let asset = format!("https://github.com/jane/another/releases/download/v{version}/another.craft-plugin");
    let release = json!({
        "tag_name": format!("v{version}"), "published_at": "2026-12-01T10:00:00Z", "body": "",
        "assets": [{ "name": "another.craft-plugin", "browser_download_url": asset, "size": file.len(),
            "digest": format!("sha256:{}", craft_plugin_host::digest::sha256(file)) }]
    });
    net.answer("https://api.github.com/repos/jane/another/releases/latest", 200, &[], release.to_string().as_bytes());
    net.answer(&asset, 302, &[("Location", "https://release-assets.githubusercontent.com/another")], b"");
    let served: &[u8] = if tampered { b"not the plugin" } else { file };
    net.answer("https://release-assets.githubusercontent.com/another", 200, &[], served);
}

#[test]
fn update_all_updates_each_plugin_with_an_update_and_names_the_one_that_failed() {
    let (registry, plugins, net, folder) = registry("update-all");
    let another = |version: &str| plugin_file_with("jane.another", version, json!({ "name": "Another" }));
    // both installed at 1.0.0
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    serve_another(&net, "1.0.0", &another("1.0.0"), false);
    registry.refresh(true);
    for id in [HELLO, "jane.another"] {
        registry.offer(id.to_owned());
        assert_eq!(registry.install(), None);
    }
    assert!(registry.updates().is_empty());
    assert_eq!(registry.update_all().said, "No updates found.");
    // new releases of both; the other's file doesn't match its release
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    serve_another(&net, "1.1.0", &another("1.1.0"), true);
    check_again(&registry);
    let names: Vec<(String, String)> = registry.updates().into_iter().map(|u| (u.name, u.versions)).collect();
    assert_eq!(
        names,
        [("Another".to_owned(), "1.0.0 to 1.1.0".to_owned()), ("Hello".to_owned(), "1.0.0 to 1.1.0".to_owned())]
    );
    // not while Restricted mode is on
    plugins.set_restricted(true);
    let refused = registry.update_all();
    assert!(refused.updated.is_empty() && refused.failed.is_empty(), "{refused:?}");
    assert_eq!(hello_on(&plugins).0, "1.0.0");
    plugins.set_restricted(false);
    let report = registry.update_all();
    assert_eq!(report.updated, ["Hello"], "{report:?}");
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(report.failed[0].name, "Another");
    assert!(report.failed[0].why.starts_with("The downloaded file"), "{}", report.failed[0].why);
    assert!(
        report.said.contains("1 plugin updated.") && report.said.contains("Another wasn't updated:"),
        "{}",
        report.said
    );
    // the failing one came first and the rest was still done
    assert_eq!(hello_on(&plugins).0, "1.1.0");
    let left: Vec<String> = registry.updates().into_iter().map(|u| u.name).collect();
    assert_eq!(left, ["Another"]);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn installed_plugins_are_searched_by_name_or_description_and_show_version_and_author() {
    assert!(plugin_matches("Grid Tools".into(), "Snaps strokes to a grid.".into(), String::new()));
    assert!(plugin_matches("Grid Tools".into(), "Snaps strokes to a grid.".into(), "GRID snaps".into()));
    assert!(plugin_matches("Hello".into(), "Says hi".into(), "  hi ".into()));
    assert!(!plugin_matches("Grid Tools".into(), "Snaps strokes to a grid.".into(), "grid zebra".into()));
    assert_eq!(plugin_byline("1.2.0".into(), "Jane Doe".into()), "Version 1.2.0 \u{b7} By Jane Doe");
    assert_eq!(plugin_byline("1.2.0".into(), "  ".into()), "Version 1.2.0");
}

/// A version 1 plugin `jane.another` at `version` that acts when tapped and asks for `permissions`
/// (the module importing only what the first of them gives), taking the place of `replaces`.
fn acting_plugin(version: &str, permissions: serde_json::Value, replaces: &[&str]) -> Vec<u8> {
    let module = wat::parse_str(crate::plugin_run::tests::ACTS).unwrap();
    let mut manifest = crate::plugin_file::tests::coded("jane.another", &module);
    manifest["version"] = json!(version);
    manifest["compat"]["procraft"]["interface"] = json!(2);
    manifest["hooks"] = json!([]);
    manifest["permissions"] = permissions;
    if !replaces.is_empty() {
        manifest["replaces"] = replaces.iter().map(|id| json!({ "id": id })).collect();
    }
    manifest["actions"] = json!([{ "key": "grid", "label": "Add a grid layer" }]);
    crate::plugin_file::tests::pack(&manifest, &[(crate::plugin_run::MODULE, module.as_slice())])
}

#[test]
fn update_all_leaves_out_an_update_that_gains_a_permission_and_its_page_still_updates_it() {
    let (registry, plugins, net, folder) = registry("update-all-permission");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    serve_another(&net, "1.0.0", &acting_plugin("1.0.0", json!(["artwork.write"]), &[]), false);
    registry.refresh(true);
    for id in [HELLO, "jane.another"] {
        registry.offer(id.to_owned());
        assert_eq!(registry.install(), None, "{id}");
    }
    // Hello's update changes nothing it can do; the other's asks for one more permission
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    serve_another(&net, "1.1.0", &acting_plugin("1.1.0", json!(["artwork.write", "artwork.read"]), &[]), false);
    check_again(&registry);
    assert_eq!(registry.updates().len(), 2);
    let report = registry.update_all();
    assert_eq!(report.updated, ["Hello"], "{report:?}");
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert!(report.failed[0].why.starts_with("Its new version can do something"), "{}", report.failed[0].why);
    let version_of = |id: &str| plugins.plugins().into_iter().find(|p| p.id == id).unwrap().version;
    assert_eq!((version_of(HELLO).as_str(), version_of("jane.another").as_str()), ("1.1.0", "1.0.0"));
    // its own page offers it, with what it can do now
    let offer = registry.offer_update("jane.another".to_owned());
    assert_eq!(offer.offer.refused, None);
    assert_eq!(registry.install(), None);
    assert_eq!(version_of("jane.another"), "1.1.0");
    // one that takes another plugin's place is left for its page too, and the other stays
    let taking = acting_plugin("1.2.0", json!(["artwork.write", "artwork.read"]), &[HELLO]);
    serve_another(&net, "1.2.0", &taking, false);
    check_again(&registry);
    let report = registry.update_all();
    assert!(report.updated.is_empty() && report.failed.len() == 1, "{report:?}");
    assert_eq!((version_of(HELLO).as_str(), version_of("jane.another").as_str()), ("1.1.0", "1.1.0"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_plugin_turned_off_but_not_told_of_yet_is_turned_off_again_at_the_next_start() {
    let (registry, plugins, net, folder) = registry("broken-untold");
    install_hello(&registry, &plugins, &net, "1.0.0");
    serve_broken_hello(&net);
    registry.refresh(true);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // the app closed before it was told, so before its being off was kept: on again at the next start
    assert!(plugins.set_on(HELLO.to_owned(), true));
    let started = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    let off = started.turn_off_broken();
    assert_eq!(off.len(), 1);
    assert_eq!((off[0].id.as_str(), off[0].on_key.as_str()), (HELLO, "jane.hello.on"));
    assert_eq!(off[0].said, "Hello 1.0.0 was turned off: Loses work.");
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // told, but the app killed before its being off was kept: it comes back on, so it is turned off
    // and told again rather than run with nothing said
    assert!(plugins.set_on(HELLO.to_owned(), true));
    let started = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    assert_eq!(told(started.turn_off_broken()), ["Hello 1.0.0 was turned off: Loses work."]);
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), false));
    // told and kept: done, for the starts after it too
    started.off_kept(vec![HELLO.to_owned()]);
    assert!(plugins.set_on(HELLO.to_owned(), true));
    let started = PluginRegistry::new(plugins.clone(), format!("{folder}/plugin-store"), net.clone());
    assert!(started.turn_off_broken().is_empty());
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_update_to_a_version_broken_json_lists_is_not_offered_but_the_one_after_it_is() {
    let (registry, plugins, net, folder) = registry("update-broken");
    install_hello(&registry, &plugins, &net, "1.0.0");
    let broken = json!({ "schema": 1, "broken": [
        { "id": HELLO, "versions": ["1.1.0"], "date": "2026-12-02", "reason": "Loses work." },
    ]});
    net.answer(BROKEN, 200, &[], broken.to_string().as_bytes());
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    assert_eq!(check_again(&registry), "No updates found.");
    assert_eq!((registry.updates_known(), registry.updates().len()), (0, 0));
    assert_eq!(registry.update_all().said, "No updates found.");
    assert_eq!(hello_on(&plugins), ("1.0.0".to_owned(), true));
    serve(&net, "1.2.0", &plugin_file(HELLO, "1.2.0"));
    assert_eq!(check_again(&registry), "1 plugin has an update.");
    assert_eq!(registry.update_all().updated, ["Hello"]);
    assert_eq!(hello_on(&plugins), ("1.2.0".to_owned(), true));
    let _ = std::fs::remove_dir_all(folder);
}

/// The newest release of `sam/hello`, a repository the list doesn't have: Hello at `version`.
fn serve_sams(net: &Net, version: &str) {
    let file = plugin_file_with(HELLO, version, json!({ "author": "Sam" }));
    let asset = format!("https://github.com/sam/hello/releases/download/v{version}/hello.craft-plugin");
    let release = json!({
        "tag_name": format!("v{version}"), "published_at": "2026-12-01T10:00:00Z", "body": "",
        "assets": [{ "name": "hello.craft-plugin", "browser_download_url": asset, "size": file.len(),
            "digest": format!("sha256:{}", craft_plugin_host::digest::sha256(&file)) }]
    });
    net.answer("https://api.github.com/repos/sam/hello/releases/latest", 200, &[], release.to_string().as_bytes());
    net.answer(&asset, 200, &[], &file);
}

#[test]
fn a_plugin_from_another_repository_is_never_updated_from_the_lists_entry_of_its_id() {
    let (registry, plugins, net, folder) = registry("update-origin");
    serve(&net, "1.0.0", &plugin_file(HELLO, "1.0.0"));
    registry.refresh(true);
    // Sam's Hello, from its address: the list has a Hello of its own, Jane's
    serve_sams(&net, "1.0.0");
    assert_eq!(registry.offer_url("https://github.com/sam/hello".to_owned()).offer.refused, None);
    assert_eq!(registry.install(), None);
    let author = || plugins.plugins().into_iter().find(|p| p.id == HELLO).unwrap().publisher;
    assert_eq!(author(), "Sam");
    // both have something newer, Jane's the newest
    serve_sams(&net, "1.1.0");
    serve(&net, "1.5.0", &plugin_file(HELLO, "1.5.0"));
    check_again(&registry);
    let offered = registry.offer_update(HELLO.to_owned());
    assert!(offered.offer.message.contains("Version 1.1.0"), "{}", offered.offer.message);
    assert!(offered.offer.message.ends_with("From github.com/sam/hello (not on the plugin list)."));
    registry.decline();
    assert_eq!(registry.update_all().updated, ["Hello"]);
    assert_eq!((hello_on(&plugins).0.as_str(), author().as_str()), ("1.1.0", "Sam"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn update_all_leaves_what_waits_on_the_import_screen_as_it_is() {
    let (registry, plugins, net, folder) = registry("update-all-waiting");
    install_hello(&registry, &plugins, &net, "1.0.0");
    serve(&net, "1.1.0", &plugin_file(HELLO, "1.1.0"));
    serve_another(&net, "1.0.0", &plugin_file_with("jane.another", "1.0.0", json!({ "name": "Another" })), false);
    check_again(&registry);
    // Another's download is being asked about while Update all is done
    assert_eq!(registry.offer("jane.another".to_owned()).offer.refused, None);
    assert_eq!(registry.update_all().updated, ["Hello"]);
    assert!(plugins.plugins().iter().all(|p| p.id != "jane.another"), "not without its answer");
    // the answer is about what was asked
    assert_eq!(registry.install(), None);
    assert!(plugins.plugins().iter().any(|p| p.id == "jane.another"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn update_all_never_installs_an_older_version_or_a_broken_one_whatever_the_release_is_called() {
    let (registry, plugins, net, folder) = registry("update-not-newer");
    install_hello(&registry, &plugins, &net, "1.1.0");
    let broken = json!({ "schema": 1, "broken": [
        { "id": HELLO, "versions": ["1.1.5"], "date": "2026-12-02", "reason": "Loses work." },
    ]});
    net.answer(BROKEN, 200, &[], broken.to_string().as_bytes());
    // the release says 1.2.0; the file in it is 1.0.0, then the broken 1.1.5
    for inside in ["1.0.0", "1.1.5"] {
        serve(&net, "1.2.0", &plugin_file(HELLO, inside));
        check_again(&registry);
        assert_eq!(registry.updates().len(), 1);
        let report = registry.update_all();
        assert!(report.updated.is_empty() && report.failed.len() == 1, "{inside}: {report:?}");
        assert_eq!(hello_on(&plugins), ("1.1.0".to_owned(), true));
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// A plugin whose newest release needs a newer app: its entry says so, and an app too old for it
/// neither lists it nor offers it as an update to the one it has.
#[test]
fn a_plugin_whose_entry_needs_a_newer_app_is_neither_listed_nor_offered_as_an_update() {
    let (registry, plugins, net, folder) = registry("newer-app");
    install_hello(&registry, &plugins, &net, "1.0.0");
    let needs = |least: &str| {
        serve(&net, "2.0.0", &plugin_file_with(HELLO, "2.0.0", json!({ "minAppVersion": least })));
        let list = json!({ "schema": 1, "plugins": [{
            "id": HELLO, "name": "Hello", "author": "Jane Doe", "description": "Says hello.",
            "repo": "jane/hello", "apps": ["procraft"], "minAppVersion": { "procraft": least }
        }]});
        net.answer(LIST, 200, &[], list.to_string().as_bytes());
        check_again(&registry);
        (registry.refresh(true).cards.len(), registry.updates_known(), registry.updates().len())
    };
    assert_eq!(needs("999.0.0"), (0, 0, 0));
    assert_eq!(needs("0.0.1"), (1, 1, 1));
    drop((registry, plugins));
    let _ = std::fs::remove_dir_all(&folder);
}
