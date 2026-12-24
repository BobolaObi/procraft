//! Gradient Map's gradient library, the same in every app: kept in a JSON file the app names
//! (`{"gradients": [{"name", "stops": [[position, 0xAARRGGBB], ...]}]}`), each change written at
//! once; with nothing kept yet it holds ours.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use crate::storage::{self, Unread};
use crate::two_runs::merged_lists;

/// A gradient's colour stop: where along it (0..1) and its colour, 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GradientStop {
    pub position: f32,
    pub rgb: u32,
}

/// A gradient to map by: its name and colour stops, in any order (two at least).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GradientInfo {
    pub name: String,
    pub stops: Vec<GradientStop>,
}

/// ProCraft's own gradients.
fn ours() -> Vec<GradientInfo> {
    let g = |name: &str, stops: &[(f32, u32)]| GradientInfo {
        name: name.to_owned(),
        stops: stops.iter().map(|&(position, rgb)| GradientStop { position, rgb }).collect(),
    };
    vec![
        g("Ember", &[(0.0, 0x140A1E), (0.45, 0x9C2A1F), (0.8, 0xF29B38), (1.0, 0xFFF4D6)]),
        g("Glacier", &[(0.0, 0x0B1A33), (0.5, 0x3F7FB5), (1.0, 0xE8F6FF)]),
        g("Moss", &[(0.0, 0x101A0C), (0.5, 0x5C7A34), (1.0, 0xE9F0C8)]),
        g("Citrus", &[(0.0, 0x2B1640), (0.5, 0xE0466A), (1.0, 0xFFE15C)]),
        g("Graphite", &[(0.0, 0x000000), (1.0, 0xFFFFFF)]),
        g("Lagoon", &[(0.0, 0x06202A), (0.55, 0x1B9A8E), (1.0, 0xF4F1D0)]),
    ]
}

/// A new gradient: black to white, named "Gradient".
fn fresh() -> GradientInfo {
    let stops = vec![GradientStop { position: 0.0, rgb: 0x000000 }, GradientStop { position: 1.0, rgb: 0xFFFFFF }];
    GradientInfo { name: "Gradient".into(), stops }
}

/// The colour gradient `g` has at `p` (0..1): its stops' colours mixed between them.
pub fn colour_at(g: &GradientInfo, p: f32) -> u32 {
    let mut stops = g.stops.clone();
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    let Some(first) = stops.first() else { return 0 };
    if p <= first.position {
        return first.rgb;
    }
    for pair in stops.windows(2) {
        let &[a, b] = pair else { continue };
        if p <= b.position {
            let t = if b.position > a.position { (p - a.position) / (b.position - a.position) } else { 1.0 };
            let mix = |shift: u32| {
                let (ca, cb) = (((a.rgb >> shift) & 0xFF) as f32, ((b.rgb >> shift) & 0xFF) as f32);
                ((ca + (cb - ca) * t) as i32).clamp(0, 255) as u32
            };
            return (mix(16) << 16) | (mix(8) << 8) | mix(0);
        }
    }
    stops.last().map_or(0, |s| s.rgb)
}

fn read(text: &str) -> Option<Vec<GradientInfo>> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    let list: Vec<GradientInfo> = root
        .get("gradients")?
        .as_array()?
        .iter()
        .filter_map(|g| {
            let name = g.get("name")?.as_str()?.to_owned();
            let stops = g
                .get("stops")?
                .as_array()?
                .iter()
                .filter_map(|s| {
                    let position = s.get(0)?.as_f64()? as f32;
                    let colour = s.get(1)?.as_i64()?;
                    Some(GradientStop { position: position.clamp(0.0, 1.0), rgb: (colour & 0xFF_FFFF) as u32 })
                })
                .collect::<Vec<_>>();
            (stops.len() >= 2).then_some(GradientInfo { name, stops })
        })
        .collect();
    (!list.is_empty()).then_some(list)
}

/// The gradients kept in `file`, or why they can't be had.
fn read_file(file: &std::path::Path) -> Result<Vec<GradientInfo>, Unread> {
    read(&storage::read_text(file)?).ok_or(Unread::Damaged)
}

fn write(list: &[GradientInfo]) -> String {
    let gradients: Vec<serde_json::Value> = list
        .iter()
        .map(|g| {
            let stops: Vec<serde_json::Value> =
                g.stops.iter().map(|s| serde_json::json!([s.position, i64::from(s.rgb) | 0xFF00_0000])).collect();
            serde_json::json!({ "name": g.name, "stops": stops })
        })
        .collect();
    serde_json::json!({ "gradients": gradients }).to_string()
}

/// The gradient library.
#[derive(uniffi::Object)]
pub struct Gradients {
    library: Arc<Library>,
}

/// The gradients and the file they are kept in.
struct Library {
    file: Option<PathBuf>,
    list: Mutex<Vec<GradientInfo>>,
    /// What was kept as the file was last read or written: another run of the app (two windows on a
    /// computer) may have changed it since ([`merged_lists`]).
    held: Mutex<Vec<GradientInfo>>,
    /// A stop moved since the file was written last, and a thread is at work writing it out.
    moved: AtomicBool,
    keeping: AtomicBool,
}

#[uniffi::export]
impl Gradients {
    /// The gradients kept at `path` (or ours, when none are kept there yet).
    #[uniffi::constructor]
    pub fn open(path: String) -> Arc<Gradients> {
        let file = PathBuf::from(path);
        let kept = storage::read_soon(|| read_file(&file));
        if kept.as_ref().is_err_and(|why| *why == Unread::Damaged) {
            // set aside before the first change writes ours over it
            storage::set_unreadable_aside(&file);
        }
        let kept = kept.unwrap_or_else(|_| ours());
        Arc::new(Gradients { library: Library::holding(Some(file), kept) })
    }

    pub fn list(&self) -> Vec<GradientInfo> {
        self.kept().clone()
    }

    /// The colour gradient `index` has at `p` (0..1), 0xRRGGBB.
    pub fn colour_at(&self, index: u32, p: f32) -> u32 {
        self.kept().get(index as usize).map_or(0, |g| colour_at(g, p))
    }

    /// A new gradient, black to white, just after `after`; returns where it went.
    pub fn add_after(&self, after: u32) -> u32 {
        let mut at = 0;
        self.change(|list| {
            at = (after as usize + 1).min(list.len());
            list.insert(at, fresh());
        });
        at as u32
    }

    /// A new gradient, black to white, at the start of the library (where the phone's Add puts
    /// it); returns where it went, 0.
    pub fn add_first(&self) -> u32 {
        self.change(|list| list.insert(0, fresh()));
        0
    }

    /// A copy of gradient `index` just after it; returns where it went.
    pub fn duplicate(&self, index: u32) -> u32 {
        self.change(|list| {
            if let Some(g) = list.get(index as usize).cloned() {
                list.insert(index as usize + 1, g);
            }
        });
        index + 1
    }

    /// Takes gradient `index` out (the library keeps one).
    pub fn delete(&self, index: u32) {
        self.change(|list| {
            if list.len() > 1 && (index as usize) < list.len() {
                list.remove(index as usize);
            }
        });
    }

    /// Renames it (a blank name is ignored).
    pub fn rename(&self, index: u32, name: String) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize) {
                g.name = name;
            }
        });
    }

    /// A stop at `position` (0..1), coloured as the gradient was there; returns its index.
    pub fn add_stop(&self, index: u32, position: f32) -> u32 {
        let mut at = 0;
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize) {
                let position = position.clamp(0.0, 1.0);
                let rgb = colour_at(g, position);
                g.stops.push(GradientStop { position, rgb });
                at = g.stops.len() - 1;
            }
        });
        at as u32
    }

    pub fn move_stop(&self, index: u32, stop: u32, position: f32) {
        if let Some(s) = self.kept().get_mut(index as usize).and_then(|g| g.stops.get_mut(stop as usize)) {
            s.position = position.clamp(0.0, 1.0);
        }
        self.library.keep_soon();
    }

    pub fn set_stop_colour(&self, index: u32, stop: u32, rgb: u32) {
        self.change(|list| {
            if let Some(s) = list.get_mut(index as usize).and_then(|g| g.stops.get_mut(stop as usize)) {
                s.rgb = rgb & 0xFF_FFFF;
            }
        });
    }

    /// Takes a stop out (a gradient keeps two).
    pub fn delete_stop(&self, index: u32, stop: u32) {
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize)
                && g.stops.len() > 2
                && (stop as usize) < g.stops.len()
            {
                g.stops.remove(stop as usize);
            }
        });
    }
}

impl Gradients {
    fn kept(&self) -> std::sync::MutexGuard<'_, Vec<GradientInfo>> {
        self.library.list()
    }

    /// Changes the library and writes it out at once.
    fn change(&self, f: impl FnOnce(&mut Vec<GradientInfo>)) {
        f(&mut self.kept());
        self.library.write_out();
    }

    /// The gradient's stops as Gradient Map takes them: sorted, (position, r, g, b) each, 0..1.
    pub(crate) fn map_stops(g: &GradientInfo) -> Vec<f32> {
        let mut stops = g.stops.clone();
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        stops
            .iter()
            .flat_map(|s| {
                let ch = |shift: u32| ((s.rgb >> shift) & 0xFF) as f32 / 255.0;
                [s.position, ch(16), ch(8), ch(0)]
            })
            .collect()
    }
}

impl Library {
    fn holding(file: Option<PathBuf>, list: Vec<GradientInfo>) -> Arc<Library> {
        let held = Mutex::new(list.clone());
        Arc::new(Library { file, held, list: Mutex::new(list), moved: false.into(), keeping: false.into() })
    }

    fn list(&self) -> std::sync::MutexGuard<'_, Vec<GradientInfo>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes the library out on a thread of its own, the last of the moves made meanwhile with it: a stop
    /// being dragged moves with every touch, and putting each on the disk would hold the drag up.
    fn keep_soon(self: &Arc<Self>) {
        self.moved.store(true, SeqCst);
        if self.keeping.swap(true, SeqCst) {
            return;
        }
        let library = Arc::clone(self);
        let started = std::thread::Builder::new().name("gradients".into()).spawn(move || {
            loop {
                while library.moved.swap(false, SeqCst) {
                    library.write_out();
                }
                library.keeping.store(false, SeqCst);
                // (one moved since the last look found this thread still at work)
                if !library.moved.load(SeqCst) || library.keeping.swap(true, SeqCst) {
                    return;
                }
            }
        });
        if started.is_err() {
            self.keeping.store(false, SeqCst);
            self.write_out();
        }
    }

    fn write_out(&self) {
        let Some(file) = &self.file else { return };
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let list = self.list().clone();
        // with what another run changed there; not while the file can't be read just now (its gradients
        // would be gone: ours only stand in for them then)
        let all = match storage::read_soon(|| read_file(file)) {
            Ok(theirs) => merged_lists(&held, &list, &theirs),
            Err(Unread::NotNow) => return,
            Err(why) => {
                if why == Unread::Damaged {
                    storage::set_unreadable_aside(file);
                }
                list.clone()
            }
        };
        let tmp = file.with_extension("tmp");
        // on the disk before they take the last ones' place, as the palettes are
        let written = storage::write(&tmp, write(&all)).and_then(|()| storage::flush(&tmp));
        match written.and_then(|()| std::fs::rename(&tmp, file)) {
            Ok(()) => *held = list,
            Err(e) => log::warn!("keeping the gradients: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_reads_what_the_app_wrote_before() {
        let android = r#"{"gradients":[{"name":"Mine","stops":[[0,4278190080],[0.5,4294901760],[1,4294967295]]},{"name":"Short","stops":[[0,4278190080]]}]}"#;
        let list = read(android).expect("read");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].stops[1].rgb, 0xFF0000);
        assert_eq!(read(&write(&list)), Some(list));
        assert_eq!(read("{}"), None);
    }

    /// Two windows open at once: what each does to the gradients is kept, whichever writes last. A file
    /// that can't be read is set aside, not written over.
    #[test]
    fn gradients_changed_in_two_windows_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("procraft-gradients-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gradients.json");
        let open = || Gradients::open(file.to_string_lossy().into_owned());
        let names = || open().list().into_iter().map(|g| g.name).collect::<Vec<_>>();
        let (one, two) = (open(), open());
        one.rename(1, "First's".into());
        two.delete(0);
        assert_eq!(names(), ["First's", "Moss", "Citrus", "Graphite", "Lagoon"]);
        // a stop dragged: the last of its moves is what is kept, once the thread writing them is done
        for x in 1..9 {
            one.move_stop(1, 1, x as f32 / 10.0);
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while (one.library.moved.load(SeqCst) || one.library.keeping.load(SeqCst)) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        two.rename(4, "Second's".into());
        assert_eq!(names(), ["First's", "Moss", "Citrus", "Graphite", "Second's"]);
        let moved = open().list()[0].stops[1].position;
        assert!((moved - 0.8).abs() < 1e-6, "{moved}");

        // on the disk before it takes the last one's place
        storage::FLUSHED.with_borrow_mut(Vec::clear);
        two.rename(4, "Second's".into());
        assert!(storage::FLUSHED.with_borrow(|files| files.contains(&file.with_extension("tmp"))), "not flushed");

        let cut: &[u8] = b"{\"gradients\":[{\"name\":\"Mi";
        std::fs::write(&file, cut).unwrap();
        open().add_first();
        assert_eq!(std::fs::read(dir.join("gradients.json.unreadable")).unwrap(), cut);
        assert_eq!(names().len(), ours().len() + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn colours_between_stops_are_mixed() {
        let g = &ours()[4];
        assert_eq!(colour_at(g, 0.0), 0x000000);
        assert_eq!(colour_at(g, 1.0), 0xFFFFFF);
        assert_eq!(colour_at(g, 0.5), 0x7F7F7F);
        assert_eq!(Gradients::map_stops(g), vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn edits_keep_a_gradient_whole() {
        let dir = std::env::temp_dir().join(format!("procraft-gradients-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("gradients.json");
        let _ = std::fs::remove_file(&path);
        let lib = Gradients::open(path.to_string_lossy().into_owned());
        let at = lib.add_after(0);
        assert_eq!(at, 1);
        let stop = lib.add_stop(at, 0.25);
        assert_eq!(lib.list()[1].stops[stop as usize].rgb, 0x3F3F3F);
        lib.delete_stop(at, 0);
        lib.delete_stop(at, 0);
        assert_eq!(lib.list()[1].stops.len(), 2);
        lib.rename(at, "  ".into());
        assert_eq!(lib.list()[1].name, "Gradient");
        // what was written comes back
        let again = Gradients::open(path.to_string_lossy().into_owned());
        assert_eq!(again.list(), lib.list());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_first_puts_the_new_gradient_at_the_start_and_add_after_still_after() {
        let lib = Gradients { library: Library::holding(None, ours()) };
        let before: Vec<String> = lib.list().iter().map(|g| g.name.clone()).collect();
        assert_eq!(lib.add_first(), 0);
        let list = lib.list();
        assert_eq!(list.len(), before.len() + 1);
        assert_eq!(list[0].name, "Gradient");
        assert_eq!(
            list[0].stops,
            vec![GradientStop { position: 0.0, rgb: 0 }, GradientStop { position: 1.0, rgb: 0xFF_FFFF }]
        );
        // the others keep their order, one place on
        assert_eq!(list[1..].iter().map(|g| g.name.clone()).collect::<Vec<_>>(), before);
        // the tablet's Add is unchanged: just after the chosen one
        assert_eq!(lib.add_after(2), 3);
        assert_eq!(lib.list()[3].name, "Gradient");
        assert_eq!(lib.list()[2].name, before[1]);
    }
}
