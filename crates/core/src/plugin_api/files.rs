//! The files a plugin has the system's pickers take and save (`files.pick`, `files.save`), and whole
//! folders of its own packed and unpacked (`files.zip`, `files.unzip`): done by the app file by file,
//! never through the plugin's memory.
// i18n: literal file (what a plugin is answered with, for its author to read)

use std::collections::BTreeSet;
use std::path::Path;

use procraft_engine::zip::{ZipReader, ZipWriter};
use serde_json::{Value, json};

use super::{Answer, ApiError, arg, data_path, flag, opt_text, plain, text, whole};
use crate::plugin_file::safe_path;
use crate::plugin_host::HostState;
use crate::plugins::{PluginPick, PluginPickFrom};

/// The most files of an archive unpacked, and the most bytes of one and of all of them.
const MOST_ENTRIES: usize = 1000;
const MOST_ENTRY: usize = 256 << 20;
const MOST_UNPACKED: usize = 1 << 30;

/// `files.pick { accept?, from?, many?, most_side? }`.
pub(super) fn pick(state: &HostState, args: &Value) -> Answer {
    let accept = arg(args, "accept")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let from = match opt_text(args, "from")? {
        None | Some("files") => PluginPickFrom::Files,
        Some("photos") => PluginPickFrom::Photos,
        Some("clipboard") => PluginPickFrom::Clipboard,
        Some(_) => return Err(ApiError::bad("`from` is files, photos or clipboard")),
    };
    let most_side = match arg(args, "most_side") {
        None => None,
        Some(_) => {
            let side = u32::try_from(whole(args, "most_side")?).ok().filter(|s| (16..=16_384).contains(s));
            Some(side.ok_or_else(|| ApiError::bad("`most_side` is 16 to 16384 pixels"))?)
        }
    };
    let pick = PluginPick { accept, from, many: flag(args, "many")?.unwrap_or(false), most_side };
    let platform = state.shared.plugins.upgrade().and_then(|p| p.platform());
    let request = state.shared.number();
    if !platform.is_some_and(|p| p.pick_file(state.shared.id.clone(), request, pick)) {
        return Err(ApiError::unsupported("this app can't show that picker to plugins yet"));
    }
    Ok(json!({ "request": request }))
}

/// `files.save { path, name }`: a file of its own saved where the person chooses.
pub(super) fn save(state: &HostState, args: &Value) -> Answer {
    let path = data_path(state, args)?;
    let name = text(args, "name")?;
    let fits = plain(name, 120) && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
    if !fits || name.starts_with('.') {
        return Err(ApiError::bad("`name` is a file's name"));
    }
    if !path.is_file() {
        return Err(ApiError::not_found("no such file"));
    }
    let platform = state.shared.plugins.upgrade().and_then(|p| p.platform());
    let request = state.shared.number();
    let path = path.to_string_lossy().into_owned();
    if !platform.is_some_and(|p| p.save_file(state.shared.id.clone(), request, path, name.to_owned())) {
        return Err(ApiError::unsupported("this app can't save a file for plugins yet"));
    }
    Ok(json!({ "request": request }))
}

/// `files.zip { from, path }` and `files.unzip { path, to }`.
pub(super) fn packed(state: &HostState, method: &str, args: &Value) -> Answer {
    let folder = |name: &str| data_path(state, &json!({ "path": text(args, name)? }));
    let file = data_path(state, args)?;
    if method == "files.zip" {
        let names = zipped(&folder("from")?, &file)?;
        return Ok(json!({ "files": names }));
    }
    let names = unzipped(&file, &folder("to")?)?;
    Ok(json!({ "files": names }))
}

/// The files under `at`, by their paths from it.
fn listed(at: &Path, under: &str, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        let path = format!("{under}{name}");
        if name.starts_with('.') || found.len() >= MOST_ENTRIES {
            continue;
        }
        if entry.path().is_dir() {
            listed(&entry.path(), &format!("{path}/"), found);
        } else {
            found.insert(path);
        }
    }
}

/// The folder `from` packed as a zip at `to`, whole or not at all: its file `mimetype` first and as
/// it is, as documents that are zips have theirs, pictures as they are, the rest deflated.
fn zipped(from: &Path, to: &Path) -> Result<Vec<String>, ApiError> {
    let mut names = BTreeSet::new();
    listed(from, "", &mut names);
    if names.is_empty() {
        return Err(ApiError::not_found("no such folder, or nothing in it"));
    }
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort_by_key(|name| name != "mimetype");
    let failed = |e: std::io::Error| ApiError::refused(format!("it couldn't be written: {e}"));
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    let beside = to.with_extension("zip.tmp");
    let made = (|| {
        let mut zip = ZipWriter::to(std::io::BufWriter::new(crate::storage::create(&beside)?));
        for name in &names {
            let bytes = std::fs::read(from.join(name))?;
            let squeezed = [".png", ".jpg", ".jpeg", ".webp"].iter().any(|end| name.ends_with(end));
            let ready = procraft_engine::zip::Ready::of(&bytes, name != "mimetype" && !squeezed);
            zip.add_ready(name, ready);
        }
        use std::io::Write as _;
        zip.finish_to()?.flush()?;
        std::fs::rename(&beside, to)
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_file(&beside);
        return Err(failed(e));
    }
    Ok(names)
}

/// The zip at `from` unpacked into the folder `to`: its plain files whose paths stay inside it, the
/// rest left out. Their names.
fn unzipped(from: &Path, to: &Path) -> Result<Vec<String>, ApiError> {
    let zip = ZipReader::open(from).ok_or_else(|| ApiError::bad("it isn't a zip file"))?;
    let mut names: Vec<(String, usize)> = Vec::new();
    for entry in zip.facts() {
        if entry.plain && !entry.encrypted && safe_path(entry.name) && !names.iter().any(|(n, _)| n == entry.name) {
            names.push((entry.name.to_owned(), entry.size));
        }
    }
    let all = names.iter().fold(0_usize, |all, (_, size)| all.saturating_add(*size));
    if names.len() > MOST_ENTRIES || all > MOST_UNPACKED || names.iter().any(|(_, size)| *size > MOST_ENTRY) {
        return Err(ApiError::new("too_big", "there is too much in it"));
    }
    let mut made = Vec::with_capacity(names.len());
    for (name, _) in names {
        // (one that doesn't unpack is left out, the rest as they are)
        let Some(bytes) = zip.read(&name) else { continue };
        let path = to.join(&name);
        let written =
            path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| crate::storage::write(&path, &bytes));
        written.map_err(|e| ApiError::refused(format!("it couldn't be written: {e}")))?;
        made.push(name);
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_packed_comes_back_as_it_was_its_mimetype_first() {
        let dir = std::env::temp_dir().join(format!("procraft-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let from = dir.join("set");
        std::fs::create_dir_all(from.join("pictures")).unwrap();
        std::fs::write(from.join("mimetype"), b"application/x-krita-reference-images").unwrap();
        std::fs::write(from.join("a.xml"), b"<a/>".repeat(100)).unwrap();
        std::fs::write(from.join("pictures/0.png"), [7_u8; 300]).unwrap();
        std::fs::write(from.join(".left"), b"not this").unwrap();
        let packed = dir.join("set.krf");
        assert_eq!(zipped(&from, &packed).unwrap(), ["mimetype", "a.xml", "pictures/0.png"]);
        // (its type where readers look for it: the first entry, as it is)
        let bytes = std::fs::read(&packed).unwrap();
        assert!(bytes.windows(36).any(|w| w == b"application/x-krita-reference-images"));
        assert_eq!(&bytes[30..38], b"mimetype");
        let to = dir.join("back");
        assert_eq!(unzipped(&packed, &to).unwrap().len(), 3);
        assert_eq!(std::fs::read(to.join("a.xml")).unwrap(), b"<a/>".repeat(100));
        assert_eq!(std::fs::read(to.join("pictures/0.png")).unwrap(), [7_u8; 300]);
        assert_eq!(unzipped(&to.join("a.xml"), &to).unwrap_err().code, "bad_arguments");
        assert_eq!(zipped(&dir.join("none"), &packed).unwrap_err().code, "not_found");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_out_of_the_folder_is_left_where_it_is() {
        let dir = std::env::temp_dir().join(format!("procraft-unzip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut zip = ZipWriter::new();
        zip.add("../out.txt", b"out");
        zip.add("in.txt", b"in");
        std::fs::write(dir.join("bad.zip"), zip.finish()).unwrap();
        assert_eq!(unzipped(&dir.join("bad.zip"), &dir.join("to")).unwrap(), ["in.txt"]);
        assert!(!dir.join("out.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
