//! One RAM-only text input per core for the text scope and its fallback rows.
//!
//! Never written to disk, never logged, and cleared as soon as the text scope closes or the panel
//! hides so idle RAM stays unchanged.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::abi::{
    MAX_QUERY_BYTES, TEXT_INPUT_FLAG_NOT_EDITABLE, TEXT_INPUT_FLAG_TURKISH, TextSource,
};
use crate::sync::lock;

/// Who owns the currently held text input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputTarget {
    /// Built-in Selected Text scope (`Scope::Text`) and its fallback rows.
    TextScope,
    /// One external plugin identified by its plugin id.
    Plugin(String),
}

/// One snapshot of the held text input, cheap to clone across threads via its `Arc<str>`.
#[derive(Clone)]
pub struct TextInput {
    /// Who owns this input; never shared across targets.
    pub target: TextInputTarget,
    /// The input text, copied once on `set`.
    pub text: Arc<str>,
    /// Where the input came from.
    pub source: TextSource,
    /// Bitmask of `TEXT_INPUT_FLAG_*` bits.
    pub flags: u32,
    /// Monotonic generation bumped on every `set` and `clear`.
    pub generation: u64,
}

impl TextInput {
    /// Whether the user's preferred languages include Turkish or Azerbaijani.
    #[must_use]
    pub fn is_turkish(&self) -> bool {
        self.flags & TEXT_INPUT_FLAG_TURKISH != 0
    }

    /// Whether the source element cannot take a paste.
    #[must_use]
    pub fn is_not_editable(&self) -> bool {
        self.flags & TEXT_INPUT_FLAG_NOT_EDITABLE != 0
    }

    /// The trimmed input when it is non-empty and fits the query-length cap for fallback rows.
    #[must_use]
    pub fn fallback_arg(&self) -> Option<&str> {
        let trimmed = self.text.trim();
        (!trimmed.is_empty() && trimmed.len() <= MAX_QUERY_BYTES).then_some(trimmed)
    }
}

/// Holds at most one [`TextInput`] per core, shared between the core, the text plugin and the
/// fallbacks plugin.
#[derive(Default)]
pub struct TextInputHolder {
    inner: Mutex<Option<TextInput>>,
    generation: AtomicU64,
}

impl TextInputHolder {
    /// Creates an empty holder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the held input for the text scope, copying `text` once into a single `Arc<str>`,
    /// and returns `(generation, previous_plugin_id)`.
    pub fn set(&self, text: &str, source: TextSource, flags: u32) -> (u64, Option<String>) {
        self.set_target(TextInputTarget::TextScope, Arc::from(text), source, flags)
    }

    /// Replaces the held input for the text scope from an already-owned `String` and returns
    /// `(generation, previous_plugin_id)`.
    pub fn set_owned(&self, text: String, source: TextSource, flags: u32) -> (u64, Option<String>) {
        self.set_target(TextInputTarget::TextScope, Arc::from(text), source, flags)
    }

    /// Replaces the held input for one external plugin and returns
    /// `(generation, previous_plugin_id)`.
    pub fn set_for_plugin(
        &self,
        plugin: &str,
        text: &str,
        source: TextSource,
        flags: u32,
    ) -> (u64, Option<String>) {
        self.set_target(
            TextInputTarget::Plugin(plugin.to_owned()),
            Arc::from(text),
            source,
            flags,
        )
    }

    /// Replaces the held input for one external plugin from an already-owned `String` and returns
    /// `(generation, previous_plugin_id)`.
    pub fn set_owned_for_plugin(
        &self,
        plugin: &str,
        text: String,
        source: TextSource,
        flags: u32,
    ) -> (u64, Option<String>) {
        self.set_target(
            TextInputTarget::Plugin(plugin.to_owned()),
            Arc::from(text),
            source,
            flags,
        )
    }

    fn set_target(
        &self,
        target: TextInputTarget,
        text: Arc<str>,
        source: TextSource,
        flags: u32,
    ) -> (u64, Option<String>) {
        let mut guard = lock(&self.inner);
        let prev_plugin = match guard.as_ref().map(|i| &i.target) {
            Some(TextInputTarget::Plugin(id)) => Some(id.clone()),
            _ => None,
        };
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        *guard = Some(TextInput {
            target,
            text,
            source,
            flags,
            generation,
        });
        (generation, prev_plugin)
    }

    /// Drops the held input immediately and bumps the generation; returns `(generation, prev_plugin)`.
    pub fn clear(&self) -> (u64, Option<String>) {
        let mut guard = lock(&self.inner);
        let prev_plugin = match guard.take().map(|i| i.target) {
            Some(TextInputTarget::Plugin(id)) => Some(id),
            _ => None,
        };
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        (generation, prev_plugin)
    }

    /// Clones a handle to the current input only when its target is `TextScope`.
    #[must_use]
    pub fn snapshot(&self) -> Option<TextInput> {
        lock(&self.inner)
            .as_ref()
            .filter(|i| i.target == TextInputTarget::TextScope)
            .cloned()
    }

    /// Clones a handle to the current input only when its target is `plugin`.
    #[must_use]
    pub fn snapshot_for_plugin(&self, plugin: &str) -> Option<TextInput> {
        lock(&self.inner)
            .as_ref()
            .filter(|i| matches!(&i.target, TextInputTarget::Plugin(id) if id == plugin))
            .cloned()
    }

    /// Whether an input is currently held for the text scope.
    #[must_use]
    pub fn has_input(&self) -> bool {
        lock(&self.inner)
            .as_ref()
            .is_some_and(|i| i.target == TextInputTarget::TextScope)
    }

    /// Whether a text-scope input is held whose trimmed form qualifies for fallback rows.
    #[must_use]
    pub fn has_fallback_arg(&self) -> bool {
        lock(&self.inner)
            .as_ref()
            .filter(|i| i.target == TextInputTarget::TextScope)
            .and_then(TextInput::fallback_arg)
            .is_some()
    }

    /// The current generation number.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}
