// Sunset's side of the chunk workers, added to horizon-threads as
// `horizon_threads::sunset_pool`.
//
// The window says once a frame how many workers may mesh (`set_cap`; 0: all). A worker
// passes `gate` before it meshes a section; one at or above the cap waits there, but
// never longer than `MAX_HOLD`: it already holds its job, so no section may wait forever.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static CAP: AtomicUsize = AtomicUsize::new(0);
static WAITING: AtomicUsize = AtomicUsize::new(0);
const RECHECK: Duration = Duration::from_millis(4);
pub const MAX_HOLD: Duration = Duration::from_millis(50);
/// The name the game gives its workers (`streaming.rs`).
const WORKER_PREFIX: &str = "horizon-worker-";

pub fn set_cap(cap: usize) {
    CAP.store(cap, Ordering::Relaxed);
}

pub fn cap() -> usize {
    CAP.load(Ordering::Relaxed)
}

pub fn waiting() -> usize {
    WAITING.load(Ordering::Relaxed)
}

/// The index of a pool worker's thread name.
fn worker_index(name: Option<&str>) -> Option<usize> {
    name?.strip_prefix(WORKER_PREFIX)?.parse().ok()
}

pub fn may_run(index: usize, cap: usize) -> bool {
    cap == 0 || index < cap
}

/// Called by a worker before it meshes. No allocation, no lock.
pub fn gate() {
    let Some(index) = worker_index(std::thread::current().name()) else {
        return;
    };
    if may_run(index, cap()) {
        return;
    }
    let start = Instant::now();
    WAITING.fetch_add(1, Ordering::Relaxed);
    while !may_run(index, cap()) && start.elapsed() < MAX_HOLD {
        std::thread::sleep(RECHECK);
    }
    WAITING.fetch_sub(1, Ordering::Relaxed);
}

#[cfg(windows)]
fn set_priority(priority: i32) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    // SAFETY: GetCurrentThread's pseudo handle needs no closing.
    unsafe { SetThreadPriority(GetCurrentThread(), priority) != 0 }
}

/// Windows: a helper thread goes below normal priority.
#[cfg(windows)]
pub fn lower_current() -> bool {
    use windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL;
    set_priority(THREAD_PRIORITY_BELOW_NORMAL)
}

/// Windows: the render thread goes above normal priority.
#[cfg(windows)]
pub fn raise_current() -> bool {
    use windows_sys::Win32::System::Threading::THREAD_PRIORITY_ABOVE_NORMAL;
    set_priority(THREAD_PRIORITY_ABOVE_NORMAL)
}

#[cfg(not(windows))]
pub fn lower_current() -> bool {
    false
}

#[cfg(not(windows))]
pub fn raise_current() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pool_workers_above_the_cap_wait_and_not_forever() {
        assert_eq!(worker_index(Some("horizon-worker-3")), Some(3));
        assert_eq!(worker_index(Some("Render thread")), None);
        assert!(may_run(5, 0) && may_run(0, 1) && !may_run(1, 1));
        set_cap(1);
        let held = std::thread::Builder::new()
            .name("horizon-worker-1".into())
            .spawn(|| {
                let start = Instant::now();
                gate();
                start.elapsed()
            })
            .unwrap()
            .join()
            .unwrap();
        set_cap(0);
        assert!(held >= MAX_HOLD && held < MAX_HOLD * 10);
        assert_eq!(waiting(), 0);
    }
}
