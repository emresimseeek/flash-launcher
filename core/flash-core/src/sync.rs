//! Shared synchronization helpers for `flash-core`.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks `mutex`, recovering the inner data if another thread panicked while holding it.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::lock;

    #[test]
    fn lock_recovers_data_after_poison() {
        let mutex = Mutex::new(41_u32);
        let _ = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let mut guard = lock(&mutex);
                    *guard = 42;
                    panic!("intentional poison");
                })
                .join()
        });
        assert!(mutex.is_poisoned());
        assert_eq!(*lock(&mutex), 42);
    }
}
