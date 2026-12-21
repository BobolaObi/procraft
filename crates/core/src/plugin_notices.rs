//! `removed.json` and `broken.json`, the two files beside `plugins.json` in the list's repository
//! (`docs/plugin-store.md`): plugins an owner took off the list, and exact versions that must be
//! turned off. Read when the list is read, kept whole in the store's folder, read leniently: a bad
//! entry is skipped, a file that isn't one of these means nothing is listed, and nothing here ever
//! panics.

use std::collections::BTreeSet;
use std::path::PathBuf;

use craft_plugin_host::format::App;
use craft_plugin_host::registry::{Fetch, Sources};
use craft_plugin_host::text::{shows_plainly, valid_id};
use serde_json::Value;

const REMOVED: &str = "removed.json";
const BROKEN: &str = "broken.json";
/// What was turned off already, once per id and version.
const APPLIED: &str = "broken-applied.json";
/// Each file at most this long, and at most this many entries in it.
pub(crate) const MOST_BYTES: usize = 1 << 20;
const MOST_ENTRIES: usize = 2_000;
const MOST_REASON: usize = 300;
const MOST_VERSIONS: usize = 200;
const LONGEST_VERSION: usize = 64;

/// A plugin taken off the plugin list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Removed {
    pub id: String,
    pub date: String,
    pub reason: String,
}

/// Versions of a plugin that must be turned off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Broken {
    pub id: String,
    pub versions: Vec<String>,
    pub reason: String,
}

/// `YYYY-MM-DD`, as a real day's shape.
fn is_date(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let number = |r: std::ops::Range<usize>| text.get(r).and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    b.len() == 10
        && digits(0..4)
        && b.get(4) == Some(&b'-')
        && digits(5..7)
        && b.get(7) == Some(&b'-')
        && digits(8..10)
        && (1..=12).contains(&number(5..7))
        && (1..=31).contains(&number(8..10))
}

fn text_field<'a>(entry: &'a Value, name: &str) -> Option<&'a str> {
    entry.get(name).and_then(Value::as_str)
}

fn reason_of(entry: &Value) -> Option<String> {
    let reason = text_field(entry, "reason")?.trim();
    (!reason.is_empty() && shows_plainly(reason, MOST_REASON)).then(|| reason.to_owned())
}

/// The entries of the array `key` of a file of schema 1, or none if it isn't one.
fn entries(bytes: &[u8], key: &str) -> Option<Vec<Value>> {
    if bytes.len() > MOST_BYTES {
        return None;
    }
    let mut v: Value = serde_json::from_slice(bytes).ok()?;
    if v.get("schema").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    match v.get_mut(key)?.take() {
        Value::Array(all) => Some(all.into_iter().take(MOST_ENTRIES).collect()),
        _ => None,
    }
}

/// `removed.json` read; none if the file isn't one (a bad entry in one is passed over).
pub(crate) fn read_removed(bytes: &[u8]) -> Option<Vec<Removed>> {
    let entries = entries(bytes, "removed")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in &entries {
        let (Some(id), Some(date), Some(reason)) = (text_field(e, "id"), text_field(e, "date"), reason_of(e)) else {
            continue;
        };
        if valid_id(id) && is_date(date) && seen.insert(id.to_owned()) {
            out.push(Removed { id: id.to_owned(), date: date.to_owned(), reason });
        }
    }
    Some(out)
}

/// `broken.json` read; none if the file isn't one. One entry to an id (the first), exact versions
/// only.
pub(crate) fn read_broken(bytes: &[u8]) -> Option<Vec<Broken>> {
    let entries = entries(bytes, "broken")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in &entries {
        let (Some(id), Some(date), Some(reason)) = (text_field(e, "id"), text_field(e, "date"), reason_of(e)) else {
            continue;
        };
        let versions: Vec<String> = e
            .get("versions")
            .and_then(Value::as_array)
            .map(|v| {
                v.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && shows_plainly(s, LONGEST_VERSION) && !s.contains(char::is_whitespace))
                    .take(MOST_VERSIONS)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if valid_id(id) && is_date(date) && !versions.is_empty() && seen.insert(id.to_owned()) {
            out.push(Broken { id: id.to_owned(), versions, reason });
        }
    }
    Some(out)
}

/// The two files as kept in the store's folder, and what was turned off already.
#[derive(Clone, Debug)]
pub(crate) struct Notices {
    folder: PathBuf,
}

impl Notices {
    pub fn new(folder: impl Into<PathBuf>) -> Notices {
        Notices { folder: folder.into() }
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        use std::io::Read as _;
        let file = std::fs::File::open(self.folder.join(name)).ok()?;
        let mut bytes = Vec::new();
        file.take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() <= MOST_BYTES).then_some(bytes)
    }

    fn keep(&self, name: &str, bytes: &[u8]) {
        if let Err(e) = crate::plugin_api::write_whole(&self.folder.join(name), bytes) {
            log::warn!("the plugin store couldn't keep {name}: {e}");
        }
    }

    /// The plugins taken off the list, as last kept.
    pub fn removed(&self) -> Vec<Removed> {
        self.read(REMOVED).and_then(|b| read_removed(&b)).unwrap_or_default()
    }

    /// The versions to turn off, as last kept.
    pub fn broken(&self) -> Vec<Broken> {
        self.read(BROKEN).and_then(|b| read_broken(&b)).unwrap_or_default()
    }

    /// Both files read again from `sources`. An answer that isn't one of these files leaves the copy
    /// kept; a file that isn't there (404) empties it; no answer leaves it too, so an offline
    /// start works from the copy.
    pub fn read_again(&self, sources: &Sources, app: &App, fetch: Fetch) {
        for (name, valid) in [
            (REMOVED, (|b: &[u8]| read_removed(b).is_some()) as fn(&[u8]) -> bool),
            (BROKEN, |b: &[u8]| read_broken(b).is_some()),
        ] {
            let url = format!("{}/{}/{}/{name}", sources.raw, sources.repo, craft_plugin_host::registry::LIST_BRANCH);
            match craft_plugin_host::registry::get(app, &url, &[], &sources.hosts, MOST_BYTES, fetch) {
                Ok(got) if got.status == 200 && valid(&got.body) => self.keep(name, &got.body),
                Ok(got) if matches!(got.status, 404 | 410) => {
                    let _ = std::fs::remove_file(self.folder.join(name));
                }
                Ok(got) => log::info!("the plugin store's {name} wasn't taken in: answered {}", got.status),
                Err(problem) => log::info!("the plugin store's {name} wasn't read: {problem:?}"),
            }
        }
    }

    /// What was turned off before: `(id, version)`.
    pub fn applied(&self) -> BTreeSet<(String, String)> {
        let Some(v) = self.read(APPLIED).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            return BTreeSet::new();
        };
        let list = v.get("applied").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        list.iter()
            .filter_map(|p| Some((p.get(0)?.as_str()?.to_owned(), p.get(1)?.as_str()?.to_owned())))
            .take(MOST_ENTRIES * 4)
            .collect()
    }

    pub fn keep_applied(&self, applied: &BTreeSet<(String, String)>) {
        let list: Vec<[&str; 2]> = applied.iter().map(|(id, v)| [id.as_str(), v.as_str()]).collect();
        let bytes = serde_json::to_vec(&serde_json::json!({ "applied": list })).unwrap_or_default();
        self.keep(APPLIED, &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bytes(v: Value) -> Vec<u8> {
        v.to_string().into_bytes()
    }

    #[test]
    fn a_file_that_is_not_one_lists_nothing_and_a_bad_entry_is_passed_over() {
        for bad in [
            &b""[..],
            b"nope",
            b"[]",
            b"{\"schema\": 2, \"removed\": []}",
            b"{\"schema\": 1}",
            b"{\"schema\": 1, \"removed\": 5}",
        ] {
            assert_eq!(read_removed(bad), None, "{}", String::from_utf8_lossy(bad));
            assert_eq!(read_broken(bad), None);
        }
        let big = vec![b' '; MOST_BYTES + 1];
        assert_eq!(read_removed(&big), None);
        let long = "x".repeat(MOST_REASON + 1);
        let removed = json!({ "schema": 1, "removed": [
            { "id": "a.b", "date": "2026-12-01", "reason": "ok" },
            { "id": "a.b", "date": "2026-12-02", "reason": "a second one for the id" },
            { "id": "c.d", "date": "2026-13-01", "reason": "month 13" },
            { "id": "c.d", "date": "2026-12-01", "reason": long },
            { "id": "c.d", "date": "2026-12-01", "reason": "line\nbreak" },
            { "id": "c.d", "date": "2026-12-01", "reason": "" },
            { "id": "C.D", "date": "2026-12-01", "reason": "capitals" },
            { "id": "e.f", "reason": "no date" },
            5, null, "text"
        ]});
        let read = read_removed(&bytes(removed)).unwrap();
        assert_eq!(read, [Removed { id: "a.b".into(), date: "2026-12-01".into(), reason: "ok".into() }]);
    }

    #[test]
    fn broken_versions_are_exact_one_entry_to_an_id() {
        let broken = json!({ "schema": 1, "broken": [
            { "id": "a.b", "versions": ["1.0.2", "", "1.0 3", 4, "1.0.4"], "date": "2026-12-01", "reason": "r" },
            { "id": "a.b", "versions": ["9.9.9"], "date": "2026-12-01", "reason": "again" },
            { "id": "c.d", "versions": [], "date": "2026-12-01", "reason": "no versions" },
            { "id": "c.d", "versions": "1.0.0", "date": "2026-12-01", "reason": "not a list" },
        ]});
        let read = read_broken(&bytes(broken)).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].versions, ["1.0.2", "1.0.4"]);
    }
}
