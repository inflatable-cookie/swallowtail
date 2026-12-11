//! Bounded exclusive advisory file-lock acquisition.
//!
//! A process spawn on another thread inherits a lock descriptor across fork.
//! Until that child execs or exits, the owner's close does not release the
//! open file description, so an immediate re-lock can observe a holder that
//! is already gone. Fork copies page tables proportional to the process
//! image, so a large test binary under parallel load can keep a spawn child
//! pre-exec for milliseconds: long enough for a single-shot `try_lock` to
//! report a phantom holder.

use std::fs::{File, TryLockError};
use std::io;
use std::time::{Duration, Instant};

/// How long [`acquire_exclusive`] waits out a transient holder before
/// reporting contention. Covers fork-to-exec scheduling tails on loaded
/// machines; a holder that outlives the budget is genuinely live.
pub(crate) const EXCLUSIVE_LOCK_BUDGET: Duration = Duration::from_millis(500);

/// Acquires `lock` exclusively, absorbing transient holders.
///
/// Waits on the condition itself (the lock becomes free) with a bounded yield
/// between attempts, never a fixed sleep, so the uncontended path stays one
/// syscall. A holder that outlives `budget` surfaces as
/// [`io::ErrorKind::WouldBlock`]; other lock errors surface unchanged.
pub(crate) fn acquire_exclusive(lock: &File, budget: Duration) -> io::Result<()> {
    match lock.try_lock() {
        Ok(()) => return Ok(()),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(error)) => return Err(error),
    }
    let deadline = Instant::now() + budget;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::yield_now();
            }
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "exclusive file lock is held",
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}
