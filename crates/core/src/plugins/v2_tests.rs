//! Version 2 plugins end to end: imported and kept, Restricted mode, safe mode, the commands, the
//! platform's doors, and the example plugin built with the SDK (`sdk/examples/hello-panel`, frozen
//! in `plugin-compat/api1/`) running a command, editing pixels, showing a panel and getting events.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::v2::RESTRICTED_NOTE;
use super::*;
use crate::commands::AppCommand;
use crate::plugin_api::Kept;
use crate::plugin_host::tests::module;

/// A folder of its own, empty, for a test's plugins.
fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-v2-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

/// Waits (up to 20 seconds) until `ok`, which a plugin's thread makes so.
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(20), "waited too long for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn manifest(id: &str, name: &str) -> Value {
    json!({
        "id": id, "name": name, "version": "1.0.0", "minAppVersion": "0.0.1", "api": 1,
        "author": "Jane Doe", "description": "A plugin of the tests."
    })
}

fn package(manifest: &Value, module: &[u8]) -> Vec<u8> {
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, module);
    zip.finish()
}

/// A module making API calls, each a method and its arguments (JSON): `start`'s as it starts, and
/// `each`'s for every message.
fn calling(start: &[(&str, Value)], each: &[(&str, Value)]) -> Vec<u8> {
    let mut data = String::new();
    let mut at = 16_usize;
    let mut calls = |list: &[(&str, Value)]| {
        let mut code = String::new();
        for (method, args) in list {
            let args = args.to_string();
            let (m, a) = (at, at + method.len());
            at = a + args.len();
            data.push_str(&format!("(data (i32.const {m}) \"{method}{}\")\n", args.replace('"', "\\\"")));
            code.push_str(&format!(
                "(drop (call $call (i32.const {m}) (i32.const {}) (i32.const {a}) (i32.const {})))\n",
                method.len(),
                args.len()
            ));
        }
        code
    };
    let (start, each) = (calls(start), calls(each));
    module(&format!(
        r#"{data}
        (func (export "procraft_start") (result i32) {start} i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32) {each} i32.const 0)"#
    ))
}

/// A plugin that does nothing.
fn quiet() -> Vec<u8> {
    calling(&[], &[])
}

fn card(plugins: &Plugins, id: &str) -> PluginInfo {
    plugins.plugins().into_iter().find(|p| p.id == id).expect("on the Plugins page")
}

fn runs(plugins: &Plugins, id: &str) -> bool {
    plugins.hooks.v2_host(id).is_some()
}

fn kept(dir: &str, id: &str) -> Kept {
    Kept::read(Some(Path::new(dir)), id)
}

const HELLO: &str = "jane.hello";

/// The app gone as a crash takes it: nothing of it runs after (its plugins' threads find it gone).
fn end_abruptly(plugins: Arc<Plugins>) {
    let hosts = plugins.hooks.v2_hosts();
    drop(plugins);
    for host in hosts {
        host.stop();
    }
}

#[test]
fn a_version_2_plugin_is_imported_kept_and_read_again_on_a_start() {
    let dir = store("keep");
    let plugins = Plugins::with_store(dir.clone());
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &quiet())), None);
    let hello = card(&plugins, HELLO);
    assert_eq!((hello.api, hello.publisher.as_str(), hello.on), (1, "Jane Doe", false));
    assert_eq!(hello.holds, [PluginPart::Hooks]);
    // the import screen says what it may do
    let offer = plugins.inspect(package(&manifest(HELLO, "Hello"), &quiet()));
    assert!(offer.message.contains("anything ProCraft can do"), "{}", offer.message);
    // a start finds it, its files as the list the app wrote says
    assert_eq!(card(&Plugins::with_store(dir.clone()), HELLO).api, 1);
    let folder = PathBuf::from(&dir).join(HELLO).join("1.0.0");
    assert!(folder.join(crate::plugin_v2::FILES).is_file());
    // a version 1 file isn't one, nor one with a module of the wrong interface
    let v1 = crate::plugin_file::tests::coded("jane.old", &crate::plugin_run::tests::position_module("", ""));
    assert!(crate::plugin_file::read_package(&package(&v1, &quiet())).is_err());
    let broken = package(&manifest("jane.broken", "Broken"), &crate::plugin_run::tests::position_module("", ""));
    assert_eq!(plugins.install(broken).as_deref(), Some(crate::plugin_file::Refusal::Code.text()));
    // its module changed on the disk: it doesn't hold up, so it isn't there
    std::fs::write(folder.join(crate::plugin_run::MODULE), b"not what was kept").unwrap();
    assert!(Plugins::with_store(dir.clone()).plugins().iter().all(|p| p.id != HELLO));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_update_keeps_what_a_version_2_plugin_stored_and_removing_it_takes_it_away() {
    let dir = store("update");
    let plugins = Plugins::with_store(dir.clone());
    let storing = calling(&[("storage.set", json!({ "key": "n", "value": 7 }))], &[]);
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &storing)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    until("it stored", || kept(&dir, HELLO).storage.get("n") == Some(&json!(7)));
    // a folder granted to it, and its notes
    use craft_plugin_host::folders::Grants;
    let mut grants = Grants::read(Path::new(&dir), HELLO);
    let handle = grants.grant("/a/folder", "Folder").unwrap();
    grants.write(&crate::plugin_api::AppStorage, Path::new(&dir), HELLO).unwrap();
    let notes = grants.notes_path(&handle).unwrap();
    std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
    std::fs::write(&notes, "[1]").unwrap();
    let mut newer = manifest(HELLO, "Hello");
    newer["version"] = json!("1.1.0");
    assert_eq!(plugins.install(package(&newer, &quiet())), None);
    assert_eq!(card(&plugins, HELLO).version, "1.1.0");
    assert_eq!(kept(&dir, HELLO).storage.get("n"), Some(&json!(7)), "an update keeps it");
    assert_eq!(Grants::read(Path::new(&dir), HELLO), grants, "and the folders granted to it");
    assert_eq!(std::fs::read_to_string(&notes).ok().as_deref(), Some("[1]"), "and their notes");
    assert!(plugins.remove(HELLO.into()).is_some());
    assert!(!PathBuf::from(&dir).join(HELLO).exists(), "removing it takes its folder");
    assert!(!runs(&plugins, HELLO));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restricted_mode_keeps_plugins_from_outside_the_app_from_running_and_lets_the_app_s_own_run() {
    let dir = store("restricted");
    let plugins = Plugins::with_bundled(dir.clone());
    assert!(plugins.restricted(), "on as the app is installed");
    // importing says so; it comes in, but doesn't run
    let offer = plugins.inspect(package(&manifest(HELLO, "Hello"), &quiet()));
    assert!(offer.message.contains("Restricted mode is on"), "{}", offer.message);
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &quiet())), None);
    assert!(!plugins.set_on(HELLO.into(), true));
    let held = card(&plugins, HELLO);
    assert_eq!((held.on, held.problem.as_deref()), (false, Some(RESTRICTED_NOTE)));
    assert!(!runs(&plugins, HELLO));
    // read back on from a start, it stays off
    plugins.read_kept(format!("{HELLO}.on"), "true".into());
    assert!(!card(&plugins, HELLO).on);
    // every plugin the app comes with still runs
    let bundled: Vec<String> = plugins.list.lock().unwrap().added.iter().map(|a| a.id.clone()).collect();
    assert_eq!(bundled.len(), crate::bundled::BUNDLED.len());
    for id in &bundled {
        assert!(plugins.set_on(id.clone(), true), "{id}");
        let shown = card(&plugins, id);
        assert!(shown.on && shown.problem.is_none(), "{id}: {:?}", shown.problem);
        // (those moved to version 2 run as version 2 plugins)
        let moved = crate::bundled::BUNDLED.iter().any(|(n, _)| {
            crate::plugin_migrate_tests::bundled_id(n) == *id && crate::plugin_migrate_tests::runs_as_v2(n)
        });
        assert_eq!(shown.api, u32::from(moved), "{id} runs as it should");
    }
    // off: it was on, so it starts
    assert!(plugins.set_restricted(false));
    until("it runs", || runs(&plugins, HELLO));
    assert!(card(&plugins, HELLO).problem.is_none());
    // on again: it stops at once, and is remembered as on
    assert!(plugins.set_restricted(true));
    assert!(!runs(&plugins, HELLO));
    assert_eq!(card(&plugins, HELLO).problem.as_deref(), Some(RESTRICTED_NOTE));
    assert!(Plugins::with_bundled(dir.clone()).restricted(), "kept for the next start");
    assert!(plugins.set_restricted(false));
    until("it runs again", || runs(&plugins, HELLO));
    // turned off while Restricted mode is on, it stays off once it isn't
    assert!(plugins.set_restricted(true));
    assert!(plugins.set_on(HELLO.into(), false));
    assert!(plugins.set_restricted(false));
    assert!(!runs(&plugins, HELLO) && !card(&plugins, HELLO).on);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin the app comes with, kept from an earlier build's file of the same version (Brush extras
/// 1.0.1 came with two builds, its code changed between them), is the app's own after an update:
/// the app's file takes its place, what was set on it is kept, Restricted mode doesn't hold it, and
/// Restricted mode turns off and on again.
#[test]
fn a_plugin_the_app_comes_with_kept_from_an_earlier_build_s_file_of_its_version_is_the_app_s_own() {
    let dir = store("same-version");
    let name = "brush-extras";
    let (_, bytes) = crate::bundled::BUNDLED.iter().find(|(n, _)| *n == name).unwrap();
    let package = crate::plugin_file::read_package(bytes).unwrap();
    let id = package.manifest.id.clone();
    // the earlier build's file: its version, other contents
    let mut manifest: Value = serde_json::from_slice(package.manifest_text()).unwrap();
    let said = manifest["description"].as_str().unwrap().to_owned();
    manifest["description"] = json!(format!("{said} An earlier build."));
    let earlier = package.repack_v1(&manifest);
    assert_eq!(crate::plugin_file::read_package(&earlier).unwrap().manifest.version, package.manifest.version);
    let shipped_then: Vec<(&str, &[u8])> =
        crate::bundled::BUNDLED.iter().map(|(n, b)| (*n, if *n == name { earlier.as_slice() } else { *b })).collect();
    // the earlier build: Restricted mode on (decided with nothing from outside), Brush extras on,
    // one of its features on
    let before = Plugins::shipping(Some(PathBuf::from(&dir)), &shipped_then);
    assert!(before.restricted());
    assert!(before.set_on(id.clone(), true));
    let feature = card(&before, &id).features.first().map(|f| f.control.key.clone()).expect("a feature");
    assert!(before.set_switch(feature.clone(), true));
    let shown = card(&before, &id);
    assert!(shown.on && shown.problem.is_none(), "{:?}", shown.problem);
    let lines = before.kept_lines();
    drop(before);
    // this build: the app's own file, under the same version
    let after = Plugins::shipping(Some(PathBuf::from(&dir)), crate::bundled::BUNDLED);
    for line in &lines {
        let (key, value) = line.split_once(' ').unwrap();
        after.read_kept(key.into(), value.into());
    }
    let shown = card(&after, &id);
    assert!(shown.on && shown.problem.is_none(), "held as from outside the app: {:?}", shown.problem);
    assert_eq!(shown.description, said, "the app's file in its place");
    assert!(shown.features.iter().any(|f| f.control.key == feature && f.control.on), "what was set is kept");
    assert!(!v2::community(&after.listed(), &id));
    // (started as the app starts them, once what was kept is read back)
    assert!(after.hooks().is_on(&id), "it runs");
    // and Restricted mode turns off, and on again, Brush extras running throughout
    assert!(after.restricted());
    assert!(after.set_restricted(false));
    assert!(!after.restricted());
    assert!(!Plugins::with_bundled(dir.clone()).restricted(), "off is kept for the next start");
    assert!(after.set_restricted(true));
    assert!(after.restricted() && after.hooks().is_on(&id));
    assert!(card(&after, &id).problem.is_none());
    drop(after);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_install_that_already_had_imported_plugins_finds_restricted_mode_off() {
    let dir = store("migrate");
    // imported on an app from before Restricted mode
    assert_eq!(Plugins::with_store(dir.clone()).install(package(&manifest(HELLO, "Hello"), &quiet())), None);
    assert_eq!(v2::read_restricted(Path::new(&dir)), None);
    let plugins = Plugins::with_bundled(dir.clone());
    assert!(!plugins.restricted(), "what they used goes on working");
    assert!(plugins.set_on(HELLO.into(), true));
    assert_eq!(v2::read_restricted(Path::new(&dir)), Some(false), "decided once, and kept");
    plugins.set_on(HELLO.into(), false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_ending_in_the_foreground_with_plugins_running_the_app_asks_and_holds_them_until_it_does() {
    let dir = store("safe");
    let live = PathBuf::from(&dir).join("live");
    let first = Plugins::with_store(dir.clone());
    assert_eq!(first.install(package(&manifest(HELLO, "Hello"), &quiet())), None);
    assert!(first.set_on(HELLO.into(), true));
    until("it runs", || runs(&first, HELLO));
    assert!(!live.exists(), "nothing noted while in the background");
    first.set_foreground(true);
    assert_eq!(std::fs::read_to_string(&live).unwrap(), HELLO);
    // the app ends here, in the foreground (killed, or crashed): nothing of it runs after
    end_abruptly(first);

    let second = Plugins::with_store(dir.clone());
    second.read_kept(format!("{HELLO}.on"), "true".into());
    let offer = second.safe_mode_offer().unwrap();
    assert_eq!((offer.ids.as_slice(), offer.names.as_slice()), (&[HELLO.to_owned()][..], &["Hello".to_owned()][..]));
    assert!(offer.message.contains("Hello"), "{}", offer.message);
    // the sessions taking the plugins up don't start it meanwhile
    let _ = second.hooks();
    assert!(!runs(&second, HELLO));
    // kept on: it starts, and nothing more is asked
    assert!(second.answer_safe_mode(false).is_empty());
    until("it runs", || runs(&second, HELLO));
    assert!(second.safe_mode_offer().is_none());
    second.set_foreground(true);
    end_abruptly(second);

    // turned off this time: the key to write it off under, and nothing noted after
    let third = Plugins::with_store(dir.clone());
    third.read_kept(format!("{HELLO}.on"), "true".into());
    assert!(third.safe_mode_offer().is_some());
    assert_eq!(third.answer_safe_mode(true), [format!("{HELLO}.on")]);
    assert!(!card(&third, HELLO).on);
    let _ = third.hooks();
    assert!(!runs(&third, HELLO));
    assert!(!live.exists());

    // to the background as it should: nothing to ask on the next start
    let fourth = Plugins::with_store(dir.clone());
    assert!(fourth.safe_mode_offer().is_none());
    assert!(fourth.set_on(HELLO.into(), true));
    until("it runs", || runs(&fourth, HELLO));
    fourth.set_foreground(true);
    assert!(live.exists());
    fourth.set_foreground(false);
    assert!(!live.exists());
    assert!(Plugins::with_store(dir.clone()).safe_mode_offer().is_none());
    fourth.set_on(HELLO.into(), false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_app_s_commands_are_listed_and_queued_for_the_app_and_a_plugin_s_go_to_it() {
    let dir = store("commands");
    let plugins = Plugins::with_store(dir.clone());
    let listed = plugins.commands();
    assert!(listed.iter().any(|c| c.name == "layer.new" && c.label == "New layer"));
    assert!(plugins.run_command("layer.new".into(), String::new()));
    assert!(plugins.run_command("brush.size-by".into(), r#"{"by": 0.1}"#.into()));
    assert!(!plugins.run_command("layer.explode".into(), String::new()));
    assert!(!plugins.run_command("brush.size-by".into(), "not json".into()));
    assert_eq!(
        plugins.take_commands(),
        [
            AppCommand::Quick { action: crate::QuickAction::NewLayer, x: 0.0, y: 0.0 },
            AppCommand::Key { shortcut: crate::KeyShortcut::BrushSize { by: 0.1 } },
        ]
    );
    assert!(plugins.take_commands().is_empty());
    // a plugin's own, registered as it starts, and run
    let registering = calling(
        &[("commands.register", json!({ "name": "go", "label": "Go" }))],
        &[("storage.set", json!({ "key": "ran", "value": true }))],
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &registering)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    until("it registered", || plugins.commands().iter().any(|c| c.name == "jane.hello:go"));
    assert!(plugins.run_command("jane.hello:go".into(), String::new()));
    until("it ran", || kept(&dir, HELLO).storage.get("ran") == Some(&json!(true)));
    assert!(!plugins.run_command("jane.hello:nothing".into(), String::new()));
    plugins.set_on(HELLO.into(), false);
    assert!(plugins.commands().iter().all(|c| c.name != "jane.hello:go"), "gone with it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A platform of the tests: requests answered at once, wakes and pickers counted.
#[derive(Default)]
struct Fake {
    wakes: AtomicU32,
    asked: Mutex<Vec<String>>,
    picks: AtomicU32,
    folders: Mutex<Vec<(String, u64)>>,
}

impl PluginPlatform for Fake {
    fn wake(&self) {
        self.wakes.fetch_add(1, Ordering::Relaxed);
    }

    fn fetch(&self, request: PluginRequest) -> PluginResponse {
        self.asked.lock().unwrap().push(format!("{} {}", request.method, request.url));
        PluginResponse {
            status: 200,
            headers: vec![PluginHeader { name: "Content-Type".into(), value: "text/plain".into() }],
            body: b"hi".to_vec(),
            error: None,
        }
    }

    fn pick_file(&self, _plugin: String, _request: u64, _pick: PluginPick) -> bool {
        self.picks.fetch_add(1, Ordering::Relaxed);
        true
    }

    fn save_file(&self, _plugin: String, _request: u64, _path: String, _name: String) -> bool {
        true
    }

    fn pick_folder(&self, plugin: String, request: u64) -> bool {
        self.folders.lock().unwrap().push((plugin, request));
        true
    }
}

#[test]
fn requests_pickers_timers_and_notices_go_through_the_platform_and_come_back_as_messages() {
    let dir = store("platform");
    let plugins = Plugins::with_store(dir.clone());
    let fake = Arc::new(Fake::default());
    plugins.use_platform(Arc::clone(&fake) as Arc<dyn PluginPlatform>);
    let asking = calling(
        &[
            ("http.request", json!({ "url": "https://example.com/data", "method": "post", "body": "aGk=" })),
            ("files.pick", json!({ "accept": ["image/png"] })),
            ("timers.after", json!({ "ms": 10 })),
            ("ui.notice", json!({ "text": "Hello there" })),
        ],
        &[("storage.set", json!({ "key": "told", "value": true }))],
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &asking)), None);
    assert!(plugins.set_switch(format!("{HELLO}/network"), true), "the person let it use the network");
    assert!(plugins.set_on(HELLO.into(), true));
    until("the request was made", || fake.asked.lock().unwrap().len() == 1);
    assert_eq!(fake.asked.lock().unwrap()[0], "POST https://example.com/data");
    until("a file was asked for", || fake.picks.load(Ordering::Relaxed) == 1);
    until("an answer or the timer came back", || kept(&dir, HELLO).storage.get("told") == Some(&json!(true)));
    until("the app was woken", || fake.wakes.load(Ordering::Relaxed) > 0);
    assert_eq!(plugins.hooks.take_said().as_deref(), Some("Hello there"));
    // a file picked comes into its folder
    plugins.file_picked(HELLO.into(), 2, "my photo.png".into(), Some(b"png".to_vec()));
    let picked = PathBuf::from(&dir).join(HELLO).join("data").join("picked").join("my_photo.png");
    until("the file was put there", || picked.is_file());
    plugins.set_on(HELLO.into(), false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plugin `id`'s Network switch on its card, if it shows one: its label and whether it's on.
fn network_switch(plugins: &Plugins, id: &str) -> Option<(String, bool)> {
    let key = format!("{id}/network");
    card(plugins, id).controls.into_iter().find_map(|control| match control {
        PluginControl::Switch { control } if control.key == key => Some((control.label, control.on)),
        _ => None,
    })
}

#[test]
fn a_plugin_reaches_the_network_only_once_the_person_turns_its_switch_on_and_only_where_its_manifest_says() {
    let dir = store("network");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    let fake = Arc::new(Fake::default());
    plugins.use_platform(Arc::clone(&fake) as Arc<dyn PluginPlatform>);
    let code = calling(
        &[("http.request", json!({ "url": "https://example.com/data" }))],
        &[("storage.set", json!({ "key": "told", "value": true }))],
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &code)), None);
    assert_eq!(network_switch(&plugins, HELLO), None, "no switch before it asks");
    assert!(!plugins.set_switch("jane.nobody/network".into(), true), "not a plugin");
    // its first request asks: not made, said, and the switch shows (off) from now on
    assert!(plugins.set_on(HELLO.into(), true));
    let mut said = None;
    until("it asked", || {
        said = said.take().or_else(|| plugins.hooks.take_said());
        said.is_some()
    });
    assert_eq!(
        said.as_deref(),
        Some("Hello asks to use the internet. To let it, turn on Network on its card in Plugins.")
    );
    assert_eq!(network_switch(&plugins, HELLO), Some(("Network".to_owned(), false)));
    assert!(fake.asked.lock().unwrap().is_empty());
    // turned on: kept, and the plugin told, so it may try again
    assert!(plugins.set_switch(format!("{HELLO}/network"), true));
    until("it was told", || kept(&dir, HELLO).storage.get("told") == Some(&json!(true)));
    assert_eq!(network_switch(&plugins, HELLO), Some(("Network".to_owned(), true)));
    plugins.set_on(HELLO.into(), false);
    assert!(plugins.set_on(HELLO.into(), true));
    until("the request was made", || fake.asked.lock().unwrap().len() == 1);
    assert_eq!(fake.asked.lock().unwrap()[0], "GET https://example.com/data");
    // turned off (kept while it is off too): asked again, not made and not said again
    plugins.set_on(HELLO.into(), false);
    assert!(plugins.set_switch(format!("{HELLO}/network"), false));
    assert_eq!(network_switch(&plugins, HELLO), Some(("Network".to_owned(), false)));
    plugins.hooks.take_said();
    assert!(plugins.set_on(HELLO.into(), true));
    until("it ran", || plugins.hooks.v2_host(HELLO).is_some_and(|h| h.idle()));
    assert_eq!(fake.asked.lock().unwrap().len(), 1);
    assert_eq!(plugins.hooks.take_said(), None);
    plugins.set_on(HELLO.into(), false);
    // a manifest naming domains: its switch shows from the start, with them; an address outside
    // them is never made, even let
    let id = "jane.weather";
    let mut named = manifest(id, "Weather");
    named["network"] = json!(["api.example.com", "*.example.org"]);
    let code = calling(
        &[
            ("http.request", json!({ "url": "https://example.com/data" })),
            ("http.request", json!({ "url": "https://a.example.org/data" })),
        ],
        &[],
    );
    assert_eq!(plugins.install(package(&named, &code)), None);
    let label = "Network: api.example.com, *.example.org".to_owned();
    assert_eq!(network_switch(&plugins, id), Some((label.clone(), false)));
    assert!(plugins.set_switch(format!("{id}/network"), true));
    assert!(plugins.set_on(id.into(), true));
    until("the request was made", || fake.asked.lock().unwrap().len() == 2);
    until("it ran", || plugins.hooks.v2_host(id).is_some_and(|h| h.idle()));
    assert_eq!(fake.asked.lock().unwrap()[1], "GET https://a.example.org/data");
    assert_eq!(fake.asked.lock().unwrap().len(), 2, "example.com isn't named");
    plugins.set_on(id.into(), false);
    // removed, what the person chose goes with it
    assert!(plugins.remove(id.into()).is_some());
    assert!(!PathBuf::from(&dir).join(id).join("network.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A platform whose server sends requests on, as the platforms answer a redirect (unfollowed):
/// `…/moved` to `/data` on the same host, `…/away` to another host.
#[derive(Default)]
struct Redirecting(Mutex<Vec<String>>);

impl PluginPlatform for Redirecting {
    fn wake(&self) {}

    fn fetch(&self, request: PluginRequest) -> PluginResponse {
        self.0.lock().unwrap().push(request.url.clone());
        let location = match request.url.rsplit('/').next() {
            Some("moved") => Some("/data"),
            Some("away") => Some("https://evil.test/steal"),
            _ => None,
        };
        PluginResponse {
            status: if location.is_some() { 302 } else { 200 },
            headers: location.map(|l| PluginHeader { name: "Location".into(), value: l.into() }).into_iter().collect(),
            body: b"hi".to_vec(),
            error: None,
        }
    }

    fn pick_file(&self, _plugin: String, _request: u64, _pick: PluginPick) -> bool {
        false
    }

    fn save_file(&self, _plugin: String, _request: u64, _path: String, _name: String) -> bool {
        false
    }

    fn pick_folder(&self, _plugin: String, _request: u64) -> bool {
        false
    }
}

#[test]
fn the_core_follows_a_redirect_only_to_the_domains_the_plugin_may_reach() {
    let platform = Arc::new(Redirecting::default());
    let domains = vec!["api.example.com".to_owned()];
    let fetched = |url: &str| {
        let asked = craft_plugin_host::app::Request { method: "GET".into(), url: url.into(), ..Default::default() };
        crate::plugin_api::fetched(Arc::clone(&platform) as Arc<dyn PluginPlatform>, &domains, 3, asked)
    };
    // within them: followed, the answer told with the address it came from
    let message = fetched("https://api.example.com/moved");
    assert_eq!((&message["type"], &message["request"], &message["status"]), (&json!("http"), &json!(3), &json!(200)));
    assert_eq!((&message["url"], &message["body"]), (&json!("https://api.example.com/data"), &json!("aGk=")));
    assert_eq!(message.get("error"), None);
    // elsewhere: never asked, the redirect's own answer told with why
    let message = fetched("https://api.example.com/away");
    assert_eq!((&message["status"], &message["url"]), (&json!(302), &json!("https://api.example.com/away")));
    assert_eq!(message["headers"]["location"], json!("https://evil.test/steal"));
    assert!(message["error"].as_str().is_some_and(|e| e.contains("`evil.test`")), "{message}");
    assert_eq!(
        *platform.0.lock().unwrap(),
        ["https://api.example.com/moved", "https://api.example.com/data", "https://api.example.com/away"],
        "evil.test was never asked"
    );
}

#[test]
fn a_folder_picked_for_a_plugin_is_granted_shown_on_its_card_picked_again_and_taken_back() {
    let dir = store("pick-folder");
    let outside = std::env::temp_dir().join(format!("procraft-picked-folder-{}", std::process::id()));
    let other = std::env::temp_dir().join(format!("procraft-picked-other-{}", std::process::id()));
    for folder in [&outside, &other] {
        let _ = std::fs::remove_dir_all(folder);
        std::fs::create_dir_all(folder).unwrap();
    }
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    plugins.use_folder_access(Arc::new(crate::folders::PlainFolderAccess), dir.clone());
    // an app with no folder picker answers that it has none: the plugin goes on
    let id = "jane.picker";
    let code = calling(
        &[("files.pick_folder", Value::Null), ("storage.set", json!({ "key": "asked", "value": 1 }))],
        &[
            ("files.write", json!({ "folder": "f1", "path": "Cat.txt", "data": "Y2F0" })),
            ("storage.set", json!({ "key": "told", "value": 1 })),
        ],
    );
    assert_eq!(plugins.install(package(&manifest(id, "Picker"), &code)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it asked", || kept(&dir, id).storage.get("asked") == Some(&json!(1)));
    plugins.set_on(id.into(), false);
    // asked through the platform: the plugin's request number
    let fake = Arc::new(Fake::default());
    plugins.use_platform(Arc::clone(&fake) as Arc<dyn PluginPlatform>);
    assert!(plugins.set_on(id.into(), true));
    until("the picker was asked for", || !fake.folders.lock().unwrap().is_empty());
    let (asker, request) = fake.folders.lock().unwrap()[0].clone();
    assert_eq!(asker, id);
    // cancelled: told, nothing granted
    assert_eq!(kept(&dir, id).storage.get("told"), None, "no message before");
    plugins.folder_picked(id.into(), request, None, String::new());
    until("it was told", || kept(&dir, id).storage.get("told") == Some(&json!(1)));
    assert!(!outside.join("Cat.txt").exists());
    assert!(card(&plugins, id).controls.is_empty());
    // picked: granted, the handle told reaches it, and its card shows it
    let location = outside.to_string_lossy().into_owned();
    plugins.folder_picked(id.into(), request, Some(location.clone()), "Outside\n".into());
    until("it wrote there", || outside.join("Cat.txt").exists());
    assert_eq!(std::fs::read(outside.join("Cat.txt")).unwrap(), b"cat");
    let key = format!("{id}/folders/f1");
    let row = PluginFolder {
        key: key.clone(),
        label: super::v2::GRANTED_FOLDER.into(),
        chosen: Some("Outside".into()),
        location: Some(location.clone()),
    };
    assert_eq!(card(&plugins, id).controls, [PluginControl::Folder { control: row.clone() }]);
    // shown while it's off too, kept through a start
    plugins.set_on(id.into(), false);
    assert_eq!(card(&plugins, id).controls, [PluginControl::Folder { control: row }]);
    let again = Plugins::with_store(dir.clone());
    assert_eq!(card(&again, id).controls.len(), 1);
    drop(again);
    // picked again on the card: the same handle reaches the other folder
    assert!(plugins.set_on(id.into(), true));
    assert!(plugins.set_folder(key.clone(), other.to_string_lossy().into_owned(), "Other".into()));
    let PluginControl::Folder { control } = &card(&plugins, id).controls[0] else { panic!("a folder's row") };
    assert_eq!(control.chosen.as_deref(), Some("Other"));
    plugins.folder_picked(id.into(), request + 1, None, String::new());
    until("it wrote in the other", || other.join("Cat.txt").exists());
    // taken back: gone from its card, and the handle reaches nothing
    assert!(plugins.clear_file(key.clone()));
    assert!(card(&plugins, id).controls.is_empty());
    assert!(!plugins.clear_file(key.clone()), "taken back once");
    assert!(!plugins.set_folder(key, location.clone(), "Outside".into()), "nothing to pick again");
    std::fs::remove_file(other.join("Cat.txt")).unwrap();
    plugins.folder_picked(id.into(), request + 2, None, String::new());
    std::thread::sleep(Duration::from_millis(100));
    assert!(!other.join("Cat.txt").exists());
    // a folder picked for a plugin that stopped meanwhile isn't granted
    plugins.set_on(id.into(), false);
    plugins.folder_picked(id.into(), request + 3, Some(location), "Outside".into());
    assert!(card(&plugins, id).controls.is_empty());
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_plugin_that_traps_or_never_ends_is_switched_off_and_says_why() {
    let dir = store("stops");
    let plugins = Plugins::with_store(dir.clone());
    let trapping = module(
        r#"(func (export "procraft_start") (result i32) unreachable)
           (func (export "procraft_message") (param i32 i32) (result i32) i32.const 0)"#,
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &trapping)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    until("it was switched off", || !card(&plugins, HELLO).on);
    assert_eq!(card(&plugins, HELLO).problem.as_deref(), Some(Stop::Crashed.text()));
    // stays off through a start, until turned on
    assert!(!card(&Plugins::with_store(dir.clone()), HELLO).on);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The example plugin, as frozen in the compatibility suite.
fn hello_panel() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-compat/api1/hello-panel.procraft-plugin");
    std::fs::read(path).unwrap()
}

const EXAMPLE: &str = "example.hello-panel";

fn plugin_canvas(side: u32, window: u32) -> (Arc<crate::CanvasSession>, bool) {
    if let Some(session) = crate::tests::session(side, window) {
        return (session, true);
    }
    assert!(std::env::var_os("PROCRAFT_TEST_PLUGIN_UNDO").is_none(), "plugin undo needs a GPU canvas");
    (crate::CanvasSession::new(side, side), false)
}

#[test]
fn the_example_plugin_runs_a_command_edits_pixels_shows_a_panel_and_is_told_events() {
    let dir = store("example");
    let plugins = Plugins::with_store(dir.clone());
    assert_eq!(plugins.install(hello_panel()), None);
    assert!(plugins.set_on(EXAMPLE.into(), true));
    // what it put in the app as it started: its commands, menu items and settings
    until("it started", || plugins.commands().iter().any(|c| c.name == "example.hello-panel:hello"));
    until("it subscribed", || plugins.hooks.v2_listens(crate::plugin_host::PluginEvent::DocumentOpen));
    let shown = card(&plugins, EXAMPLE);
    assert_eq!(shown.controls.len(), 2, "{:?}", shown.controls);
    assert_eq!(shown.actions.len(), 2);
    let layers_row = plugins.actions_in(PluginPlace::Layers);
    assert_eq!(layers_row.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["example.hello-panel.hello"]);
    // the artwork opened: on a GPU if there is one, to read its pixels
    let (session, on_gpu) = plugin_canvas(64, 128);
    session.set_color(1.0, 0.0, 0.0);
    session.use_plugins(Arc::clone(&plugins));
    until("it was told the artwork opened", || kept(&dir, EXAMPLE).storage.get("opened") == Some(&json!(1)));
    // its menu item in the Layers panel: a layer, a frame painted, the canvas fitted, a panel
    let before = session.layers().len();
    assert!(plugins.run_action("example.hello-panel.hello".into(), Arc::clone(&session)));
    until("its panel showed", || plugins.panel().is_some());
    until("its message was done", || session.shared.lock().plugin_stepping == 0);
    let layers = session.layers();
    assert_eq!(layers.len(), before + 1);
    let hello = layers.iter().find(|l| l.name == "Hello").expect("its layer");
    let panel = plugins.panel().unwrap();
    assert_eq!(panel.title, "Hello");
    assert!(matches!(&panel.rows[1], crate::PanelRow::Button { label } if label == "Paint the frame again"));
    let commands = plugins.take_commands();
    assert!(
        commands.iter().any(|c| matches!(c, AppCommand::Quick { action: crate::QuickAction::FitCanvas, .. })),
        "{commands:?}"
    );
    let painted = kept(&dir, EXAMPLE).storage.get("painted").cloned();
    assert_eq!(kept(&dir, EXAMPLE).storage.get("hello_layer"), Some(&json!(hello.id)));
    if on_gpu {
        assert_eq!(painted, Some(json!(true)));
        assert_eq!(crate::tests::pixel(&session, 0, 0), [255, 0, 0, 255], "its frame, in the paint colour");
        assert_ne!(crate::tests::pixel(&session, 32, 32), [255, 0, 0, 255], "inside it, as it was");
        // The canvas holds the undo history.
        session.undo();
        assert_eq!(session.layers().len(), before, "one undo takes its layer and its frame back");
        session.redo();
        assert!(session.layers().iter().any(|layer| layer.id == hello.id), "redo brings the layer back");
    }
    // its panel touched: it is told by the row's key
    assert!(plugins.panel_touched(1, 1.0, Arc::clone(&session)));
    until("it was told the touch", || kept(&dir, EXAMPLE).storage.get("repainted") == Some(&json!(1)));
    // its settings, set on its card: kept with it, and it told
    assert_eq!(plugins.set_slider("example.hello-panel.frame".into(), 9.4), Some(9.0));
    assert_eq!(kept(&dir, EXAMPLE).settings.get("frame"), Some(&json!(9.0)));
    assert!(plugins.set_switch("example.hello-panel.count_strokes".into(), true));
    // a stroke ended
    session.tell_plugins(crate::plugin_run::Hook::StrokeKept);
    until("it counted the stroke", || kept(&dir, EXAMPLE).storage.get("strokes") == Some(&json!(1)));
    // the person closes its panel, then turns it off: gone, with what it put in the app
    plugins.close_panel();
    assert!(plugins.panel().is_none());
    assert!(plugins.set_on(EXAMPLE.into(), false));
    assert!(!runs(&plugins, EXAMPLE));
    assert!(plugins.actions_in(PluginPlace::Layers).is_empty());
    // its settings stay on its card, as it last gave them, to set while it is off, and its menu
    // items, which do nothing until it is on
    let off = card(&plugins, EXAMPLE);
    assert_eq!((off.controls.len(), off.actions), (2, shown.actions));
    assert!(!plugins.run_action("example.hello-panel.hello".into(), Arc::clone(&session)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_plugin_in_the_compatibility_suite_still_loads() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-compat");
    let mut found = 0;
    for api in std::fs::read_dir(&suite).unwrap() {
        let api = api.unwrap().path();
        if !api.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(&api).unwrap() {
            let path = file.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("procraft-plugin") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let package = crate::plugin_file::read_package(&bytes)
                .unwrap_or_else(|e| panic!("{} no longer loads: {e:?}", path.display()));
            assert!(package.manifest.api >= 1, "{}", path.display());
            found += 1;
        }
    }
    assert!(found >= 1, "the suite holds the example at least");
}

#[test]
fn a_plugin_is_told_of_exports_and_subscribes_only_to_events_this_app_has() {
    let dir = store("exports");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    let id = "jane.exports";
    let code = calling(
        &[
            ("events.subscribe", json!({ "events": ["export.done", "gallery.open"] })),
            // (no frames to change here: refused, the rest kept)
            ("events.subscribe", json!({ "events": ["frame.change"] })),
        ],
        &[("storage.set", json!({ "key": "told", "value": 1 }))],
    );
    assert_eq!(plugins.install(package(&manifest(id, "Exports"), &code)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it subscribed", || plugins.hooks.v2_listens(crate::plugin_host::PluginEvent::ExportDone));
    assert!(plugins.hooks.v2_listens(crate::plugin_host::PluginEvent::GalleryOpen));
    assert!(!plugins.hooks.v2_listens(crate::plugin_host::PluginEvent::FrameChange), "no frames here");
    assert_eq!(kept(&dir, id).storage.get("told"), None);
    // a time-lapse exported: told, whether or not a folder takes it
    assert!(!plugins.video_exported("cat.mp4".into(), "Cat".into()));
    until("it was told", || kept(&dir, id).storage.get("told") == Some(&json!(1)));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plugin_reaches_the_folder_its_card_was_given_and_no_other() {
    let dir = store("granted");
    let outside = std::env::temp_dir().join(format!("procraft-granted-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    plugins.use_folder_access(Arc::new(crate::folders::PlainFolderAccess), dir.clone());
    let id = "jane.granted";
    let mut m = manifest(id, "Granted");
    m["controls"] = json!([{ "key": "folder", "type": "folder", "label": "Folder" }]);
    let code = calling(
        &[("commands.register", json!({ "name": "save", "label": "Save" }))],
        &[
            ("files.write", json!({ "folder": "folder", "path": "Cat.txt", "data": "Y2F0" })),
            ("files.write", json!({ "folder": "elsewhere", "path": "Dog.txt", "data": "ZG9n" })),
            ("storage.set", json!({ "key": "saved", "value": 1 })),
        ],
    );
    assert_eq!(plugins.install(package(&m, &code)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it started", || plugins.commands().iter().any(|c| c.name == format!("{id}:save")));
    // no folder given yet: nothing written anywhere
    assert!(plugins.run_command(format!("{id}:save"), String::new()));
    until("it ran", || kept(&dir, id).storage.get("saved") == Some(&json!(1)));
    assert!(!outside.join("Cat.txt").exists());
    // given on its card: written there, whole; a folder it wasn't given still refused
    assert!(plugins.set_folder(format!("{id}.folder"), outside.to_string_lossy().into_owned(), "Outside".into()));
    assert!(plugins.run_command(format!("{id}:save"), String::new()));
    until("it wrote", || outside.join("Cat.txt").exists());
    assert_eq!(std::fs::read(outside.join("Cat.txt")).unwrap(), b"cat");
    // only the file it was asked for (each message writes it again, the card's change too: a write
    // still under way has its own file beside it until it is renamed into place)
    let names: Vec<String> = std::fs::read_dir(&outside)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !(name.starts_with(".Cat.txt.") && name.ends_with(".partial")))
        .collect();
    assert_eq!(names, ["Cat.txt"], "only the file it was asked for");
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

/// A module making API calls as it starts (`start`, as [`calling`]), its messages done by the
/// text-format `message` (the body of `procraft_message`, ending in its answer).
fn starting_then(start: &[(&str, Value)], message: &str) -> Vec<u8> {
    let mut data = String::new();
    let mut code = String::new();
    let mut at = 16_usize;
    for (method, args) in start {
        let args = args.to_string();
        let (m, a) = (at, at + method.len());
        at = a + args.len();
        data.push_str(&format!("(data (i32.const {m}) \"{method}{}\")\n", args.replace('"', "\\\"")));
        code.push_str(&format!(
            "(drop (call $call (i32.const {m}) (i32.const {}) (i32.const {a}) (i32.const {})))\n",
            method.len(),
            args.len()
        ));
    }
    module(&format!(
        r#"{data}
        (func (export "procraft_start") (result i32) {code} i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32) {message})"#
    ))
}

#[test]
fn a_plugin_wraps_or_replaces_the_app_s_commands_and_one_that_fails_never_takes_one_away() {
    let dir = store("dispatch");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    // (a second to answer, as the tests run under load)
    plugins.scale_timers(0.5);
    let undo = AppCommand::Key { shortcut: crate::KeyShortcut::Undo };
    let new_layer = AppCommand::Quick { action: crate::QuickAction::NewLayer, x: 1.0, y: 2.0 };
    // nothing steps in: the app does its own
    assert!(plugins.dispatch(undo.clone()));
    plugins.command_done(undo.clone());
    // wrapped: told, and the app does its own
    let wrapping = calling(
        &[("commands.wrap", json!({ "name": "layer.new" })), ("storage.set", json!({ "key": "on", "value": 1 }))],
        &[("storage.set", json!({ "key": "told", "value": 1 }))],
    );
    let id = "jane.wrapping";
    assert_eq!(plugins.install(package(&manifest(id, "Wrapping"), &wrapping)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it wrapped", || kept(&dir, id).storage.get("on") == Some(&json!(1)));
    assert!(plugins.dispatch(new_layer.clone()), "a wrapped command is the app's to do");
    plugins.command_done(new_layer.clone());
    until("it was told", || kept(&dir, id).storage.get("told") == Some(&json!(1)));
    assert!(plugins.dispatch(undo.clone()), "only what it wraps");
    // turned off: the app's again, and no one told
    plugins.set_on(id.into(), false);
    assert!(plugins.dispatch(new_layer.clone()));
    // replaced and taken: the app's own isn't done, then or later
    let id = "jane.taking";
    let taking = calling(
        &[("commands.replace", json!({ "name": "edit.undo" })), ("storage.set", json!({ "key": "on", "value": 1 }))],
        &[("storage.set", json!({ "key": "told", "value": 1 }))],
    );
    assert_eq!(plugins.install(package(&manifest(id, "Taking"), &taking)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it replaced", || kept(&dir, id).storage.get("on") == Some(&json!(1)));
    assert!(!plugins.dispatch(undo.clone()), "replaced");
    until("it was told", || kept(&dir, id).storage.get("told") == Some(&json!(1)));
    until("it's done", || plugins.hooks.v2_host(id).is_some_and(|h| h.idle()));
    std::thread::sleep(Duration::from_millis(200));
    assert!(plugins.take_commands().is_empty(), "taken");
    plugins.set_on(id.into(), false);
    // replaced and let go ahead on its message: the app does its own on its next turn
    let id = "jane.passing";
    let passing = calling(
        &[("commands.replace", json!({ "name": "edit.undo" })), ("storage.set", json!({ "key": "on", "value": 1 }))],
        // (the second call this app's dispatcher waits on)
        &[("commands.pass", json!({ "call": 2 }))],
    );
    assert_eq!(plugins.install(package(&manifest(id, "Passing"), &passing)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it replaced", || kept(&dir, id).storage.get("on") == Some(&json!(1)));
    assert!(!plugins.dispatch(undo.clone()));
    until("it went ahead", || plugins.take_commands() == [undo.clone()]);
    plugins.set_on(id.into(), false);
    // failing on it: goes ahead, and the plugin is switched off
    let id = "jane.failing";
    let failing = starting_then(&[("commands.replace", json!({ "name": "edit.undo" }))], "unreachable");
    assert_eq!(plugins.install(package(&manifest(id, "Failing"), &failing)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it started", || plugins.hooks.v2_host(id).is_some_and(|h| h.idle()));
    assert!(!plugins.dispatch(undo.clone()));
    until("it went ahead", || plugins.take_commands() == [undo.clone()]);
    until("it stopped", || !runs(&plugins, id));
    assert!(plugins.dispatch(undo.clone()), "the app's again");
    // too slow: goes ahead once its time is up
    let id = "jane.slow";
    let slow = starting_then(&[("commands.replace", json!({ "name": "edit.undo" }))], "(loop br 0) i32.const 0");
    assert_eq!(plugins.install(package(&manifest(id, "Slow"), &slow)), None);
    assert!(plugins.set_on(id.into(), true));
    until("it started", || plugins.hooks.v2_host(id).is_some_and(|h| h.idle()));
    let asked = Instant::now();
    assert!(!plugins.dispatch(undo.clone()));
    until("it went ahead", || plugins.take_commands() == [undo.clone()]);
    assert!(asked.elapsed() < Duration::from_secs(5), "within its time, not the message's");
    plugins.set_on(id.into(), false);
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin calls the app's own methods, made from what its screens call (`app.canvas.<method>`),
/// their arguments by name: done on the artwork open, a change as one step of its history.
#[test]
fn a_plugin_calls_the_app_s_own_methods_by_name() {
    let dir = store("app-api");
    let plugins = Plugins::with_store(dir.clone());
    let (session, on_gpu) = plugin_canvas(64, 64);
    session.use_plugins(Arc::clone(&plugins));
    let id = session.layers().first().map(|l| l.id).unwrap();
    let code = calling(
        &[
            ("app.canvas.set_grey_view", json!({ "on": true })),
            ("app.canvas.rename_layer", json!({ "id": id, "name": "Sky" })),
        ],
        &[],
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &code)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    let named = || session.layers().iter().find(|l| l.id == id).map(|l| l.name.clone());
    until("it renamed the layer", || named().as_deref() == Some("Sky"));
    assert!(session.grey_view());
    until("its start was done", || session.shared.lock().plugin_stepping == 0);
    if on_gpu {
        session.undo();
        assert_ne!(named().as_deref(), Some("Sky"), "one undo takes its change back");
    }
    assert!(plugins.set_on(HELLO.into(), false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a version 2 plugin subscribes to as the artwork changes, besides a stroke kept and a layer
/// added: a stroke starting, the layer painting goes to, a layer deleted (by undo too), the
/// selection, the brush and the view; each told as it changes, never of nothing.
#[test]
fn a_plugin_is_told_strokes_starting_layers_chosen_and_deleted_the_selection_the_brush_and_the_view() {
    use crate::plugin_host::{HostShared, PluginEvent as Event};
    let dir = store("events-more");
    let plugins = Plugins::with_store(dir.clone());
    let (session, on_gpu) = plugin_canvas(64, 64);
    session.use_plugins(Arc::clone(&plugins));
    let shared =
        HostShared::new("jane.events".into(), "1.0.0".into(), None, Arc::downgrade(&plugins), Default::default());
    let subscribed = [
        Event::StrokeStart,
        Event::LayerDelete,
        Event::LayerSelect,
        Event::SelectionChange,
        Event::BrushChange,
        Event::ViewChange,
    ];
    shared.set_events(subscribed.iter().fold(0, |bits, e| bits | e.bit()));
    plugins.hooks.put_on_v2(Arc::clone(&shared));
    let told = |event: &str| -> Vec<Value> {
        shared.take_waiting().into_iter().filter(|m| m["type"] == "event" && m["event"] == event).collect()
    };
    let first = session.layers().first().map(|l| l.id).unwrap();
    // a layer added is the one painted on; deleted, it is told gone and the one painted on again
    let added = session.add_layer();
    assert_eq!(told("layer.select").last().map(|m| m["id"].clone()), Some(json!(added)));
    assert!(session.delete_layer(added));
    let waiting = shared.take_waiting();
    let of = |event: &str| waiting.iter().filter(|m| m["event"] == event).collect::<Vec<_>>();
    assert_eq!(of("layer.delete").iter().map(|m| m["id"].clone()).collect::<Vec<_>>(), [json!(added)]);
    assert!(of("layer.select").last().is_some_and(|m| m["id"] != json!(added)), "{waiting:?}");
    // undone, the delete brings it back; the add undone deletes it again
    if on_gpu {
        session.undo();
        assert!(session.layers().iter().any(|l| l.id == added));
        session.undo();
        assert_eq!(told("layer.delete").iter().map(|m| m["id"].clone()).collect::<Vec<_>>(), [json!(added)]);
    }
    assert!(session.layers().iter().all(|l| l.id != added));
    assert!(session.layers().iter().any(|l| l.id == first));
    // the selection (kept by an undo step on the GPU), and the same again: told once
    if on_gpu {
        use procraft_engine::{geom::Vec2, selection::Mask};
        let rect = || Mask::rect(64, 64, Vec2::new(4.0, 4.0), Vec2::new(20.0, 20.0));
        session.plugin_set_selection(Some(rect()));
        assert_eq!(told("selection.change").iter().map(|m| m["empty"].clone()).collect::<Vec<_>>(), [json!(false)]);
        session.plugin_set_selection(Some(rect()));
        assert!(told("selection.change").is_empty(), "told the same selection again");
        session.select_none();
        assert_eq!(told("selection.change").last().map(|m| m["empty"].clone()), Some(json!(true)));
    }
    // another brush, and the same again (nothing told)
    let current = session.current_brush();
    let other = (0..3).find(|&i| i != current.index).unwrap();
    assert!(session.select_brush(current.set, other));
    let brush = told("brush.change");
    assert_eq!(brush.len(), 1);
    assert_eq!(brush[0]["tool"], "paint");
    assert!(brush[0]["name"].is_string());
    assert!(session.select_brush(current.set, other));
    assert!(told("brush.change").is_empty(), "told the same brush again");
    // a stroke starting, with its tool
    session.stroke_begin(crate::PointerKind::Stylus, vec![crate::tests::sample(10.0, 10.0, 0.0)]);
    session.stroke_end(vec![crate::tests::sample(12.0, 12.0, 0.016)]);
    assert_eq!(told("stroke.start").iter().map(|m| m["tool"].clone()).collect::<Vec<_>>(), [json!("paint")]);
    // the view turned, where there is one (on a GPU): told it, at most the latest waiting
    if on_gpu && session.turn_view_to(1.0) {
        for _ in 0..30 {
            let _ = crate::tests::frame_of(&session, 64);
        }
        let view = told("view.change");
        assert_eq!(view.len(), 1, "{view:?}");
        assert!(view[0]["zoom"].as_f64().is_some_and(|z| z > 0.0));
    }
    // a plugin that listens to none of them costs nothing: none is made
    shared.set_events(0);
    plugins.hooks.v2_rehook();
    let _ = session.add_layer();
    assert!(shared.take_waiting().is_empty());
    shared.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's package holding `module` and, in its assets, a picture `knob.png`.
fn package_with_knob(manifest: &Value, module: &[u8]) -> Vec<u8> {
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, module);
    zip.add("assets/knob.png", b"not really a png");
    zip.finish()
}

/// What a drawn panel's plugin waits to be told: its `draw` and `pointer` messages, taken.
fn told_drawn(shared: &crate::plugin_host::HostShared) -> Vec<Value> {
    shared.take_waiting().into_iter().filter(|m| m["type"] == "draw" || m["type"] == "pointer").collect()
}

#[test]
fn a_drawn_panel_is_asked_for_its_picture_shows_the_last_good_one_and_tells_touches_back() {
    use crate::plugin_api::call;
    use crate::plugin_host::HostShared;
    let dir = store("drawn");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    assert_eq!(plugins.install(package_with_knob(&manifest(HELLO, "Hello"), &quiet())), None);
    let shared = HostShared::new(
        HELLO.into(),
        "1.0.0".into(),
        Some(PathBuf::from(&dir)),
        Arc::downgrade(&plugins),
        Default::default(),
    );
    plugins.hooks.put_on_v2(Arc::clone(&shared));
    let mut state = crate::plugin_host::tests::state_of(Arc::clone(&shared));
    let draw = |panel: &str, w: f32, h: f32| json!({ "type": "draw", "panel": panel, "width": w, "height": h });
    // shown: asked for its picture at the size it asked; empty until it draws
    let shown = call(&mut state, "ui.draw_panel", json!({ "id": "curve", "title": "Curve", "size": [200, 100] }));
    assert_eq!(shown, Ok(json!({ "shown": true })));
    assert_eq!(told_drawn(&shared), [draw("curve", 200.0, 100.0)]);
    let panel = plugins.drawn_panel().expect("it shows");
    assert_eq!((panel.plugin.as_str(), panel.id.as_str(), panel.title.as_str()), (HELLO, "curve", "Curve"));
    assert_eq!((panel.width, panel.height, panel.ops.len()), (200.0, 100.0, 0));
    assert_eq!(plugins.panel(), None, "no panel of rows");
    assert!(call(&mut state, "ui.draw_panel", json!({ "id": "Curve", "size": [200, 100] })).is_err());
    assert!(call(&mut state, "ui.draw_panel", json!({ "id": "curve", "size": [10, 100] })).is_err());
    // drawn only on a `draw` message for it, once
    let ops = json!({ "panel": "curve", "ops": [
        { "op": "rect", "rect": [0, 0, 200, 100], "fill": "#202020" },
        { "op": "round_rect", "rect": [10, 10, 80, 30], "radius": 6, "stroke": "#ffffff80", "width": 2 },
        { "op": "line", "from": [0, 50], "to": [200, 50], "stroke": "#ff3b30" },
        { "op": "path", "points": [[0, 0], [10, 20], [30, 5]], "closed": true, "fill": "#34c75940" },
        { "op": "text", "at": [10, 90], "text": "Hello", "size": 13, "align": "middle" },
        { "op": "image", "asset": "knob.png", "rect": [150, 10, 40, 40] },
        { "op": "sparkle", "at": [1, 2] },
        { "op": "clip", "rect": [0, 0, 100, 100] },
        { "op": "unclip" }
    ] });
    let refused = call(&mut state, "ui.draw", ops.clone()).unwrap_err();
    assert_eq!(refused.to_json()["error"], "bad_arguments", "not on a draw message");
    shared.message_begins(&draw("curve", 200.0, 100.0).to_string());
    assert_eq!(call(&mut state, "ui.draw", ops.clone()), Ok(json!({})));
    assert!(call(&mut state, "ui.draw", ops.clone()).is_err(), "once");
    shared.message_ends();
    assert!(told_drawn(&shared).is_empty());
    let drew = plugins.drawn_panel().unwrap().ops;
    let r = |x: f32, y: f32, width: f32, height: f32| DrawnRect { x, y, width, height };
    assert_eq!(
        drew,
        [
            DrawnOp::Rect {
                rect: r(0.0, 0.0, 200.0, 100.0),
                radius: 0.0,
                fill: Some(0x2020_20ff),
                stroke: None,
                width: 1.0
            },
            DrawnOp::Rect {
                rect: r(10.0, 10.0, 80.0, 30.0),
                radius: 6.0,
                fill: None,
                stroke: Some(0xffff_ff80),
                width: 2.0
            },
            DrawnOp::Line { x1: 0.0, y1: 50.0, x2: 200.0, y2: 50.0, colour: 0xff3b_30ff, width: 1.0 },
            DrawnOp::Path {
                points: vec![0.0, 0.0, 10.0, 20.0, 30.0, 5.0],
                closed: true,
                fill: Some(0x34c7_5940),
                stroke: None,
                width: 1.0
            },
            DrawnOp::Text {
                x: 10.0,
                y: 90.0,
                text: "Hello".into(),
                size: 13.0,
                colour: 0xffff_ffff,
                align: DrawnAlign::Middle
            },
            DrawnOp::Image { asset: "knob.png".into(), rect: r(150.0, 10.0, 40.0, 40.0) },
            DrawnOp::Clip { rect: Some(r(0.0, 0.0, 100.0, 100.0)) },
            DrawnOp::Clip { rect: None },
        ],
        "an op this app doesn't know passed over"
    );
    assert_eq!(plugins.drawn_panel_image("knob.png".into()).as_deref(), Some(&b"not really a png"[..]));
    assert_eq!(plugins.drawn_panel_image("../manifest.json".into()), None);
    // asked again while a draw is out: one follows its answer; done without drawing, the last
    // picture stays
    assert_eq!(call(&mut state, "ui.redraw", json!({ "panel": "curve" })), Ok(json!({})));
    assert_eq!(call(&mut state, "ui.redraw", json!({ "panel": "curve" })), Ok(json!({})));
    assert!(call(&mut state, "ui.redraw", json!({ "panel": "other" })).is_err());
    assert_eq!(told_drawn(&shared).len(), 1, "one out at a time");
    shared.message_begins(&draw("curve", 200.0, 100.0).to_string());
    shared.message_ends();
    assert_eq!(told_drawn(&shared), [draw("curve", 200.0, 100.0)], "the one asked meanwhile");
    assert_eq!(plugins.drawn_panel().unwrap().ops, drew);
    // a picture that doesn't hold up is refused, saying which op; the last good one stays
    shared.message_begins(&draw("curve", 200.0, 100.0).to_string());
    let bad = call(&mut state, "ui.draw", json!({ "panel": "curve", "ops": [{ "op": "rect", "fill": "#fff" }] }));
    assert!(bad.unwrap_err().to_json()["message"].as_str().is_some_and(|m| m.starts_with("ops[0]")));
    shared.message_ends();
    assert_eq!(plugins.drawn_panel().unwrap().ops, drew);
    // shown at another size: asked again at it (the same size asks nothing)
    plugins.drawn_panel_size(300.0, 150.0);
    plugins.drawn_panel_size(300.2, 150.0);
    assert_eq!(told_drawn(&shared), [draw("curve", 300.0, 150.0)]);
    assert_eq!(plugins.drawn_panel().map(|p| (p.width, p.height)), Some((300.0, 150.0)));
    shared.message_begins(&draw("curve", 300.0, 150.0).to_string());
    shared.message_ends();
    // touches told in its points, moves waiting folded into the latest
    assert!(plugins.drawn_panel_pointer(DrawnPointer::Down, 5.0, 6.0, Some(0.5)));
    for x in [7.0, 8.0, 9.0] {
        assert!(plugins.drawn_panel_pointer(DrawnPointer::Move, x, 6.0, None));
    }
    assert!(plugins.drawn_panel_pointer(DrawnPointer::Up, 9.0, 6.0, None));
    assert!(!plugins.drawn_panel_pointer(DrawnPointer::Move, f32::NAN, 6.0, None));
    let touches = told_drawn(&shared);
    let kinds: Vec<(&str, f64)> =
        touches.iter().map(|m| (m["pointer"].as_str().unwrap(), m["x"].as_f64().unwrap())).collect();
    assert_eq!(kinds, [("down", 5.0), ("move", 9.0), ("up", 9.0)]);
    assert_eq!((&touches[0]["panel"], &touches[0]["pressure"]), (&json!("curve"), &json!(0.5)));
    // shown again with the same id: its picture kept until it draws anew; a panel of rows in its
    // place closes it
    assert!(call(&mut state, "ui.draw_panel", json!({ "id": "curve", "size": [120, 80] })).is_ok());
    let again = plugins.drawn_panel().unwrap();
    assert_eq!((again.width, again.title.as_str(), again.ops.len()), (120.0, "", drew.len()));
    let rows = json!({ "id": "rows", "title": "Rows", "rows": [{ "type": "text", "text": "Hi" }] });
    assert!(call(&mut state, "ui.show_panel", rows).is_ok());
    assert_eq!(plugins.drawn_panel(), None);
    // closed by the person: the plugin told
    assert!(call(&mut state, "ui.draw_panel", json!({ "id": "curve", "size": [200, 100] })).is_ok());
    shared.take_waiting();
    plugins.close_panel();
    assert_eq!(plugins.drawn_panel(), None);
    assert!(!plugins.drawn_panel_pointer(DrawnPointer::Down, 1.0, 1.0, None));
    assert_eq!(shared.take_waiting(), [json!({ "type": "panel_closed", "panel": "curve" })]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_running_plugin_answers_its_drawn_panel_s_draw_message_and_the_app_shows_the_picture() {
    let dir = store("drawn-running");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    let code = calling(
        &[("ui.draw_panel", json!({ "id": "dial", "size": [100, 100] }))],
        &[(
            "ui.draw",
            json!({ "panel": "dial", "ops": [{ "op": "rect", "rect": [0, 0, 100, 100], "fill": "#ff0000" }] }),
        )],
    );
    assert_eq!(plugins.install(package(&manifest(HELLO, "Hello"), &code)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    until("it drew", || plugins.drawn_panel().is_some_and(|p| p.ops.len() == 1));
    // a touch (whose message it answers with a `ui.draw` refused) leaves the picture as it was
    assert!(plugins.drawn_panel_pointer(DrawnPointer::Down, 50.0, 50.0, None));
    plugins.drawn_panel_size(150.0, 150.0);
    until("it drew at the new size", || plugins.hooks.v2_host(HELLO).is_some_and(|h| h.idle()));
    let panel = plugins.drawn_panel().unwrap();
    assert_eq!((panel.width, panel.ops.len()), (150.0, 1));
    plugins.set_on(HELLO.into(), false);
    assert_eq!(plugins.drawn_panel(), None, "gone with it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's package holding `module` and, in its assets, a page `panel.html` and its script.
fn package_with_page(manifest: &Value, module: &[u8]) -> Vec<u8> {
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, module);
    zip.add("assets/panel.html", b"<!doctype html><script src=\"app.js\"></script>");
    zip.add("assets/app.js", b"craft.post({ hello: 1 });");
    zip.finish()
}

#[test]
fn a_web_panel_serves_only_its_own_assets_holds_posts_until_its_page_loads_and_tells_the_page_s_back() {
    use crate::plugin_api::call;
    use crate::plugin_host::HostShared;
    use craft_plugin_host::web::{BRIDGE, deliver_script};
    let dir = store("web");
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    let mut named = manifest(HELLO, "Hello");
    named["network"] = json!(["api.example.com"]);
    assert_eq!(plugins.install(package_with_page(&named, &quiet())), None);
    let shared = HostShared::new(
        HELLO.into(),
        "1.0.0".into(),
        Some(PathBuf::from(&dir)),
        Arc::downgrade(&plugins),
        Default::default(),
    );
    plugins.hooks.put_on_v2(Arc::clone(&shared));
    let mut state = crate::plugin_host::tests::state_of(Arc::clone(&shared));
    let origin = "https://jane.hello.plugin.invalid";
    // shown: a page its assets hold, at its size, under the policy that lets nothing else in
    let missing = call(&mut state, "ui.web_panel", json!({ "id": "notes", "html": "nope.html", "size": [300, 200] }));
    assert_eq!(missing.unwrap_err().to_json()["error"], "not_found");
    assert!(call(&mut state, "ui.web_panel", json!({ "id": "notes", "html": "app.js", "size": [300, 200] })).is_err());
    let asked = json!({ "id": "notes", "title": "Notes", "html": "panel.html", "size": [300, 200] });
    assert_eq!(call(&mut state, "ui.web_panel", asked.clone()), Ok(json!({ "shown": true })));
    let panel = plugins.web_panel().expect("it shows");
    assert_eq!((panel.plugin.as_str(), panel.id.as_str(), panel.title.as_str()), (HELLO, "notes", "Notes"));
    assert_eq!((panel.width, panel.height, panel.page.as_str()), (300.0, 200.0, "panel.html"));
    assert_eq!(
        (panel.origin_host.as_str(), panel.page_url.as_str()),
        ("jane.hello.plugin.invalid", &*format!("{origin}/panel.html"))
    );
    assert!(
        panel.policy.contains("connect-src 'self';") && panel.policy.contains("form-action 'none'"),
        "{}",
        panel.policy
    );
    assert_eq!(panel.bridge, BRIDGE);
    assert_eq!((plugins.panel(), plugins.drawn_panel()), (None, None));
    // its requests: its assets (either scheme, escapes read, the query left out); nothing else
    let served = plugins.web_panel_request(format!("{origin}/panel.html"));
    let WebAnswer::Asset { bytes, mime, policy } = served else { panic!("{served:?}") };
    assert!(bytes.starts_with(b"<!doctype html>") && mime == "text/html; charset=utf-8" && policy == panel.policy);
    let script = plugins.web_panel_request("craft-plugin://jane.hello.plugin.invalid/%61pp.js?v=2".into());
    assert!(matches!(script, WebAnswer::Asset { ref mime, .. } if mime.starts_with("text/javascript")), "{script:?}");
    assert_eq!(plugins.web_panel_request(format!("{origin}/style.css")), WebAnswer::Missing);
    for url in [
        format!("{origin}/%2e%2e/manifest.json"),
        origin.to_owned(),
        "https://api.example.com/v1".into(),
        "https://jane.hello.plugin.invalid.example.com/panel.html".into(),
        "file:///etc/hosts".into(),
    ] {
        assert_eq!(plugins.web_panel_request(url.clone()), WebAnswer::Blocked, "{url}");
    }
    // the network once the person lets it: https to its manifest's domains only
    assert!(plugins.set_switch(format!("{HELLO}/network"), true));
    assert_eq!(plugins.web_panel_request("https://api.example.com/v1".into()), WebAnswer::Network);
    assert_eq!(plugins.web_panel_request("http://api.example.com/v1".into()), WebAnswer::Blocked);
    assert_eq!(plugins.web_panel_request("https://example.com/".into()), WebAnswer::Blocked);
    assert!(plugins.web_panel().unwrap().policy.contains("connect-src 'self' https://api.example.com;"));
    // it goes only to its own pages
    assert!(plugins.web_panel_navigates(format!("{origin}/other.html#top")));
    assert!(plugins.web_panel_navigates("craft-plugin://jane.hello.plugin.invalid/panel.html".into()));
    assert!(!plugins.web_panel_navigates("https://api.example.com/".into()));
    // posts wait for the page to load, then go as they come; a reload holds those not taken
    assert_eq!(call(&mut state, "ui.web_post", json!({ "panel": "notes", "data": { "n": 1 } })), Ok(json!({})));
    assert_eq!(
        call(&mut state, "ui.web_post", json!({ "panel": "other", "data": 1 })).unwrap_err().to_json()["error"],
        "not_found"
    );
    assert!(plugins.take_web_scripts().is_empty());
    plugins.web_panel_loading();
    assert_eq!(plugins.web_panel_loaded(), [deliver_script(r#"{"n":1}"#)]);
    assert!(call(&mut state, "ui.web_post", json!({ "panel": "notes", "data": "two" })).is_ok());
    assert_eq!(plugins.take_web_scripts(), [deliver_script(r#""two""#)]);
    assert!(plugins.take_web_scripts().is_empty());
    assert!(call(&mut state, "ui.web_post", json!({ "panel": "notes" })).is_ok());
    plugins.web_panel_loading();
    assert!(plugins.take_web_scripts().is_empty(), "the page reloading");
    assert_eq!(plugins.web_panel_loaded(), [deliver_script("null")]);
    // the page's posts reach the plugin as `web` messages
    shared.take_waiting();
    assert!(plugins.web_panel_message(r#"{"hello":1}"#.into()));
    assert!(plugins.web_panel_message("not json".into()));
    assert!(!plugins.web_panel_message("x".repeat(craft_plugin_host::web::MOST_MESSAGE + 1)));
    assert_eq!(
        shared.take_waiting(),
        [
            json!({ "type": "web", "panel": "notes", "data": { "hello": 1 } }),
            json!({ "type": "web", "panel": "notes", "data": "not json" })
        ]
    );
    // a panel of rows in its place closes it; closed by the person, the plugin is told
    let rows = json!({ "id": "rows", "title": "Rows", "rows": [{ "type": "text", "text": "Hi" }] });
    assert!(call(&mut state, "ui.show_panel", rows).is_ok());
    assert_eq!(plugins.web_panel(), None);
    assert_eq!(plugins.web_panel_request(format!("{origin}/panel.html")), WebAnswer::Blocked);
    assert!(call(&mut state, "ui.web_panel", asked).is_ok());
    shared.take_waiting();
    plugins.close_panel();
    assert_eq!(plugins.web_panel(), None);
    assert!(!plugins.web_panel_message("1".into()));
    assert_eq!(shared.take_waiting(), [json!({ "type": "panel_closed", "panel": "notes" })]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's job runs on a worker of its own: its card shows it with a switch that cancels it,
/// the plugin hears it ended, and a plugin turned off takes its jobs with it.
#[test]
fn a_plugin_s_job_shows_on_its_card_until_the_person_cancels_it_and_the_plugin_hears_it_ended() {
    let dir = store("jobs");
    let plugins = Plugins::with_store(dir.clone());
    // its start starts a job that never ends; any message it is told, it notes
    let code = module(
        r#"(data (i32.const 16) "jobs.start{\"name\":\"spin\"}")
        (data (i32.const 64) "storage.set{\"key\":\"told\",\"value\":1}")
        (func (export "procraft_start") (result i32)
            (drop (call $call (i32.const 16) (i32.const 10) (i32.const 26) (i32.const 15))) i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32)
            (drop (call $call (i32.const 64) (i32.const 11) (i32.const 75) (i32.const 24))) i32.const 0)
        (func (export "procraft_job") (param i32 i32) (result i32) (loop $l (br $l)) i32.const 0)"#,
    );
    let mut manifest = manifest(HELLO, "Hello");
    manifest["card"] = json!(true);
    assert_eq!(plugins.install(package(&manifest, &code)), None);
    assert!(plugins.set_on(HELLO.into(), true));
    let job_row = |plugins: &Plugins| {
        card(plugins, HELLO).controls.into_iter().find_map(|c| match c {
            PluginControl::Switch { control } if control.key.contains("/jobs/") => Some(control),
            _ => None,
        })
    };
    until("its job shows on its card", || job_row(&plugins).is_some_and(|row| row.label == "Working: spin"));
    let row = job_row(&plugins).unwrap();
    assert!(row.on);
    assert!(kept(&dir, HELLO).storage.get("told").is_none(), "nothing told it yet");
    // turned off on the card, it is cancelled within moments and the plugin hears of it
    let asked = Instant::now();
    assert!(plugins.set_switch(row.key.clone(), false));
    until("its job ended", || job_row(&plugins).is_none());
    assert!(asked.elapsed() < Duration::from_secs(3), "cancelling took {:?}", asked.elapsed());
    until("it heard its job ended", || kept(&dir, HELLO).storage.get("told").is_some());
    assert!(!plugins.set_switch(row.key, false), "the job is gone");
    // a job of a plugin turned off goes with it
    assert!(plugins.set_on(HELLO.into(), false));
    assert!(plugins.set_on(HELLO.into(), true));
    until("its next job runs", || job_row(&plugins).is_some());
    assert!(plugins.set_on(HELLO.into(), false));
    assert!(crate::plugin_work::jobs().settled(HELLO, Duration::from_secs(5)), "turning it off stops its jobs");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The colours and brushes painted with last, and a brush chosen by the key they come with: what a
/// panel's row of brushes takes too.
#[test]
fn a_plugin_reads_the_recent_colours_and_brushes_and_chooses_one_by_its_key() {
    let dir = store("recent");
    let plugins = Plugins::with_store(dir.clone());
    let session = Arc::new(crate::CanvasSession::new(10, 10));
    session.use_plugins(Arc::clone(&plugins));
    let history = crate::ColourHistory::new();
    session.use_colour_history(Arc::clone(&history));
    history.painted(0x01_0203);
    history.painted(0xFF_0000);
    for place in [(0, 3), (1, 0)] {
        session.shared.lock().note_recent(place);
    }
    assert!(session.select_brush(0, 1) && session.pin_recent_brush(0, 3, true));
    let host = crate::plugin_host::HostShared::new(
        HELLO.into(),
        "1.0.0".into(),
        Some(PathBuf::from(&dir)),
        Arc::downgrade(&plugins),
        Default::default(),
    );
    plugins.hooks.put_on_v2(Arc::clone(&host));
    let call = |method: &str, args: Value| {
        let mut state = crate::plugin_host::tests::state_of(Arc::clone(&host));
        crate::plugin_api::call(&mut state, method, args).map_err(|e| e.to_json()["error"].clone())
    };
    assert_eq!(call("colour.recent", json!({})).unwrap(), json!({ "colours": [0xFF_0000, 0x01_0203] }));
    let recent = call("brushes.recent", json!({})).unwrap();
    let of = |at: usize, key: &str| recent["brushes"][at][key].clone();
    assert_eq!((of(0, "pinned"), of(0, "set"), of(0, "index")), (json!(true), json!(0), json!(3)));
    assert_eq!((of(1, "pinned"), of(1, "set"), of(1, "index")), (json!(false), json!(1), json!(0)));
    let name = session.brush_library()[1].brushes[0].name.clone();
    assert_eq!(of(1, "name"), json!(name));
    assert_ne!(call("brush.get", json!({})).unwrap()["brush"], of(1, "brush"));
    assert_eq!(call("brushes.choose", json!({ "brush": of(1, "brush") })).unwrap(), json!({}));
    assert_eq!((session.current_brush().set, session.current_brush().index), (1, 0));
    assert_eq!(call("brush.get", json!({})).unwrap()["brush"], of(1, "brush"));
    // one that isn't there, and no key at all
    for (args, code) in [
        (json!({ "brush": 0 }), "not_found"),
        (json!({ "brush": 999_i64 << 32 }), "not_found"),
        (json!({}), "bad_arguments"),
        (json!({ "brush": "Pen" }), "bad_arguments"),
    ] {
        assert_eq!(call("brushes.choose", args.clone()).unwrap_err(), code, "{args}");
    }
    assert_eq!((session.current_brush().set, session.current_brush().index), (1, 0));
    // a panel's row of brushes takes the same keys
    let row = json!({ "type": "brushes", "key": "b", "label": "Brushes", "brushes": [of(0, "brush"), of(1, "brush")] });
    call("ui.show_panel", json!({ "id": "p", "title": "Brushes", "rows": [row] })).unwrap();
    let rows = plugins.panel().unwrap().rows;
    assert!(matches!(&rows[0], crate::PanelRow::Brushes { brushes, .. } if brushes[1].name == name), "{rows:?}");
    drop((host, plugins));
    let _ = std::fs::remove_dir_all(&dir);
}
