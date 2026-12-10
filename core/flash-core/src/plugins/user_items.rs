//! Shared helpers for user-created item plugins (quicklinks and snippets): name validation,
//! canonical id parsing, id floor computation above config references, and serialized id counters.

use std::sync::{Mutex, MutexGuard};

use crate::error::Error;

/// Longest user-item name in UTF-8 bytes, after trimming: fits one title line comfortably.
pub(crate) const MAX_NAME_BYTES: usize = 256;

/// Returns the trimmed name or `InvalidArgument { what }` when empty, over `MAX_NAME_BYTES`, or
/// containing control characters.
pub(crate) fn check_name<'a>(name: &'a str, what: &'static str) -> Result<&'a str, Error> {
    let name = name.trim();
    if name.is_empty() || name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(Error::InvalidArgument { what });
    }
    Ok(name)
}

/// Ids in item keys are plain decimals, so `"07"` or `"+7"` name nothing.
pub(crate) fn parse_id(stable_id: &str) -> Option<i64> {
    let canonical = stable_id.bytes().all(|b| b.is_ascii_digit())
        && !(stable_id.len() > 1 && stable_id.starts_with('0'));
    if canonical {
        stable_id.parse().ok()
    } else {
        None
    }
}

/// Returns `id + 1`, or `InvalidArgument { what }` on `i64::MAX` overflow.
pub(crate) fn next_after(id: i64, what: &'static str) -> Result<i64, Error> {
    id.checked_add(1).ok_or(Error::InvalidArgument { what })
}

/// Computes the lowest safe id above every `<prefix><id>` key in `named` (at least 1).
///
/// A database moved aside or deleted restarts its own count at 1, while `config.toml` survives it;
/// staying above every id config still names prevents a new item from silently inheriting an old
/// alias, hotkey, pin or fallback slot.
pub(crate) fn id_floor<'k>(
    named: impl IntoIterator<Item = &'k str>,
    prefix: &str,
    what: &'static str,
) -> Result<i64, Error> {
    match named
        .into_iter()
        .filter_map(|key| key.strip_prefix(prefix).and_then(parse_id))
        .max()
    {
        Some(top) => next_after(top, what),
        None => Ok(1),
    }
}

/// Monotonic id counter and write lock for a user-item plugin.
pub(crate) struct IdCounter(Mutex<i64>);

impl IdCounter {
    pub(crate) fn new() -> IdCounter {
        IdCounter(Mutex::new(1))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, i64> {
        crate::sync::lock(&self.0)
    }

    pub(crate) fn store_loaded(&self, next_id: i64) {
        let mut guard = self.lock();
        *guard = (*guard).max(next_id).max(1);
    }

    #[cfg(test)]
    pub(crate) fn peek(&self) -> i64 {
        *self.lock()
    }

    #[cfg(test)]
    pub(crate) fn while_locked(&self, f: impl FnOnce()) {
        let _held = self.lock();
        f();
    }
}

#[cfg(test)]
mod tests {
    use super::id_floor;
    use crate::error::Error;

    #[test]
    fn id_floor_handles_empty_top_and_overflow() {
        assert_eq!(
            id_floor([], "quicklinks:", "no quicklink id left").unwrap(),
            1
        );
        assert_eq!(
            id_floor(
                [
                    "apps:Safari",
                    "quicklinks:3",
                    "quicklinks:9",
                    "quicklinks:07"
                ],
                "quicklinks:",
                "no quicklink id left",
            )
            .unwrap(),
            10
        );
        let max_key = format!("quicklinks:{}", i64::MAX);
        assert!(matches!(
            id_floor([max_key.as_str()], "quicklinks:", "no quicklink id left"),
            Err(Error::InvalidArgument {
                what: "no quicklink id left"
            })
        ));
    }
}
