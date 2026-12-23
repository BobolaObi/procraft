//! The plugins the app comes with: removable like any other, staying removed when the app starts
//! again or updates (what the app comes with added again), and added again, off, from the app's own
//! file.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::*;

fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-shipped-plugins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

/// A version 2 plugin file of `id` at `version`, doing nothing.
fn file(id: &str, name: &str, version: &str) -> Vec<u8> {
    let manifest = json!({
        "id": id, "name": name, "version": version, "minAppVersion": "0.0.1", "api": 1,
        "author": "bearinmindcat", "description": format!("{name}, as the app comes with it."),
    });
    let module = crate::plugin_host::tests::module(
        r#"(func (export "procraft_start") (result i32) i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32) i32.const 0)"#,
    );
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, &module);
    zip.finish()
}

/// Files the app comes with, kept for the run (as the app's own are).
fn shipped(files: Vec<(&'static str, Vec<u8>)>) -> &'static [(&'static str, &'static [u8])] {
    let files: Vec<(&'static str, &'static [u8])> =
        files.into_iter().map(|(name, bytes)| (name, &*Box::leak(bytes.into_boxed_slice()))).collect();
    Box::leak(files.into_boxed_slice())
}

/// The app's plugins kept in `dir`, as an app coming with `files` starts: they are added the first
/// time it comes with each.
fn app(dir: &str, files: &'static [(&'static str, &'static [u8])]) -> Arc<Plugins> {
    let plugins = Plugins::kept_shipping(Some(PathBuf::from(dir)), shipped_digests(files));
    plugins.add_bundled(files);
    plugins.use_shipped_files(files);
    plugins
}

const GRID: &str = "procraft-tests.grid";
const TONE: &str = "procraft-tests.tone";

fn ids(plugins: &Plugins) -> Vec<String> {
    plugins.plugins().into_iter().map(|p| p.id).collect()
}

#[test]
fn a_plugin_the_app_comes_with_is_removed_like_any_other_its_files_gone() {
    let dir = store("remove");
    let files = shipped(vec![("grid", file(GRID, "Grid", "1.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    let plugins = app(&dir, files);
    assert!(plugins.plugins().iter().all(|p| !p.on), "off as they come");
    assert_eq!(plugins.install(file("jane.other", "Other", "1.0.0")), None);
    // Restricted mode knows the app's own by the file, and holds the rest
    assert!(plugins.is_apps_own(GRID) && !plugins.is_apps_own("jane.other"));
    assert!(plugins.remove(GRID.to_owned()).is_some());
    assert_eq!(ids(&plugins), [TONE, "jane.other"]);
    assert!(!PathBuf::from(&dir).join(GRID).exists(), "its files are deleted");
    // what the store lists it by is still known
    let own = &plugins.shipped()[0];
    assert_eq!((own.id.as_str(), own.name.as_str(), own.version.as_str()), (GRID, "Grid", "1.0.0"));
    assert_eq!((own.author.as_str(), own.description.as_str()), ("bearinmindcat", "Grid, as the app comes with it."));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_plugin_file_the_app_comes_with_says_what_the_store_lists_it_by() {
    let dir = store("words");
    let plugins = Plugins::with_bundled(dir.clone());
    assert_eq!(plugins.shipped().len(), crate::bundled::BUNDLED.len());
    for own in plugins.shipped() {
        let here = plugins.plugins().into_iter().find(|p| p.id == own.id).unwrap_or_else(|| panic!("{own:?}"));
        assert_eq!((&own.name, &own.version, &own.author), (&here.name, &here.version, &here.publisher));
        assert!(!own.description.is_empty(), "{own:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_removed_plugin_stays_removed_as_the_app_starts_again_and_updates() {
    let dir = store("stays");
    let files = shipped(vec![("grid", file(GRID, "Grid", "1.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    let plugins = app(&dir, files);
    assert!(plugins.remove(GRID.to_owned()).is_some());
    drop(plugins);
    // the next start adds what the app comes with again: not the one removed
    let again = app(&dir, files);
    assert_eq!(ids(&again), [TONE]);
    drop(again);
    // an update of the app, coming with a newer file of it: still removed
    let newer = shipped(vec![("grid", file(GRID, "Grid", "2.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    assert_eq!(ids(&app(&dir, newer)), [TONE]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_removed_plugin_is_added_again_off_from_the_app_s_own_file() {
    let dir = store("again");
    let files = shipped(vec![("grid", file(GRID, "Grid", "1.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    let plugins = app(&dir, files);
    assert!(plugins.set_on(GRID.to_owned(), true), "the app's own run in Restricted mode");
    assert!(plugins.remove(GRID.to_owned()).is_some());
    assert_eq!(plugins.add_shipped(GRID), None);
    let grid = plugins.plugins().into_iter().find(|p| p.id == GRID).expect("added again");
    assert!(plugins.is_apps_own(GRID) && !grid.on, "the app's own, and off as it first came");
    // and it stays, off, as the app starts again
    drop(plugins);
    let plugins = app(&dir, files);
    assert!(plugins.plugins().iter().any(|p| p.id == GRID && !p.on));
    // what the app doesn't come with can't be
    assert_eq!(plugins.add_shipped("jane.other").as_deref(), Some("This plugin couldn't be installed."));
    let _ = std::fs::remove_dir_all(&dir);
}
