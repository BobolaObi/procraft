//! Core plugins: those the app comes with, marked core on the Plugins page, removable like any
//! other, staying removed when the app starts again or updates (what the app comes with added
//! again), and restored from the app's own file.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::*;

fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-core-plugins-{name}-{}", std::process::id()));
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
    plugins.use_core_files(files);
    plugins
}

const GRID: &str = "procraft-tests.grid";
const TONE: &str = "procraft-tests.tone";

fn ids(plugins: &Plugins) -> Vec<String> {
    plugins.plugins().into_iter().map(|p| p.id).collect()
}

#[test]
fn a_core_plugin_is_marked_core_and_removed_like_any_other_its_files_gone() {
    let dir = store("remove");
    let files = shipped(vec![("grid", file(GRID, "Grid", "1.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    let plugins = app(&dir, files);
    let shown = plugins.plugins();
    assert!(shown.iter().all(|p| p.core && !p.on), "core and off as they come: {shown:?}");
    // one imported from elsewhere is a community plugin
    assert_eq!(plugins.install(file("jane.other", "Other", "1.0.0")), None);
    assert!(!plugins.plugins().into_iter().find(|p| p.id == "jane.other").unwrap().core);
    assert!(plugins.removed_core().is_empty());
    assert!(plugins.remove(GRID.to_owned()).is_some());
    assert!(!ids(&plugins).contains(&GRID.to_owned()));
    assert!(!PathBuf::from(&dir).join(GRID).exists(), "its files are deleted");
    let removed = plugins.removed_core();
    assert_eq!(removed.len(), 1);
    assert_eq!((removed[0].id.as_str(), removed[0].name.as_str()), (GRID, "Grid"));
    assert_eq!(removed[0].description, "Grid, as the app comes with it.");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_removed_core_plugin_stays_removed_as_the_app_starts_again_and_updates() {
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
    let updated = app(&dir, newer);
    assert_eq!(ids(&updated), [TONE]);
    assert_eq!(updated.removed_core().into_iter().map(|r| r.id).collect::<Vec<_>>(), [GRID]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_removed_core_plugin_is_restored_off_from_the_app_s_own_file() {
    let dir = store("restore");
    let files = shipped(vec![("grid", file(GRID, "Grid", "1.0.0")), ("tone", file(TONE, "Tone", "1.0.0"))]);
    let plugins = app(&dir, files);
    plugins.set_restricted(false);
    assert!(plugins.set_on(GRID.to_owned(), true));
    assert!(plugins.remove(GRID.to_owned()).is_some());
    assert_eq!(plugins.restore_core(GRID.to_owned()), None);
    let grid = plugins.plugins().into_iter().find(|p| p.id == GRID).expect("restored");
    assert!(grid.core && !grid.on, "core, and off as it first came");
    assert!(plugins.removed_core().is_empty());
    // and it stays as the app starts again
    drop(plugins);
    assert!(ids(&app(&dir, files)).contains(&GRID.to_owned()));
    // what the app doesn't come with can't be restored
    let plugins = app(&dir, files);
    assert_eq!(
        plugins.restore_core("jane.other".to_owned()).as_deref(),
        Some("This plugin isn't one the app comes with.")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
