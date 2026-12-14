//! Work done side by side on a few threads (encoding a file's layers, packing tiles), its results
//! in order. A thread that can't be made (out of memory, or of address space in a 32-bit build)
//! never fails the work: what it would have done is done by the others, or by the thread asking.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// How many threads work is spread over: one to a core, 8 at most (2 in a 32-bit build, whose
/// memory and address space each thread's stack takes from are small), and no more than
/// [`hold_threads_to`] says (nor, for work begun on a thread, [`within_threads`]).
pub fn cores() -> usize {
    let most = if cfg!(target_pointer_width = "32") { 2 } else { 8 };
    let held = HELD_TO.load(Ordering::Relaxed).max(1).min(HELD_HERE.with(std::cell::Cell::get));
    std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, most).min(held)
}

std::thread_local! {
    /// The most threads work begun on this thread is spread over (see [`within_threads`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static HELD_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

/// `f`, the work it begins on this thread done side by side on `threads` threads at the most:
/// work in the background, leaving the other cores to what is drawn meanwhile. However deep the
/// work shares itself out (each picture's rows within pictures drawn side by side), the threads
/// made for it take one of those each while they run, and work that finds none left is done on the
/// thread that has it; so never more run at once. What it works out is the same however many
/// threads share it.
pub fn within_threads<R>(threads: usize, f: impl FnOnce() -> R) -> R {
    let threads = threads.max(1);
    let pool = Pool::within(threads, POOL.with(|p| p.borrow().clone()));
    let _back = Back(HELD_HERE.with(|held| held.replace(threads)), POOL.with(|p| p.borrow_mut().replace(pool)));
    f()
}

/// Puts this thread's hold back as it was as the work within it ends, however it ends.
struct Back(usize, Option<Arc<Pool>>);

impl Drop for Back {
    fn drop(&mut self) {
        HELD_HERE.with(|held| held.set(self.0));
        POOL.with(|p| *p.borrow_mut() = self.1.take());
    }
}

/// The threads work within [`within_threads`] may still take, and those it is within (whose
/// threads it takes too); with the threads of it running now, and the most at once (see
/// [`counting_threads`]).
struct Pool {
    left: AtomicUsize,
    running: AtomicUsize,
    most: AtomicUsize,
    within: Option<Arc<Pool>>,
}

impl Pool {
    fn within(threads: usize, within: Option<Arc<Pool>>) -> Arc<Pool> {
        Arc::new(Pool {
            left: AtomicUsize::new(threads),
            running: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            within,
        })
    }

    /// This pool and those it is within.
    fn chain(&self) -> impl Iterator<Item = &Pool> {
        std::iter::successors(Some(self), |p| p.within.as_deref())
    }

    /// A thread taken from this pool and every one it is within; false, none taken, if one has
    /// none left.
    fn take(&self) -> bool {
        for (k, pool) in self.chain().enumerate() {
            if pool.left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_err() {
                // (those taken before it given back)
                for taken in self.chain().take(k) {
                    taken.left.fetch_add(1, Ordering::SeqCst);
                }
                return false;
            }
        }
        for pool in self.chain() {
            let now = pool.running.fetch_add(1, Ordering::SeqCst) + 1;
            pool.most.fetch_max(now, Ordering::SeqCst);
        }
        true
    }

    /// A thread taken ([`Pool::take`]) given back.
    fn give_back(&self) {
        for pool in self.chain() {
            pool.running.fetch_sub(1, Ordering::SeqCst);
            pool.left.fetch_add(1, Ordering::SeqCst);
        }
    }
}

std::thread_local! {
    /// The pool this thread's work takes its threads from (see [`within_threads`]): one made for
    /// work within it has it too.
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static POOL: std::cell::RefCell<Option<Arc<Pool>>> = const { std::cell::RefCell::new(None) };
}

/// `f`, and the most threads made here for its work that ran at once (for tests: see
/// [`within_threads`]).
#[doc(hidden)]
pub fn counting_threads<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let pool = Pool::within(usize::MAX, POOL.with(|p| p.borrow().clone()));
    let counted = Arc::clone(&pool);
    let back = Back(HELD_HERE.with(std::cell::Cell::get), POOL.with(|p| p.borrow_mut().replace(pool)));
    let out = f();
    drop(back);
    (out, counted.most.load(Ordering::SeqCst))
}

std::thread_local! {
    /// Whether this thread is doing a share of work shared out here (see [`in_worker`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static WORKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread is doing a share of [`side_by_side`]'s or [`each_part`]'s work (or is the
/// thread that asked, doing all of it where no thread could be made): work it would share out
/// again is better done on it, the cores being busy already (a tile packed side by side with the
/// others is packed on its thread).
pub fn in_worker() -> bool {
    WORKING.with(std::cell::Cell::get)
}

/// `f`, done on this thread as a share of work shared out (see [`in_worker`]).
fn working<R>(f: impl FnOnce() -> R) -> R {
    let before = WORKING.with(|w| w.replace(true));
    let out = f();
    WORKING.with(|w| w.set(before));
    out
}

/// The most threads work is spread over, whatever the cores (see [`hold_threads_to`]).
static HELD_TO: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Holds work done side by side to at most `threads` threads (on a device short of memory); 0 lets
/// it have one to a core again.
pub fn hold_threads_to(threads: usize) {
    HELD_TO.store(if threads == 0 { usize::MAX } else { threads }, Ordering::Relaxed);
}

/// How much memory work done side by side may hold at once (as many work together as fit): less
/// on a tablet than on a computer, and less again in a 32-bit build.
const BUDGET: usize = if cfg!(target_pointer_width = "32") {
    64 << 20
} else if cfg!(target_os = "android") {
    256 << 20
} else {
    1 << 30
};

/// The memory work done side by side may hold at once, if held to less than [`BUDGET`] (see
/// [`hold_memory_to`]); 0: not held.
static MEMORY_HELD_TO: AtomicUsize = AtomicUsize::new(0);

/// Holds the memory work done side by side may hold at once to `bytes`, at most the device's
/// budget (for a test, or a device short of memory); 0 lets it have the budget again.
pub fn hold_memory_to(bytes: usize) {
    MEMORY_HELD_TO.store(bytes, Ordering::Relaxed);
}

/// How much memory work done side by side may hold at once: the budget, or less (see
/// [`hold_memory_to`]).
fn budget() -> usize {
    match MEMORY_HELD_TO.load(Ordering::Relaxed) {
        0 => BUDGET,
        bytes => bytes.min(BUDGET),
    }
}

/// The memory held now by work in [`holding`], and the sign that some of it was let go.
static HELD: Mutex<usize> = Mutex::new(0);
static LET_GO: Condvar = Condvar::new();

std::thread_local! {
    /// Whether the work on this thread is within [`holding`]'s, whose memory it is counted in.
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static HOLDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f`, holding about `bytes` of memory while it runs (the pictures it decodes, say): it waits
/// until they fit in the budget beside what other work in here holds, so however many threads
/// share such work out, together they hold no more than fits. Work needing more than the budget
/// waits until nothing else holds any (and work always runs when nothing does). Asked again
/// within `f`, or within work `f` shares out ([`side_by_side`], [`each_part`], [`beside`]), it
/// doesn't wait: that work's memory is counted in `f`'s already.
pub fn holding<R>(bytes: usize, f: impl FnOnce() -> R) -> R {
    if bytes == 0 || HOLDING.with(std::cell::Cell::get) {
        return f();
    }
    let bytes = bytes.min(budget());
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    while *held > 0 && held.saturating_add(bytes) > budget() {
        held = LET_GO.wait(held).unwrap_or_else(PoisonError::into_inner);
    }
    *held = held.saturating_add(bytes);
    drop(held);
    /// Lets the memory go as `f` ends, however it ends.
    struct LetGo(usize);
    impl Drop for LetGo {
        fn drop(&mut self) {
            let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
            *held = held.saturating_sub(self.0);
            drop(held);
            LET_GO.notify_all();
        }
    }
    let _let_go = LetGo(bytes);
    held_here(true, f)
}

/// `f`, done on this thread as within [`holding`]'s work (`on`) or not, and after it as before.
fn held_here<R>(on: bool, f: impl FnOnce() -> R) -> R {
    /// Sets the thread back as it was as `f` ends, however it ends.
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            HOLDING.with(|h| h.set(self.0));
        }
    }
    let _back = Back(HOLDING.with(|h| h.replace(on)));
    f()
}

/// Whether threads are taken as never made (see [`threads_fail`]).
static NO_THREADS: AtomicBool = AtomicBool::new(false);

/// Makes every thread asked for here fail to be made, as on a device out of memory or of address
/// space, or lets them be made again: for tests, which check that work comes out the same done
/// without them (anything else running meanwhile only takes longer).
#[doc(hidden)]
pub fn threads_fail(on: bool) {
    NO_THREADS.store(on, Ordering::Relaxed);
}

/// Within a pool (see [`within_threads`]), the threads each of `workers` sharing work out may
/// share its own out over again: its part of those this thread may (one at least). So items side
/// by side each have some (a brush's two pictures each drawn on three threads of six), not the
/// first on all and the rest on one. Outside one, none: as it was.
fn share_of(workers: usize) -> Option<usize> {
    POOL.with(|p| p.borrow().is_some()).then(|| (cores() / workers.max(1)).max(1))
}

/// `f`, its work held to `threads` threads at the most (none: as it is held), on this thread.
fn shared_to<R>(threads: Option<usize>, f: impl FnOnce() -> R) -> R {
    let Some(threads) = threads else { return f() };
    /// Puts this thread's hold back as `f` ends, however it ends.
    struct Put(usize);
    impl Drop for Put {
        fn drop(&mut self) {
            HELD_HERE.with(|held| held.set(self.0));
        }
    }
    let _put = Put(HELD_HERE.with(|held| held.replace(threads)));
    f()
}

/// A thread of `scope`'s running `f`, if one can be made: within a pool (see [`within_threads`]),
/// only if it has one left, which the thread takes while it runs (and its own work after it).
fn try_spawn<'scope, F: FnOnce() + Send + 'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    f: F,
) -> Option<std::thread::ScopedJoinHandle<'scope, ()>> {
    if NO_THREADS.load(Ordering::Relaxed) {
        return None;
    }
    let pool = POOL.with(|p| p.borrow().clone());
    if pool.as_ref().is_some_and(|p| !p.take()) {
        return None;
    }
    /// Gives the pool's thread back as the thread ends, however it ends.
    struct GiveBack(Arc<Pool>);
    impl Drop for GiveBack {
        fn drop(&mut self) {
            self.0.give_back();
        }
    }
    let theirs = pool.clone();
    let spawned = std::thread::Builder::new().spawn_scoped(scope, move || {
        let _give_back = theirs.clone().map(GiveBack);
        POOL.with(|p| *p.borrow_mut() = theirs);
        f();
    });
    if spawned.is_err()
        && let Some(pool) = pool
    {
        pool.give_back();
    }
    spawned.ok()
}

/// Runs `f` on a thread of `scope`'s, or in this one where none can be made.
pub fn beside<'scope, F: FnOnce() + Send + 'scope>(scope: &'scope std::thread::Scope<'scope, '_>, f: F) {
    let job = Arc::new(Mutex::new(Some(f)));
    let theirs = Arc::clone(&job);
    let take = |job: &Mutex<Option<F>>| job.lock().unwrap_or_else(PoisonError::into_inner).take();
    // (within a hold, held there as here)
    let held = HOLDING.with(std::cell::Cell::get);
    let spawned = try_spawn(scope, move || {
        if let Some(f) = take(&theirs) {
            held_here(held, f);
        }
    });
    if spawned.is_none()
        && let Some(f) = take(&job)
    {
        f();
    }
}

/// `f` of each of `items`, worked out side by side on a few threads (each taking the next item
/// there is), in their order; none for one whose thread stopped.
pub fn side_by_side<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    side_by_side_within(items, 0, f)
}

/// [`side_by_side`] for work holding about `each` bytes an item while it is done: no more of them
/// at once than fit in the budget (one, at least).
pub fn side_by_side_within<T: Sync, R: Send>(items: &[T], each: usize, f: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    let fit = budget().checked_div(each).unwrap_or(usize::MAX).max(1);
    let workers = cores().min(items.len()).min(fit);
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
    // (within a hold, held as the asking thread's work is)
    let held = HOLDING.with(std::cell::Cell::get);
    // a worker takes the next item there is until none are left, then puts what it did in `done`
    let work = || {
        let mine = held_here(held, || {
            working(|| {
                let mut mine = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    mine.push((i, f(item)));
                }
                mine
            })
        });
        done.lock().unwrap_or_else(PoisonError::into_inner).extend(mine);
    };
    let share = share_of(workers);
    std::thread::scope(|scope| {
        let work = &work;
        let workers: Vec<_> = (0..workers).filter_map(|_| try_spawn(scope, move || shared_to(share, work))).collect();
        // where none could be made, this thread does it all
        if workers.is_empty() {
            work();
        }
        for w in workers {
            // (one that stopped leaves its items undone)
            let _ = w.join();
        }
    });
    let mut out: Vec<Option<R>> = std::iter::repeat_with(|| None).take(items.len()).collect();
    for (i, r) in done.into_inner().unwrap_or_else(PoisonError::into_inner) {
        if let Some(slot) = out.get_mut(i) {
            *slot = Some(r);
        }
    }
    out
}

/// `f` of each `part`-long piece of `items` (the last perhaps shorter), side by side on a few
/// threads (each taking the next piece there is); no threads for items of one piece or less.
pub fn each_part<T: Send>(items: &mut [T], part: usize, f: impl Fn(&mut [T]) + Sync) {
    let part = part.max(1);
    if items.len() <= part {
        f(items);
        return;
    }
    let workers = cores().min(items.len().div_ceil(part));
    let parts = Mutex::new(items.chunks_mut(part));
    // (within a hold, held as the asking thread's work is)
    let held = HOLDING.with(std::cell::Cell::get);
    let work = || {
        held_here(held, || {
            working(|| {
                while let Some(piece) = parts.lock().ok().and_then(|mut p| p.next()) {
                    f(piece);
                }
            });
        });
    };
    let share = share_of(workers);
    std::thread::scope(|scope| {
        let work = &work;
        let spawned = (0..workers).filter_map(|_| try_spawn(scope, move || shared_to(share, work))).count();
        if spawned == 0 {
            work();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by a test that holds every thread's work to fewer threads, and by one that counts on
    /// them not being held: one at a time (the tests here run side by side).
    static THREADS_HELD: Mutex<()> = Mutex::new(());

    /// Work begun within a few threads is spread over no more, on that thread only, and after it as
    /// before.
    #[test]
    fn work_held_to_a_few_threads_is_spread_over_no_more() {
        let _held = THREADS_HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let all = cores();
        assert_eq!(within_threads(1, cores), 1);
        assert_eq!(within_threads(2, cores), all.min(2));
        assert_eq!(within_threads(0, cores), 1);
        // another thread is not held
        assert_eq!(within_threads(1, || std::thread::spawn(cores).join().unwrap()), all);
        assert_eq!(cores(), all);
    }

    /// Work within a few threads that shares itself out again (each item's rows side by side
    /// within the items side by side) runs on no more at once, however deep it goes, and comes
    /// out the same; work within that within fewer still, on fewer. Must fail with the threads
    /// made for each share of it held only at its first (16 to 64 at once here).
    #[test]
    fn work_within_a_few_threads_runs_on_no_more_however_deep() {
        let items: Vec<u64> = (0..16).collect();
        let deep = |v: &u64| -> u64 {
            let mut rows = vec![*v; 64];
            each_part(&mut rows, 4, |piece| {
                std::thread::sleep(std::time::Duration::from_millis(1));
                piece.iter_mut().for_each(|r| *r += 1);
            });
            rows.iter().sum()
        };
        let whole: Vec<Option<u64>> = items.iter().map(|v| Some(deep(v))).collect();
        for threads in [1, 2, 3, 6] {
            let (out, most) = counting_threads(|| within_threads(threads, || side_by_side(&items, deep)));
            assert_eq!(out, whole, "within {threads}");
            assert!(most <= threads, "{most} threads at once within {threads}");
            if threads > 1 && cores() >= threads {
                assert!(most >= 2, "within {threads}: {most} at once");
            }
            // within it, fewer still
            let (_, inner) =
                counting_threads(|| within_threads(threads, || within_threads(1, || side_by_side(&items, deep))));
            assert!(inner <= 1, "{inner} within 1 within {threads}");
        }
        // not within any: as it was
        let (out, _) = counting_threads(|| side_by_side(&items, deep));
        assert_eq!(out, whole);
        // two items within six threads: each shares its own out over its part (three), not one
        // over all that is left and the other over none
        if cores() >= 6 {
            let shares = Mutex::new(Vec::new());
            within_threads(6, || {
                side_by_side(&[0u8, 1], |_| shares.lock().unwrap_or_else(PoisonError::into_inner).push(cores()))
            });
            assert_eq!(shares.into_inner().unwrap_or_else(PoisonError::into_inner), [3, 3]);
        }
    }

    #[test]
    fn results_come_back_in_order() {
        let items: Vec<u32> = (0..1000).collect();
        let out = side_by_side(&items, |v| v * 2);
        assert!(out.iter().enumerate().all(|(i, r)| *r == Some(i as u32 * 2)));
        assert!(side_by_side(&[] as &[u32], |v| *v).is_empty());
        // work too big for two at once still comes back whole, in order
        let out = side_by_side_within(&items, budget() / 2 + 1, |v| v + 1);
        assert!(out.iter().enumerate().all(|(i, r)| *r == Some(i as u32 + 1)));
    }

    /// Work shared out knows it is (so it isn't shared out again), and the thread that asked knows
    /// it isn't once it is done, even where it did all the work itself.
    #[test]
    fn shared_out_work_knows_it_is() {
        assert!(!in_worker());
        let items: Vec<u32> = (0..50).collect();
        assert!(side_by_side(&items, |_| in_worker()).iter().all(|w| *w == Some(true)));
        let mut parts = vec![false; 50];
        each_part(&mut parts, 3, |piece| piece.iter_mut().for_each(|w| *w = in_worker()));
        assert!(parts.iter().all(|w| *w));
        threads_fail(true);
        let alone = side_by_side(&items, |_| in_worker());
        threads_fail(false);
        assert!(alone.iter().all(|w| *w == Some(true)));
        assert!(!in_worker());
    }

    #[test]
    fn each_part_is_done_once() {
        for (len, part) in [(1000, 7), (1000, 1000), (5, 0), (0, 3)] {
            let mut items: Vec<u32> = (0..len).collect();
            each_part(&mut items, part, |piece| piece.iter_mut().for_each(|v| *v = *v * 3 + 1));
            assert!(items.iter().enumerate().all(|(i, v)| *v == i as u32 * 3 + 1), "{len} {part}");
        }
    }

    /// Work done where no thread can be made (a device out of memory or address space) comes out
    /// whole and the same, done by the thread asking; and held to fewer threads, likewise.
    #[test]
    fn work_goes_on_where_no_thread_can_be_made() {
        let _held = THREADS_HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let items: Vec<u32> = (0..500).collect();
        let whole = side_by_side(&items, |v| v * 5);
        let mut parts: Vec<u32> = (0..500).collect();
        each_part(&mut parts, 9, |piece| piece.iter_mut().for_each(|v| *v += 2));
        let mut beside_done = vec![0u32; 4];
        threads_fail(true);
        assert_eq!(side_by_side(&items, |v| v * 5), whole);
        let mut alone: Vec<u32> = (0..500).collect();
        each_part(&mut alone, 9, |piece| piece.iter_mut().for_each(|v| *v += 2));
        std::thread::scope(|s| {
            for (k, slot) in beside_done.iter_mut().enumerate() {
                beside(s, move || *slot = k as u32 + 1);
            }
        });
        threads_fail(false);
        assert_eq!(alone, parts);
        assert_eq!(beside_done, [1, 2, 3, 4]);
        hold_threads_to(1);
        assert_eq!(cores(), 1);
        assert_eq!(side_by_side(&items, |v| v * 5), whole);
        hold_threads_to(0);
        assert!(cores() >= 1);
    }

    /// Work holding memory runs side by side only as much of it as fits in the budget at once:
    /// a third of it two at a time, more than it one at a time. Asked again within such work, or
    /// within work it shares out, it doesn't wait (which would wait for itself for ever).
    #[test]
    fn work_holding_memory_runs_only_as_much_at_once_as_fits() {
        // (the budget as it is: what other tests here hold it to is let be)
        let budget = BUDGET;
        let items: Vec<u32> = (0..24).collect();
        for (bytes, most) in [(budget / 3 + 1, 2), (budget * 2, 1)] {
            let now = AtomicUsize::new(0);
            let most_at_once = AtomicUsize::new(0);
            let out = side_by_side(&items, |v| {
                holding(bytes, || {
                    let at_once = now.fetch_add(1, Ordering::SeqCst) + 1;
                    most_at_once.fetch_max(at_once, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    now.fetch_sub(1, Ordering::SeqCst);
                    v * 3
                })
            });
            assert!(out.iter().enumerate().all(|(i, r)| *r == Some(i as u32 * 3)));
            let seen = most_at_once.load(Ordering::SeqCst);
            assert!((1..=most).contains(&seen), "{seen} at once, holding {bytes} of {budget}");
        }
        // within a hold: again, and in work shared out from it, at once
        let nested = holding(budget, || {
            let again = holding(budget, || 1);
            let shared: u32 = side_by_side(&items, |v| holding(budget, || *v)).into_iter().flatten().sum();
            let mut parts = vec![0u32; 10];
            each_part(&mut parts, 2, |piece| piece.iter_mut().for_each(|v| *v = holding(budget, || 1)));
            again + shared + parts.iter().sum::<u32>()
        });
        assert_eq!(nested, 1 + (0..24).sum::<u32>() + 10);
        assert!(!HOLDING.with(std::cell::Cell::get));
        assert_eq!(*HELD.lock().unwrap_or_else(PoisonError::into_inner), 0);
    }
}
