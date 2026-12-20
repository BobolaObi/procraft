// i18n: literal file (the log's words)
//! A ceiling on what the layers' textures may take, learnt from how the app's runs end (Android).
//!
//! The device's budget for the layers' textures (a quarter of its memory, see
//! `layers::set_resident_budget`) is a guess: what else the app holds (strokes, caches, the
//! history, the brushes' pictures) and what the system leaves it differ from device to device. A
//! tablet that runs short anyway has the system end the app in front of the person, or its GPU
//! refuse a texture, or lose its device (a Mali short of memory loses it rather than refusing what
//! is asked, #500). Each lowers the ceiling for the starts after by a quarter of what it was, to an
//! eighth of the budget at the least; past it, the layers not worked on are kept compressed off the
//! GPU, cut to what they hold (the canvas's parking).
//!
//! Only where the layers could have been what was too much: they held more than the lowest ceiling
//! would leave them anyway, and a good part of what the app held ([`much_of`]). A tablet (6 GB,
//! #617) whose app the system ended four times in as many minutes as it opened an artwork, its layers
//! holding 53 MB of the app's 800, had its ceiling cut by each, and by thirteen more: an artwork of
//! 26 layers then worked with one on the GPU, the others fetched at each touch, and it was ended all
//! the same. What the layers held is known from the note each run leaves as it goes ([`RunNote`]);
//! a run that left none says nothing. Ended in the background, as the system ends any app it keeps
//! there, a run says nothing against the layers either, but within moments of leaving the front,
//! and not by a cleaner's own doing ([`short_of_memory`]).
//!
//! Runs that had an artwork open and end well raise it again, an eighth of the budget each few of
//! them ([`EACH_FIRST`]), back to the whole budget. Short again after a raise, the next waits for
//! twice as many, so that a device that does run short there is ended ever less often.
//!
//! The ceiling is kept in [`RECORD`] beside the GPU's start record, as a share of the budget in
//! 1024ths, with how many runs have ended well since it last moved, how often it was lowered, the
//! newest run's end counted (none before it counts again) and how many runs raise it. A record of a
//! build that counted each end, whatever the app held, names no such number: it is taken for one
//! lowering at the most ([`Ceiling::of_this_build`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::device::EndedRun;

/// The file in the GPU record's folder that keeps the ceiling (see the module's note).
pub(crate) const RECORD: &str = "memory-ceiling.txt";

/// The file beside it that keeps what this run's layers hold, for the next start (see [`RunNote`]).
pub(crate) const RUN: &str = "memory-run.txt";

/// The whole budget, as a share in 1024ths.
const WHOLE: u32 = 1024;

/// The least share the ceiling comes down to: an eighth of the budget.
const LEAST: u32 = 128;

/// What the ceiling comes up by after runs that end well: an eighth of the budget.
const RAISED_BY: u32 = 128;

/// How many runs ending well raise the ceiling (see [`RAISED_BY`]), at first, and at the most once it
/// has been lowered again and again after a raise.
const EACH_FIRST: u32 = 2;
const EACH_MOST: u32 = 16;

/// A run ended this soon after the app left the front (ms) is ended for what it held there.
const JUST_LEFT_MS: i64 = 10_000;

/// Android's reasons for a run's end that are its memory's (`ApplicationExitInfo`): the system
/// short of memory (`REASON_LOW_MEMORY`), and using too much (`REASON_EXCESSIVE_RESOURCE_USAGE`).
const SHORT_OF_MEMORY: i32 = 3;
const TOO_MUCH: i32 = 9;

/// And those that are the app's own failing: it crashed (Kotlin's, native), or stopped responding.
/// They say nothing of memory, for or against.
const FAILED: [i32; 3] = [4, 5, 6];

/// The share of the budget the layers' textures may take in this run, in 1024ths.
static SHARE: AtomicU32 = AtomicU32::new(WHOLE);

/// Whether this run's GPU has refused memory already (lowered once a run, see [`gpu_refused`]).
static REFUSED: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
std::thread_local! {
    /// A test's own share for the canvases made on its thread, tests on other threads keeping theirs.
    pub(crate) static TEST_SHARE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    /// And its own run.
    static TEST_RUN: std::cell::RefCell<Run> = const { std::cell::RefCell::new(Run::new()) };
}

/// This run's share (see [`SHARE`]); a test's own, the whole budget unless it sets one (tests on
/// other threads not seeing what one learns).
fn share() -> u32 {
    #[cfg(test)]
    return TEST_SHARE.with(std::cell::Cell::get).unwrap_or(WHOLE);
    #[cfg(not(test))]
    SHARE.load(Ordering::Relaxed)
}

/// `budget` (the device's for the layers' textures, bytes; 0: none) under the ceiling.
pub(crate) fn capped(budget: u64) -> u64 {
    budget / u64::from(WHOLE) * u64::from(share().clamp(LEAST, WHOLE))
}

/// Milliseconds since 1970, as Android times a run's end.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_millis()).ok()).unwrap_or(0)
}

/// What a run leaves noted of itself for the next start, as it goes: the system ends a run without
/// a word to it, and says only what the app held as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RunNote {
    /// When it started (milliseconds since 1970).
    started: i64,
    /// What its layers' textures held when last noted, bytes, and the device's budget for them.
    layers: u64,
    budget: u64,
    /// Whether it had an artwork open.
    artwork: bool,
    /// When it last left the front (none so far: 0).
    left: i64,
}

impl RunNote {
    fn line(&self) -> String {
        format!(
            "started {}, layers {}, budget {}, artwork {}, left {}",
            self.started,
            self.layers,
            self.budget,
            u8::from(self.artwork),
            self.left
        )
    }

    /// A line written by [`RunNote::line`]; none if it isn't one.
    fn parse(text: &str) -> Option<RunNote> {
        let mut fields = text.lines().next()?.split(',').map(str::trim);
        let mut next = |name: &str| fields.next()?.strip_prefix(name)?.trim().parse::<i64>().ok();
        let started = next("started ")?;
        let layers = u64::try_from(next("layers ")?).ok()?;
        let budget = u64::try_from(next("budget ")?).ok()?;
        let artwork = next("artwork ")? != 0;
        let left = next("left ")?;
        Some(RunNote { started, layers, budget, artwork, left })
    }
}

/// This run: where its note is kept (none: it isn't, off Android) and what it says, what its
/// canvases' layers hold, and what of that is written.
struct Run {
    dir: Option<PathBuf>,
    note: RunNote,
    /// What each canvas's layers hold (bytes), as its frames last looked, by its session.
    looked: Vec<(usize, u64)>,
    /// What those of the canvas made last hold (or are about to, while it is made), until frames look.
    making: u64,
    written: RunNote,
}

impl Run {
    const fn new() -> Run {
        const NOTE: RunNote = RunNote { started: 0, layers: 0, budget: 0, artwork: false, left: 0 };
        Run { dir: None, note: NOTE, looked: Vec::new(), making: 0, written: NOTE }
    }

    /// What the layers hold in all, bytes.
    fn layers(&self) -> u64 {
        self.looked.iter().map(|(_, bytes)| bytes).sum::<u64>().saturating_add(self.making)
    }

    /// The note as the run now stands; where it is to be written, if it has changed enough to be (by
    /// a 32nd of the budget, or in anything but what the layers hold).
    fn noted(&mut self) -> Option<PathBuf> {
        self.note.layers = self.layers();
        self.note.budget = crate::layers::device_budget();
        let was = self.written;
        let step = (self.note.budget / 32).max(1 << 20);
        let same = self.note.layers.abs_diff(was.layers) < step
            && (self.note.layers == 0) == (was.layers == 0)
            && RunNote { layers: 0, ..self.note } == RunNote { layers: 0, ..was };
        if same { None } else { self.dir.clone() }
    }
}

/// `change` made to this run, and its note written if that changed enough (see [`Run::noted`]): on a
/// thread of its own, so that no frame or touch waits for the storage.
fn change_run(change: impl FnOnce(&mut Run)) {
    let write_to = with_run(|run| {
        change(run);
        let dir = run.noted()?;
        run.written = run.note;
        Some(dir)
    });
    let Some(dir) = write_to else { return };
    #[cfg(test)]
    write_run(&dir);
    #[cfg(not(test))]
    if let Err(e) = std::thread::Builder::new().name("memory note".to_owned()).spawn(move || write_run(&dir)) {
        log::warn!("what the layers hold couldn't be noted: {e}");
    }
}

fn with_run<T>(f: impl FnOnce(&mut Run) -> T) -> T {
    #[cfg(test)]
    return TEST_RUN.with(|run| f(&mut run.borrow_mut()));
    #[cfg(not(test))]
    {
        static THIS: std::sync::Mutex<Run> = std::sync::Mutex::new(Run::new());
        f(&mut THIS.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

/// Writes the run's note into `dir` as it is by now (one at a time, so that the last is the newest).
fn write_run(dir: &Path) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let line = with_run(|run| run.note.line());
    write(&dir.join(RUN), "what the layers hold", &line);
}

/// The layers' textures of the canvas being made are to hold `bytes` (known before the first is
/// read: a run ended as it opens an artwork is ended for them), or hold them, once it is made.
pub(crate) fn making(bytes: u64) {
    change_run(|run| {
        run.making = bytes;
        run.note.artwork = true;
    });
}

/// The layers' textures of session `key`'s canvas hold `bytes`, as its frames look.
pub(crate) fn layers_hold(key: usize, bytes: u64) {
    change_run(|run| {
        run.making = 0;
        match run.looked.iter_mut().find(|(k, _)| *k == key) {
            Some((_, held)) => *held = bytes,
            None => run.looked.push((key, bytes)),
        }
    });
}

/// Session `key` is gone, and what its canvas's layers held.
pub(crate) fn session_gone(key: usize) {
    change_run(|run| run.looked.retain(|(k, _)| *k != key));
}

/// The artwork was left, its canvas let go of.
pub(crate) fn artwork_left() {
    change_run(|run| {
        run.making = 0;
        run.looked.clear();
    });
}

/// The app left the front.
pub(crate) fn front_left() {
    change_run(|run| run.note.left = now_ms());
}

/// What the record keeps (see the module's note).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ceiling {
    /// The share of the budget, in 1024ths.
    share: u32,
    /// Runs that ended well since it last moved.
    clean: u32,
    /// How often it was lowered.
    lowered: u32,
    /// When the newest run counted ended (milliseconds since 1970).
    seen: i64,
    /// How many runs ending well raise it (0: an older build's record, which doesn't say).
    each: u32,
    /// Whether it was raised since it was last lowered.
    raised: bool,
}

impl Default for Ceiling {
    fn default() -> Ceiling {
        Ceiling { share: WHOLE, clean: 0, lowered: 0, seen: 0, each: EACH_FIRST, raised: false }
    }
}

impl Ceiling {
    fn line(&self) -> String {
        format!(
            "share {} of {WHOLE}, clean {}, lowered {}, seen {}, each {}, raised {}",
            self.share,
            self.clean,
            self.lowered,
            self.seen,
            self.each,
            u8::from(self.raised)
        )
    }

    /// A line written by [`Ceiling::line`]; none if it isn't one.
    fn parse(text: &str) -> Option<Ceiling> {
        let mut ceiling = Ceiling { each: 0, ..Ceiling::default() };
        for field in text.lines().next()?.split(',') {
            let field = field.trim();
            if let Some(share) = field.strip_prefix("share ") {
                ceiling.share = share.split_whitespace().next()?.parse::<u32>().ok()?.clamp(LEAST, WHOLE);
            } else if let Some(clean) = field.strip_prefix("clean ") {
                ceiling.clean = clean.parse().ok()?;
            } else if let Some(lowered) = field.strip_prefix("lowered ") {
                ceiling.lowered = lowered.parse().ok()?;
            } else if let Some(seen) = field.strip_prefix("seen ") {
                ceiling.seen = seen.parse().ok()?;
            } else if let Some(each) = field.strip_prefix("each ") {
                ceiling.each = each.parse::<u32>().ok()?.clamp(EACH_FIRST, EACH_MOST);
            } else if let Some(raised) = field.strip_prefix("raised ") {
                ceiling.raised = raised.parse::<u32>().ok()? != 0;
            }
        }
        Some(ceiling)
    }

    /// Read from a record, as this build counts: an older build's lowerings, of which nothing says
    /// whether the layers were to blame, come to one at the most (three quarters of the budget, from
    /// which a device that does run short comes down again, and the others are soon back at the whole).
    /// What is to be said of it, if it changes the share.
    fn of_this_build(self) -> (Ceiling, Option<String>) {
        if self.each > 0 {
            return (self, None);
        }
        let share = self.share.max(WHOLE * 3 / 4);
        let now = Ceiling { share, clean: 0, each: EACH_FIRST, raised: false, ..self };
        let said = (share != self.share).then(|| {
            format!(
                "the layers' textures were down to {}% of the device's budget, lowered {} times by builds that didn't \
                 look at what the layers held: {}% from now on",
                percent(self.share),
                self.lowered,
                percent(share)
            )
        });
        (now, said)
    }

    /// Lowered by a quarter, to [`LEAST`] at the least.
    fn lower(&mut self) {
        self.share = (self.share * 3 / 4).max(LEAST);
        self.clean = 0;
        self.lowered += 1;
        // raised, and short again: the next raise waits for twice as many
        if std::mem::take(&mut self.raised) {
            self.each = (self.each * 2).min(EACH_MOST);
        }
    }

    /// A run that ended well: the ceiling raised after [`Ceiling::each`] of them.
    fn ended_well(&mut self) {
        if self.share >= WHOLE {
            return;
        }
        self.clean += 1;
        if self.clean >= self.each {
            self.share = (self.share + RAISED_BY).min(WHOLE);
            self.clean = 0;
            self.raised = true;
        }
    }
}

/// Whether layers holding `layers` bytes, of a device's `budget` for them, can be what was too much
/// in an app holding `app` bytes (0: not known): more than the lowest ceiling leaves them anyway, and
/// a quarter of what the app held.
fn much_of(layers: u64, budget: u64, app: u64) -> bool {
    budget > 0 && layers >= budget / u64::from(WHOLE) * u64::from(LEAST) && layers >= app / 4
}

/// Whether `run` ended for want of memory: the system short of it, or taking it to use too much.
/// Not where what Android passes on names a cleaner's doing instead, as a phone's own list of apps
/// swiped clean does ("SwipeUpClean", told as short of memory): only the system's own words for it,
/// or none, as it mostly has.
fn short_of_memory(run: &EndedRun) -> bool {
    let said = run.description.trim().to_ascii_lowercase();
    matches!(run.reason, SHORT_OF_MEMORY | TOO_MUCH)
        && (said.is_empty() || ["oom", "lmk", "low mem", "lowmem"].iter().any(|word| said.contains(word)))
}

/// What a run's end says of the ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    /// The layers held too much: it comes down.
    TooMuch,
    /// An artwork was open and the app ended well: it counts towards coming up.
    Well,
    /// Nothing, either way.
    Nothing,
}

/// What `run`, which left `note`, says of the ceiling (see the module's note).
fn says(run: &EndedRun, note: &RunNote) -> Says {
    // (Android's importances: foreground 100, its service 125, visible 200, the screen off 325)
    let in_front = matches!(run.importance, 100 | 125 | 200 | 325);
    let just_left = note.left > 0 && (0..=JUST_LEFT_MS).contains(&(run.ended - note.left));
    if short_of_memory(run) && (in_front || just_left) {
        if much_of(note.layers, note.budget, run.resident) { Says::TooMuch } else { Says::Nothing }
    } else if note.artwork && !FAILED.contains(&run.reason) {
        Says::Well
    } else {
        Says::Nothing
    }
}

/// The ceiling after `runs` (any order) from the one `kept` (none: no record yet) and the `note` the
/// last run to start left, and what is to be said of it; no ceiling if none is to be kept (a record
/// is begun only by a run whose layers held too much), or it stays as it is.
fn after_runs(kept: Option<Ceiling>, runs: &[EndedRun], note: Option<&RunNote>) -> (Option<Ceiling>, Vec<String>) {
    let (mut ceiling, older) = kept.unwrap_or_default().of_this_build();
    let mut said: Vec<String> = older.into_iter().collect();
    // the note is of the first run to end after it began: a run that left none says nothing
    let noted = note.and_then(|note| {
        runs.iter()
            .filter(|r| r.ended >= note.started && r.ended > ceiling.seen)
            .min_by_key(|r| r.ended)
            .zip(Some(note))
    });
    let before = ceiling.share;
    if let Some((run, note)) = noted {
        let held = |of: &str| {
            format!(
                "a run ended for want of memory, its layers holding {} MB of the app's {} MB{of}",
                note.layers >> 20,
                run.resident >> 20
            )
        };
        match says(run, note) {
            Says::TooMuch => {
                ceiling.lower();
                said.push(format!(
                    "{}: they may take {}% of the device's budget from now on (was {}%)",
                    held(""),
                    percent(ceiling.share),
                    percent(before)
                ));
            }
            Says::Well => {
                ceiling.ended_well();
                if ceiling.share != before {
                    said.push(format!(
                        "runs ended well: the layers' textures may take {}% of the device's budget (was {}%)",
                        percent(ceiling.share),
                        percent(before)
                    ));
                }
            }
            Says::Nothing if short_of_memory(run) => {
                said.push(held(&format!(
                    ": not for them, they may take {}% of the device's budget as before",
                    percent(before)
                )));
            }
            Says::Nothing => {}
        }
    }
    ceiling.seen = runs.iter().map(|r| r.ended).fold(ceiling.seen, i64::max);
    let begun = kept.is_some() || ceiling.share < WHOLE;
    (Some(ceiling).filter(|now| begun && kept != Some(*now)), said)
}

fn percent(share: u32) -> u32 {
    (share * 100 + WHOLE / 2) / WHOLE
}

/// The ceiling in `dir` (the GPU record's folder) after `runs`, how the app's last runs ended:
/// written back if it changes, and kept for this run, whose own note begins.
pub(crate) fn update_in(dir: &Path, runs: &[EndedRun]) {
    let path = dir.join(RECORD);
    let kept = read(&path, Ceiling::parse);
    // (asked again by the same run, its window made again: the note is its own by now)
    let begun = with_run(|run| run.dir.is_some());
    let note = if begun { None } else { read(&dir.join(RUN), RunNote::parse) };
    let (now, said) = after_runs(kept, runs, note.as_ref());
    for line in said {
        log::warn!("{line}");
    }
    if let Some(ceiling) = now {
        write(&path, "the memory ceiling", &ceiling.line());
    }
    let ceiling = now.or(kept).unwrap_or_default();
    if ceiling.share < WHOLE {
        log::info!(
            "the layers' textures may take {}% of the device's budget (lowered {} times; {} runs ended well since, of \
             the {} that raise it)",
            percent(ceiling.share),
            ceiling.lowered,
            ceiling.clean,
            ceiling.each
        );
    }
    SHARE.store(ceiling.share, Ordering::Relaxed);
    if !begun {
        with_run(|run| {
            run.dir = Some(dir.to_path_buf());
            run.note.started = now_ms();
        });
        change_run(|_| {});
    }
}

/// The ceiling of the record in `dir` lowered now, for this run and the starts after, as its GPU is
/// short of memory (`what`: how that showed); the new share. As it was where the layers don't hold
/// enough to be what was too much ([`much_of`]): then lowering it frees nothing.
fn lower_now(dir: Option<&Path>, what: &str) -> Option<u32> {
    let (layers, budget) = with_run(|run| (run.layers(), crate::layers::device_budget()));
    if !much_of(layers, budget, 0) {
        log::warn!(
            "{what}, the layers holding {} MB: not for them, they may take {}% of the device's budget as before",
            layers >> 20,
            percent(share())
        );
        return None;
    }
    let path = dir.map(|dir| dir.join(RECORD));
    let kept = path.as_deref().and_then(|path| read(path, Ceiling::parse)).unwrap_or_default();
    let (mut ceiling, _) = kept.of_this_build();
    ceiling.share = ceiling.share.min(share());
    let before = ceiling.share;
    ceiling.lower();
    log::warn!(
        "{what}: the layers' textures may take {}% of the device's budget from now on (was {}%)",
        percent(ceiling.share),
        percent(before)
    );
    if let Some(path) = path {
        write(&path, "the memory ceiling", &ceiling.line());
    }
    // (a test's own share, as its thread reads it)
    #[cfg(test)]
    TEST_SHARE.with(|s| s.set(Some(ceiling.share)));
    #[cfg(not(test))]
    SHARE.store(ceiling.share, Ordering::Relaxed);
    Some(ceiling.share)
}

/// The GPU refused memory in this run (a texture or buffer it had no room for): the ceiling is
/// lowered now, for the canvases made after, and in the record in `dir` for the starts after (see
/// [`lower_now`]). Once a run (`refused`: whether it was already).
fn gpu_refused_in(dir: Option<&Path>, refused: &AtomicBool) {
    if !refused.swap(true, Ordering::Relaxed) && lower_now(dir, "the GPU had no memory for what was asked").is_none() {
        refused.store(false, Ordering::Relaxed);
    }
}

/// The GPU refused memory (see [`gpu_refused_in`]): told by the GPU's checks.
pub(crate) fn gpu_refused() {
    gpu_refused_in(crate::device::record_folder().as_deref(), &REFUSED);
}

/// The app's GPU device was lost (its driver reset it, as a Mali's does when it can't find memory
/// for what it was given, #500): the ceiling is lowered by a quarter now, for the canvas the
/// artwork is reopened on and those after, and in the record in `dir` for the starts after (see
/// [`lower_now`]). Each loss lowers it again: reopened as it was, an artwork that had run the GPU
/// short only met the same shortage, device after device.
pub(crate) fn device_lost_in(dir: Option<&Path>) {
    lower_now(dir, "the GPU device was lost");
}

fn read<T>(path: &Path, parse: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    parse(&std::fs::read_to_string(path).ok()?)
}

fn write(path: &Path, what: &'static str, text: &str) {
    let written = crate::project::write_atomically(path, |tmp| {
        crate::storage::write(tmp, text).map_err(|e| crate::project::file_error(what, e)) // i18n: literal
    });
    if let Err(e) = written {
        log::warn!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget of a tablet of 5.9 GB (a quarter of it), bytes.
    const BUDGET: u64 = 5_900_000_000 / 4;
    const MB: u64 = 1 << 20;

    /// A run's end as Android tells it: `reason`, `importance`, `resident` MB.
    fn run(ended: i64, reason: i32, importance: i32, resident: u64) -> EndedRun {
        EndedRun { ended, reason, importance, resident: resident << 20, ..EndedRun::default() }
    }

    fn said(description: &str, run: EndedRun) -> EndedRun {
        EndedRun { description: description.to_owned(), ..run }
    }

    /// What a run that began at `started` noted, an artwork open whose layers held `layers` MB.
    fn held(started: i64, layers: u64) -> RunNote {
        RunNote { started, layers: layers * MB, budget: BUDGET, artwork: true, left: 0 }
    }

    /// An artwork whose layers were much of what the app held as the system, short of memory, ended it in
    /// front: 1 GB of 2.4.
    fn killed(ended: i64) -> (EndedRun, RunNote) {
        (run(ended, SHORT_OF_MEMORY, 100, 2415), held(ended - 1, 1000))
    }

    /// Ended well with an artwork open: the person ended it, the app updated, or the system ended it in
    /// the background.
    fn well(ended: i64) -> (EndedRun, RunNote) {
        (run(ended, [10, 16, 3][usize::try_from(ended).unwrap_or(0) % 3], 400, 300), held(ended - 1, 1000))
    }

    /// The ceiling after each of `runs`, a start apart, from `kept`.
    fn after(kept: Option<Ceiling>, runs: &[(EndedRun, RunNote)]) -> Option<Ceiling> {
        let mut ceiling = kept;
        for (run, note) in runs {
            ceiling = after_runs(ceiling, std::slice::from_ref(run), Some(note)).0.or(ceiling);
        }
        ceiling
    }

    /// #617, the log's own ends. The four in front in as many minutes (2026-12-14, as it opened an
    /// artwork of 28 layers 3240 × 4320, one of them on the GPU), each a quarter off before: the layers
    /// held 53 MB of the app's 648 to 910 (or of what isn't told), so they say nothing. Nor do the
    /// system's cleaning and its shortage in the background, which with an artwork open are runs ended
    /// well.
    #[test]
    fn a_tablet_ended_as_it_opened_an_artwork_with_one_layer_on_the_gpu_keeps_its_budget() {
        let ends = [
            run(1_797_285_343_918, SHORT_OF_MEMORY, 100, 0),
            run(1_797_285_366_879, SHORT_OF_MEMORY, 100, 910),
            run(1_797_285_410_563, SHORT_OF_MEMORY, 100, 0),
            run(1_797_285_582_881, SHORT_OF_MEMORY, 100, 648),
        ];
        for end in &ends {
            let note = held(end.ended - 12_000, 53);
            assert_eq!(says(end, &note), Says::Nothing, "{end:?}");
            let (kept, told) = after_runs(None, std::slice::from_ref(end), Some(&note));
            assert_eq!(kept, None, "no record begun");
            assert!(told.len() == 1 && told[0].contains("holding 53 MB") && told[0].contains("100%"), "{told:?}");
        }
        // what was counted before: four of them, 32 % of the budget
        let before = (0..ends.len()).fold(WHOLE, |share, _| (share * 3 / 4).max(LEAST));
        assert_eq!(percent(before), 32);
        let cleaned = [
            said("AL_Kill : over 3 sec", run(1_797_562_734_574, 13, 400, 0)),
            said("AL_Kill : over 1 slots", run(1_797_563_048_533, 13, 400, 0)),
            run(1_797_715_738_268, SHORT_OF_MEMORY, 400, 62),
        ];
        for end in &cleaned {
            let hours = RunNote { left: end.ended - 3_600_000, ..held(end.ended - 4_000_000, 1000) };
            assert_eq!(says(end, &hours), Says::Well, "{end:?}");
            // (a process the system only woke, no artwork opened in it)
            assert_eq!(says(end, &RunNote { artwork: false, layers: 0, ..hours }), Says::Nothing, "{end:?}");
        }
    }

    /// The other tablets' ends in front in the logs at hand, by what their artworks' layers held: much of
    /// it, or too little to have been it; and what ends a run right as it leaves the front.
    #[test]
    fn a_run_counts_against_the_layers_only_where_they_held_much_of_what_the_app_did() {
        // a Galaxy Tab S9 FE (6 GB) at 3508 MB, its artwork 7 layers 4096 × 1714; and "[OOM KILL] oom" with
        // one layer 2048 × 2048, what the app held not told
        assert_eq!(says(&run(2, SHORT_OF_MEMORY, 100, 3508), &held(1, 187)), Says::Nothing);
        assert_eq!(says(&said("[OOM KILL] oom", run(2, SHORT_OF_MEMORY, 100, 0)), &held(1, 16)), Says::Nothing);
        // the same tablet at 2415 MB, its 32 layers filling the budget
        for importance in [100, 125, 200, 325] {
            for reason in [SHORT_OF_MEMORY, TOO_MUCH] {
                let end = said("[OOM KILL] oom", run(2, reason, importance, 2415));
                assert_eq!(says(&end, &held(1, 1000)), Says::TooMuch);
                assert_eq!(
                    says(&run(2, reason, importance, 0), &held(1, 1000)),
                    Says::TooMuch,
                    "not told what it held"
                );
            }
        }
        // the app's own failing says nothing
        for reason in FAILED {
            assert_eq!(says(&run(2, reason, 100, 2415), &held(1, 1000)), Says::Nothing);
        }
        // within seconds of leaving the front it is ended for what it held there, unless a phone's cleaner
        // did it (the Xiaomi's "SwipeUpClean", told as short of memory); a minute later, it ended well
        let left = RunNote { left: 100_000, ..held(1, 1000) };
        let ended = |at: i64| run(at, SHORT_OF_MEMORY, 400, 1800);
        assert_eq!(says(&ended(104_000), &left), Says::TooMuch);
        assert_eq!(says(&ended(104_000), &RunNote { layers: 48 * MB, ..left }), Says::Nothing);
        assert_eq!(says(&said("SwipeUpClean", ended(104_000)), &left), Says::Well);
        assert_eq!(says(&ended(160_000), &left), Says::Well);
        // a run that left no note says nothing, nor one counted before; nor is a later run's end the note's
        let (end, note) = killed(50);
        assert_eq!(after_runs(None, std::slice::from_ref(&end), None), (None, Vec::new()));
        assert_eq!(after_runs(None, &[], Some(&note)), (None, Vec::new()));
        let seen = Ceiling { seen: 50, ..Ceiling::default() };
        assert_eq!(after_runs(Some(seen), std::slice::from_ref(&end), Some(&note)), (None, Vec::new()));
        let three = [well(48).0, run(49, 10, 400, 900), end];
        assert_eq!(after_runs(None, &three, Some(&held(49, 1000))).0, None, "the first to end after it began");
        assert_eq!(after_runs(None, &three, Some(&held(50, 1000))).0.unwrap().share, 768);
    }

    /// Lowered a quarter for each run whose layers held too much, to an eighth at the least; raised an
    /// eighth for each two that end well, back to the whole. Short again after a raise, the next raise
    /// waits for twice as many: on a tablet that runs short past 60 % of its budget, the runs ended in
    /// front among 60 that would be well otherwise are few, and ever further apart. Printed: which.
    #[test]
    fn the_ceiling_comes_down_for_runs_ended_for_the_layers_and_soon_back_up_after_runs_ending_well() {
        // (nothing learnt from runs that ended well)
        assert_eq!(after(None, &[well(1), well(2), well(3)]), None);
        let c = after(None, &[well(1), killed(5)]).unwrap();
        assert_eq!((c.share, c.lowered, c.clean, c.seen, c.each), (768, 1, 0, 5, EACH_FIRST));
        let (_, told) = after_runs(None, &[killed(5).0], Some(&killed(5).1));
        assert!(told[0].contains("1000 MB of the app's 2415 MB") && told[0].contains("75%"), "{told:?}");
        // again and again: down to an eighth of the budget, no further
        let mut c = c;
        let mut shares = vec![c.share];
        for at in 6..16 {
            c = after(Some(c), &[killed(at)]).unwrap();
            shares.push(c.share);
        }
        assert_eq!(&shares[..8], [768, 576, 432, 324, 243, 182, 136, 128]);
        assert!(shares.iter().all(|s| *s >= LEAST));
        // one evening's shortage, its runs after ending well: an eighth back each two
        let mut raised = Vec::new();
        for at in 20..34 {
            c = after(Some(c), &[well(at)]).unwrap();
            raised.push(c.share);
        }
        assert_eq!(raised, [128, 256, 256, 384, 384, 512, 512, 640, 640, 768, 768, 896, 896, 1024]);
        // a tablet that runs short whenever its ceiling is past 60 %
        let (mut c, mut short) = (Ceiling::default(), Vec::new());
        for at in 1..=60 {
            let end = if percent(c.share) > 60 { killed(at) } else { well(at) };
            if c.share != WHOLE || at == 1 {
                if end.0.importance == 100 {
                    short.push(at);
                }
                c = after(Some(c), &[end]).unwrap();
            }
        }
        println!("short past 60 %: runs {short:?} of 60 ended in front, then one in {} raises it", c.each);
        assert!(short.len() <= 6, "{short:?}");
        let apart: Vec<i64> = short[1..].windows(2).map(|w| w[1] - w[0]).collect();
        assert!(apart.windows(2).all(|w| w[1] > w[0]), "{apart:?}");
        // the record's line read back as written; a line it can't read is none
        assert_eq!(Ceiling::parse(&c.line()), Some(c));
        assert_eq!(Ceiling::parse("share 9999 of 1024, clean 1, lowered 2, seen 3").unwrap().share, WHOLE);
        assert_eq!(Ceiling::parse("share x"), None);
        assert_eq!(Ceiling::parse(""), None);
        let note = RunNote { left: 7, ..held(3, 61) };
        assert_eq!(RunNote::parse(&note.line()), Some(note));
        assert_eq!(RunNote::parse("started 5, layers -1, budget 2, artwork 1, left 0"), None);
        assert_eq!(RunNote::parse(""), None);
    }

    /// The devices an older build cut down, by their logs' records: each starts the first run after the
    /// update at three quarters of the budget at least, and is back at the whole after four runs that end
    /// well at the most (by fives before: 35 runs for #617's).
    #[test]
    fn a_device_cut_down_by_an_older_build_is_soon_back_at_its_whole_budget() {
        for (record, starts, told, runs) in [
            ("share 128 of 1024, clean 4, lowered 17, seen 1797715738268", 768, true, 4), // #617
            ("share 768 of 1024, clean 4, lowered 1, seen 1796519850399", 768, false, 4), // a Tab S9 FE
            ("share 896 of 1024, clean 2, lowered 1, seen 1797239059645", 896, false, 2), // a Xiaomi
        ] {
            let kept = Ceiling::parse(record).unwrap();
            let (now, said) = after_runs(Some(kept), &[], None);
            let mut now = now.unwrap();
            assert_eq!((now.share, now.lowered, now.seen), (starts, kept.lowered, kept.seen), "{record}");
            assert_eq!(said.len(), usize::from(told), "{said:?}");
            assert_eq!(after_runs(Some(now), &[], None), (None, Vec::new()), "once");
            let mut ended_well = 0;
            while now.share < WHOLE {
                ended_well += 1;
                now = after(Some(now), &[well(kept.seen + ended_well)]).unwrap();
            }
            assert_eq!(ended_well, runs, "{record}");
        }
    }

    /// A start reads what the run before noted as its artwork opened, with the run's end; nothing is learnt
    /// from one whose layers held little, and the share kept is this run's. The GPU refusing memory lowers
    /// it once a run, for this run and the starts after.
    #[test]
    fn what_a_runs_layers_held_is_noted_for_the_next_start() {
        let dir = std::env::temp_dir().join(format!("procraft-memory-ceiling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(Some(BUDGET)));
        let start = |runs: &[EndedRun]| {
            TEST_RUN.with(|run| *run.borrow_mut() = Run::new());
            update_in(&dir, runs);
            SHARE.load(Ordering::Relaxed)
        };
        let record = || std::fs::read_to_string(dir.join(RECORD)).ok();
        let noted = || RunNote::parse(&std::fs::read_to_string(dir.join(RUN)).unwrap()).unwrap();
        assert_eq!(start(&[]), WHOLE);
        assert!(noted().started > 0 && !noted().artwork && noted().budget == BUDGET);
        // an artwork being opened is noted before its layers go up, and as its frames look
        making(1000 * MB);
        assert_eq!((noted().layers, noted().artwork), (1000 * MB, true));
        layers_hold(1, 990 * MB);
        assert_eq!(noted().layers, 1000 * MB, "no more than a little less: not written again");
        layers_hold(2, 100 * MB);
        assert_eq!(noted().layers, 1090 * MB, "two canvases open");
        session_gone(2);
        // (the window made again, in the same run: its note stays)
        update_in(&dir, &[]);
        assert_eq!((noted().layers, noted().artwork), (990 * MB, true));
        // ended in front short of memory: the next start has three quarters of the budget
        let mut at = now_ms();
        let mut killed = || {
            at = now_ms().max(at + 1);
            run(at, SHORT_OF_MEMORY, 100, 2415)
        };
        assert_eq!(start(&[killed()]), 768);
        assert!(record().unwrap().starts_with("share 768 of 1024, clean 0, lowered 1, seen "), "{:?}", record());
        // its artwork left, then ended in front all the same: as it was
        making(1000 * MB);
        artwork_left();
        assert_eq!((noted().layers, noted().artwork), (0, true));
        assert_eq!(start(&[killed()]), 768);
        // ended as it opens one whose layers hold little: as it was; and much: lowered again
        making(53 * MB);
        assert_eq!(start(&[killed()]), 768);
        making(1000 * MB);
        front_left();
        assert!(noted().left >= noted().started);
        assert_eq!(start(&[killed()]), 576);
        // the GPU refusing memory, the layers holding little: not for them; holding much: once a run
        let refused = AtomicBool::new(false);
        TEST_SHARE.with(|s| s.set(Some(576)));
        making(53 * MB);
        gpu_refused_in(Some(&dir), &refused);
        assert_eq!(TEST_SHARE.with(std::cell::Cell::get), Some(576));
        making(800 * MB);
        gpu_refused_in(Some(&dir), &refused);
        gpu_refused_in(Some(&dir), &refused);
        assert_eq!(TEST_SHARE.with(std::cell::Cell::get), Some(432));
        assert!(record().unwrap().starts_with("share 432 of 1024, clean 0, lowered 3, seen "), "{:?}", record());
        // a budget under the ceiling: 3/4 of 1536 MB is 1152 MB
        TEST_SHARE.with(|s| s.set(Some(768)));
        assert_eq!(capped(1536 << 20), 1152 << 20);
        assert_eq!(capped(0), 0);
        TEST_SHARE.with(|s| s.set(None));
        SHARE.store(WHOLE, Ordering::Relaxed);
        crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Each device lost with much on it lowers the ceiling by a quarter, to an eighth of the budget at
    /// the least, for this run and in the record for the starts after; one lost with little on it (a
    /// driver's own failing) lowers nothing.
    #[test]
    fn each_device_lost_for_its_layers_lowers_the_ceiling_down_to_an_eighth() {
        let dir = std::env::temp_dir().join(format!("procraft-memory-ceiling-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(Some(BUDGET)));
        let lose = |dir: Option<&Path>| {
            device_lost_in(dir);
            TEST_SHARE.with(std::cell::Cell::get)
        };
        making(28 * MB);
        assert_eq!(lose(Some(&dir)), None);
        assert!(!dir.join(RECORD).exists(), "nothing learnt: no record");
        making(1000 * MB);
        let shares: Vec<Option<u32>> = (0..9).map(|_| lose(Some(&dir))).collect();
        assert_eq!(shares, [768, 576, 432, 324, 243, 182, 136, 128, 128].map(Some));
        assert!(
            std::fs::read_to_string(dir.join(RECORD))
                .unwrap()
                .starts_with("share 128 of 1024, clean 0, lowered 9, seen 0")
        );
        // without a record, from this run's share
        TEST_SHARE.with(|s| s.set(Some(512)));
        assert_eq!(lose(None), Some(384));
        TEST_SHARE.with(|s| s.set(None));
        crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A 40-layer artwork on a tablet whose budget held all its layers, opened after a run the
    /// system ended for its memory: the layers past the lowered ceiling are kept compressed off
    /// the GPU, the textures taking that much less, and every layer reads back as it was. Printed:
    /// the textures and layers kept compressed before and after. Bounds: the textures take at least
    /// a fifth less, within the lowered budget, and the pixels are the same.
    #[test]
    fn an_artwork_opened_under_a_lowered_ceiling_keeps_more_layers_off_the_gpu_and_the_same_pixels() {
        use procraft_engine::document::LayerId;
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let (w, h, count) = (256u32, 256u32, 40usize);
        let per = u64::from(w) * u64::from(h) * 4;
        let dir = std::env::temp_dir().join(format!("procraft-memory-ceiling-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_string_lossy().into_owned();
        // each layer a band of its own colour, so that each is told apart
        let picture = |k: usize| -> Vec<u8> {
            let mut px = vec![0u8; usize::try_from(per).unwrap()];
            let band = usize::try_from(h).unwrap() / count;
            for y in k * band..(k + 1) * band + 2 {
                for x in 0..usize::try_from(w).unwrap() {
                    let at = (y.min(255) * 256 + x) * 4;
                    px[at..at + 4].copy_from_slice(&[(k * 6) as u8, 255 - (k * 6) as u8, (x % 256) as u8, 255]);
                }
            }
            px
        };
        let s = crate::CanvasSession::new(w, h);
        s.use_gpu(gpu.clone());
        s.show_in(800, 800);
        let mut ids = vec![s.layers()[0].id];
        while ids.len() < count {
            ids.push(s.add_layer());
        }
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            for (k, id) in ids.iter().enumerate() {
                canvas.upload_layer(gpu, LayerId(*id), &picture(k)).unwrap();
            }
            canvas.render(gpu, &mut st.doc, None);
        }
        s.save(path.clone()).unwrap();
        // the device's budget: every layer and what the canvas holds besides, with a little room
        let budget = (count as u64 + crate::layers::CANVAS_LAYERS + 2) * per;
        let open = |share: Option<u32>| {
            let o = crate::CanvasSession::open(path.clone()).unwrap();
            crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(Some(budget)));
            TEST_SHARE.with(|s| s.set(share));
            o.use_gpu(gpu.clone());
            o.show_in(800, 800);
            crate::layers::TEST_RESIDENT_BUDGET.with(|b| b.set(None));
            TEST_SHARE.with(|s| s.set(None));
            let (textures, parked, layers) = {
                let mut guard = o.shared.lock();
                let st = &mut *guard;
                let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                canvas.render(gpu, &mut st.doc, None);
                let textures = canvas.texture_bytes();
                let parked = canvas.parked_layers();
                let layers: Vec<Vec<u8>> = ids.iter().map(|id| canvas.read_layer(gpu, LayerId(*id)).unwrap()).collect();
                (textures, parked, layers)
            };
            (textures, parked, layers)
        };
        let (before, parked_before, layers_before) = open(None);
        // the run before ended for its memory: a quarter lower
        let lowered = after(None, &[killed(1)]).unwrap();
        let (after, parked_after, layers_after) = open(Some(lowered.share));
        println!(
            "40 layers of 256×256: textures {} KB with {parked_before} kept compressed under the whole budget, {} KB \
             with {parked_after} under the lowered ceiling ({} KB)",
            before >> 10,
            after >> 10,
            capped_by(budget, lowered.share) >> 10
        );
        for (k, (a, b)) in layers_before.iter().zip(&layers_after).enumerate() {
            assert!(a == b, "layer {k} differs under the lowered ceiling");
            assert!(*a == picture(k), "layer {k} isn't as it was painted");
        }
        assert_eq!(parked_before, 0, "the whole budget holds every layer");
        assert!(parked_after > 0);
        assert!(after * 5 <= before * 4, "{after} against {before}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// [`capped`] with `share` in place of this run's.
    fn capped_by(budget: u64, share: u32) -> u64 {
        TEST_SHARE.with(|s| s.set(Some(share)));
        let capped = capped(budget);
        TEST_SHARE.with(|s| s.set(None));
        capped
    }
}
