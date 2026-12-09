//! The workspace lock-poison policy, in one place.
//!
//! A lock is poisoned when a thread panicked while holding its guard. Every
//! lock in these crates guards plain bookkeeping (maps, options, counters)
//! that outlives the panicking task, and the code that takes it often runs in
//! cleanup: drop glue, child reaping and cancellation. Turning a poisoned lock
//! into a second panic there would abort the unwind and strand the very
//! resources the cleanup exists to release.
//!
//! So the policy is **recover**: take the guard back with
//! [`PoisonError::into_inner`] and carry on. The original panic is already
//! reported by its own thread and task; poisoning adds no information a caller
//! can act on. A call site that can report a typed error to its caller, and
//! whose state the caller can observe, may still map poisoning to that error
//! instead of using these helpers.
//!
//! Nothing here recovers *invariants*: a section that can leave its state
//! half-updated on panic must keep that state valid at every await-free
//! step, as before.

use std::sync::{
    Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
    WaitTimeoutResult,
};
use std::time::Duration;

/// Locks a [`Mutex`] under the workspace poison policy.
pub trait MutexExt<T: ?Sized> {
    /// Acquires the lock, recovering the guard if a prior holder panicked.
    fn lock_unpoisoned(&self) -> MutexGuard<'_, T>;
}

impl<T: ?Sized> MutexExt<T> for Mutex<T> {
    fn lock_unpoisoned(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Locks an [`RwLock`] under the workspace poison policy.
pub trait RwLockExt<T: ?Sized> {
    /// Acquires shared access, recovering the guard if a prior holder
    /// panicked.
    fn read_unpoisoned(&self) -> RwLockReadGuard<'_, T>;

    /// Acquires exclusive access, recovering the guard if a prior holder
    /// panicked.
    fn write_unpoisoned(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T: ?Sized> RwLockExt<T> for RwLock<T> {
    fn read_unpoisoned(&self) -> RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_unpoisoned(&self) -> RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Waits on a [`Condvar`] under the workspace poison policy.
pub trait CondvarExt {
    /// Blocks until notified, recovering the guard if the lock was poisoned.
    fn wait_unpoisoned<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T>;

    /// Blocks until notified or `timeout` elapses, recovering the guard if
    /// the lock was poisoned.
    fn wait_timeout_unpoisoned<'a, T>(
        &self,
        guard: MutexGuard<'a, T>,
        timeout: Duration,
    ) -> (MutexGuard<'a, T>, WaitTimeoutResult);
}

impl CondvarExt for Condvar {
    fn wait_unpoisoned<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        self.wait(guard).unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_timeout_unpoisoned<'a, T>(
        &self,
        guard: MutexGuard<'a, T>,
        timeout: Duration,
    ) -> (MutexGuard<'a, T>, WaitTimeoutResult) {
        self.wait_timeout(guard, timeout)
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Condvar, Mutex, RwLock};
    use std::thread;
    use std::time::Duration;

    use super::{CondvarExt, MutexExt, RwLockExt};

    fn poisoned_mutex() -> Arc<Mutex<u32>> {
        let lock = Arc::new(Mutex::new(7));
        let worker = Arc::clone(&lock);
        let joined = thread::spawn(move || {
            let _guard = worker.lock_unpoisoned();
            panic!("poison the lock");
        })
        .join();
        assert!(joined.is_err());
        assert!(lock.is_poisoned());
        lock
    }

    #[test]
    fn a_poisoned_mutex_still_yields_its_state() {
        let lock = poisoned_mutex();
        *lock.lock_unpoisoned() += 1;
        assert_eq!(*lock.lock_unpoisoned(), 8);
    }

    #[test]
    fn a_condvar_wait_survives_a_poisoned_mutex() {
        let lock = poisoned_mutex();
        let condvar = Condvar::new();
        let guard = lock.lock_unpoisoned();
        let (guard, timeout) = condvar.wait_timeout_unpoisoned(guard, Duration::from_millis(1));
        assert!(timeout.timed_out());
        assert_eq!(*guard, 7);
    }

    #[test]
    fn a_poisoned_rwlock_still_yields_read_and_write_access() {
        let lock = Arc::new(RwLock::new(vec![1_u8]));
        let worker = Arc::clone(&lock);
        let joined = thread::spawn(move || {
            let _guard = worker.write_unpoisoned();
            panic!("poison the lock");
        })
        .join();
        assert!(joined.is_err());
        assert!(lock.is_poisoned());
        lock.write_unpoisoned().push(2);
        assert_eq!(*lock.read_unpoisoned(), vec![1, 2]);
    }
}
