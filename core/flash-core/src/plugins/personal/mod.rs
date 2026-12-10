//! Personal Apple data plugins kept only while their scope shows.

pub mod app_notes;
#[cfg(test)]
mod app_notes_tests;
pub mod contacts;
#[cfg(test)]
mod contacts_tests;
pub mod day_words;
pub mod links;
pub mod reminders;
#[cfg(test)]
mod reminders_tests;

/// Maximum ASCII byte length of a per-show personal item token (`32`).
pub(crate) const MAX_PERSONAL_TOKEN_BYTES: usize = 32;

/// Returns true when `token` is `1..=32` ASCII bytes of `[a-z0-9.]`.
pub(crate) fn is_personal_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= MAX_PERSONAL_TOKEN_BYTES
        && token
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
}
