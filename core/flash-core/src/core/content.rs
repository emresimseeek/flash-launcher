//! User content and ranking mutations on `Core`: quicklinks, snippets, clipboard and learned data.

use tracing::warn;

use super::{Core, named_item_keys};
use crate::error::Error;
use crate::notice::Notice;
use crate::plugin::PluginEvent;
use crate::plugins::calc_history::CalcHistoryPlugin;
use crate::plugins::clipboard::{Clip, ClipClear, ClipItem, ClipboardPlugin};
use crate::plugins::quicklinks::{Quicklink, QuicklinksPlugin};
use crate::plugins::snippets::{
    RenderedSnippet, Snippet, SnippetRenderRequest, SnippetsPlugin, template,
};
use crate::plugins::windows::{
    WindowCommandEntry, WindowCommandSpec, WindowLayout, WindowLayoutDraft, WindowPlaceRequest,
    WindowPlacement, WindowsPlugin,
};

impl Core {
    pub(super) fn quicklinks_plugin(&self) -> Result<&QuicklinksPlugin, Error> {
        self.builtin(self.quicklinks.as_ref(), "quicklinks")
    }

    /// Adds a quicklink and returns its id once the row is committed. Invalid input is
    /// [`Error::InvalidArgument`]; a failed write changes nothing and hands out no id.
    pub fn quicklink_add(&self, name: &str, url_template: &str) -> Result<i64, Error> {
        // Lock order: the quicklinks write lock, then the writer. The shortcuts
        // snapshot is lock-free, so reading it adds no lock to that order.
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let id = self
            .quicklinks_plugin()?
            .add(name, url_template, named, |ops| {
                self.commit_quicklink_ops(ops, None)
            })?;
        self.search.mark_stale();
        // Quicklinks learn, so an alias may already name the new id.
        self.dangling.recount();
        Ok(id)
    }

    /// Renames or retargets quicklink `id`; unknown ids are [`Error::NotFound`].
    pub fn quicklink_update(&self, id: i64, name: &str, url_template: &str) -> Result<(), Error> {
        let sid = self.quicklinks_plugin()?.sync_id_of(id);
        self.quicklinks_plugin()?
            .update(id, name, url_template, |ops| {
                self.commit_quicklink_ops(ops, sid)
            })?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes quicklink `id`, then its aliases and hotkey in config.toml; its id is never reused.
    /// The removal is what the user asked for, so a config step that fails (a broken file, an I/O
    /// error) still returns Ok: it is posted as an error notice, and the leftover entries show in
    /// [`Core::dangling_shortcuts`].
    pub fn quicklink_remove(&self, id: i64) -> Result<(), Error> {
        let sid = self.quicklinks_plugin()?.sync_id_of(id);
        self.quicklinks_plugin()?
            .remove(id, |ops| self.commit_quicklink_ops(ops, sid))?;
        self.after_content_removed("quicklinks", id);
        Ok(())
    }

    /// Every quicklink in id order.
    pub fn quicklinks(&self) -> Result<Vec<Quicklink>, Error> {
        Ok(self.quicklinks_plugin()?.list())
    }

    fn after_content_removed(&self, plugin: &'static str, id: i64) {
        self.search.mark_stale();
        self.remove_item_shortcuts(plugin, id);
        // After the clean-up, so the remover never stores a pair that counts the removed id's own
        // shortcuts; a trigger on another thread inside that window can, and this recount
        // replaces it.
        self.dangling.recount();
    }

    // After a removed user-content item, its aliases and
    // hotkey leave config.toml in one edit. A failed edit is a notice and a warn with the plugin
    // name and the error kind only, never the item key.
    fn remove_item_shortcuts(&self, plugin: &'static str, id: i64) {
        let item_key = format!("{plugin}:{id}");
        if let Err(err) = self.settings.remove_item_shortcuts(&item_key) {
            warn!(target: "flash::core", core_id = self.id, plugin, kind = ?err.kind(), "a removed item's shortcuts stay in config.toml");
            self.search.post(Notice::Error(err));
        }
    }

    pub(super) fn snippets_plugin(&self) -> Result<&SnippetsPlugin, Error> {
        self.builtin(self.snippets.as_ref(), "snippets")
    }

    /// Adds a snippet and returns its id once the row is committed, like a quicklink. Invalid
    /// input and a keyword that conflicts with another snippet's are
    /// [`Error::InvalidArgument`]; a failed write changes nothing and hands out no id.
    pub fn snippet_add(&self, name: &str, keyword: &str, text: &str) -> Result<i64, Error> {
        // Lock order: the snippets write lock, then the writer. The shortcuts snapshot is
        // lock-free, so reading it adds no lock to that order.
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let id = self
            .snippets_plugin()?
            .add(name, keyword, text, named, |ops| {
                self.commit_snippet_ops(ops, None)
            })?;
        self.search.mark_stale();
        self.dangling.recount();
        Ok(id)
    }

    /// Replaces snippet `id`'s name, keyword and text; unknown ids are [`Error::NotFound`]. The
    /// keyword conflict check runs only when the keyword changes.
    pub fn snippet_update(
        &self,
        id: i64,
        name: &str,
        keyword: &str,
        text: &str,
    ) -> Result<(), Error> {
        let sid = self.snippets_plugin()?.sync_id_of(id);
        self.snippets_plugin()?
            .update(id, name, keyword, text, |ops| {
                self.commit_snippet_ops(ops, sid)
            })?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes snippet `id`, then its aliases and hotkey in config.toml, like
    /// [`Core::quicklink_remove`]; its id is never reused.
    pub fn snippet_remove(&self, id: i64) -> Result<(), Error> {
        let sid = self.snippets_plugin()?.sync_id_of(id);
        self.snippets_plugin()?
            .remove(id, |ops| self.commit_snippet_ops(ops, sid))?;
        self.after_content_removed("snippets", id);
        Ok(())
    }

    pub(super) fn commit_snippet_ops(
        &self,
        ops: Vec<flash_store::WriteOp>,
        fallback_sid: Option<String>,
    ) -> Result<(), Error> {
        let sid = ops
            .iter()
            .find_map(|op| match op {
                flash_store::WriteOp::SnippetPut { sync_id, .. } => sync_id.clone(),
                _ => None,
            })
            .or(fallback_sid);
        let key = sid
            .as_deref()
            .map(crate::sync_engine::ids::snippet_item_key);
        self.commit_with_sync_mark(ops, crate::sync_engine::SYNC_FLAG_SNIPPETS, key)
    }

    pub(super) fn commit_quicklink_ops(
        &self,
        ops: Vec<flash_store::WriteOp>,
        fallback_sid: Option<String>,
    ) -> Result<(), Error> {
        let sid = ops
            .iter()
            .find_map(|op| match op {
                flash_store::WriteOp::QuicklinkPut { sync_id, .. } => sync_id.clone(),
                _ => None,
            })
            .or(fallback_sid);
        let key = sid
            .as_deref()
            .map(crate::sync_engine::ids::quicklink_item_key);
        self.commit_with_sync_mark(ops, crate::sync_engine::SYNC_FLAG_QUICKLINKS, key)
    }

    pub(super) fn windows_plugin(&self) -> Result<&WindowsPlugin, Error> {
        self.builtin(self.windows.as_ref(), "windows")
    }

    /// Computes a window placement for a built-in command, custom command or layout entry.
    pub fn window_place(&self, req: &WindowPlaceRequest<'_>) -> Result<WindowPlacement, Error> {
        self.windows_plugin()?.place(req)
    }

    /// Every window command: built-ins in table order, then custom commands by id.
    pub fn window_commands(&self) -> Result<Vec<WindowCommandEntry>, Error> {
        Ok(self.windows_plugin()?.commands())
    }

    /// Adds a custom window command and returns its id once committed.
    pub fn window_command_add(&self, spec: &WindowCommandSpec) -> Result<i64, Error> {
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let id = self
            .windows_plugin()?
            .add_command(spec, named, |ops| self.commit(ops))?;
        self.search.mark_stale();
        self.dangling.recount();
        Ok(id)
    }

    /// Updates custom window command `id`; unknown ids are [`Error::NotFound`].
    pub fn window_command_update(&self, id: i64, spec: &WindowCommandSpec) -> Result<(), Error> {
        self.windows_plugin()?
            .update_command(id, spec, |ops| self.commit(ops))?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes custom window command `id`, then its aliases and hotkey in config.toml.
    pub fn window_command_remove(&self, id: i64) -> Result<(), Error> {
        self.windows_plugin()?
            .remove_command(id, |ops| self.commit(ops))?;
        self.after_content_removed("windows", id);
        Ok(())
    }

    /// Saves a new window layout (`draft.layout_id == 0`) or replaces an existing one's entries.
    /// Returns `(id, dropped_window_count)`.
    pub fn window_layout_save(&self, draft: &WindowLayoutDraft) -> Result<(i64, u32), Error> {
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let result = self
            .windows_plugin()?
            .save_layout(draft, named, |ops| self.commit(ops))?;
        self.search.mark_stale();
        self.dangling.recount();
        Ok(result)
    }

    /// Renames saved window layout `id`; unknown ids are [`Error::NotFound`].
    pub fn window_layout_rename(&self, id: i64, name: &str) -> Result<(), Error> {
        self.windows_plugin()?
            .rename_layout(id, name, |ops| self.commit(ops))?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes saved window layout `id`, then its aliases and hotkey in config.toml.
    pub fn window_layout_remove(&self, id: i64) -> Result<(), Error> {
        self.windows_plugin()?
            .remove_layout(id, |ops| self.commit(ops))?;
        self.search.mark_stale();
        let item_key = format!("windows:layout.{id}");
        if let Err(err) = self.settings.remove_item_shortcuts(&item_key) {
            warn!(target: "flash::core", core_id = self.id, plugin = "windows", kind = ?err.kind(), "a removed layout's shortcuts stay in config.toml");
            self.search.post(Notice::Error(err));
        }
        self.dangling.recount();
        Ok(())
    }

    /// Every saved window layout in id order.
    pub fn window_layouts(&self) -> Result<Vec<WindowLayout>, Error> {
        Ok(self.windows_plugin()?.layouts())
    }

    /// Every snippet in id order, with its disabled flag.
    pub fn snippets(&self) -> Result<Vec<Snippet>, Error> {
        Ok(self.snippets_plugin()?.list())
    }

    /// Renders `text` with placeholder values for the current clock, clipboard history, snippets
    /// and OS facts in `request`. Requires `CoreConfig.snippet_templates`.
    pub fn snippet_render(
        &self,
        text: &str,
        request: &SnippetRenderRequest<'_>,
    ) -> Result<RenderedSnippet, Error> {
        self.refuse_when_closing()?;
        if !self.snippet_templates {
            return Err(Error::InvalidArgument {
                what: "snippet_templates",
            });
        }
        let snippets = self.snippets_plugin()?;
        let clipboard = self.clipboard_plugin()?;
        let random = self
            .random
            .as_deref()
            .ok_or(Error::InvalidArgument { what: "random_key" })?;
        let read_clip = |offset: usize| clipboard.text_at_offset(offset);
        let lookup_snippet = |name: &str| snippets.snippet_text_by_name(name);
        let read_browser_tab =
            |field: template::BrowserTabField| Ok(self.read_browser_tab_field(field));
        let deps = template::RenderDeps {
            now_ms: self.clock.now_ms(),
            paste_threshold: snippets.paste_threshold(),
            random,
            read_clip: &read_clip,
            lookup_snippet: &lookup_snippet,
            read_browser_tab: &read_browser_tab,
        };
        let effective_req = if self.arguments_enabled {
            *request
        } else {
            SnippetRenderRequest {
                argument_values: None,
                ..*request
            }
        };
        template::render_template(text, &effective_req, &deps)
    }

    /// Deletes every learned ranking row, picks and frecency, and empties the list of recent
    /// searches; clipboard history, quicklinks and settings stay. Returns once the delete is on
    /// disk; on failure nothing changed. Works whatever `[core] learning` says.
    /// [`Error::ShuttingDown`] once shutdown has started.
    pub fn clear_learned(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.ranking.clear(|ops| self.commit(ops))?;
        self.query_history.clear();
        self.search.mark_stale();
        Ok(())
    }

    /// Recent root search queries that ended in an activation, newest first, up to
    /// [`crate::history::MAX_QUERY_HISTORY`]. RAM only; records nothing.
    pub fn query_history(&self) -> Result<Vec<String>, Error> {
        self.refuse_when_closing_lock_free()?;
        Ok(self.query_history.list())
    }

    /// Drops the learned frecency stamp and every query pick of `item_key` in RAM immediately and
    /// queues the disk deletes on the writer thread. Works whatever `[core] learning` says.
    /// A malformed key is [`Error::InvalidArgument`]; nothing learned is Ok and writes nothing.
    pub fn forget_ranking(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !crate::shortcuts::valid_item_key(item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        if self.ranking.forget(item_key, |ops| self.send_writes(ops)) {
            self.search.mark_stale();
        }
        Ok(())
    }

    pub(super) fn clipboard_plugin(&self) -> Result<&ClipboardPlugin, Error> {
        self.builtin(self.clipboard.as_ref(), "clipboard")
    }

    fn calc_history_plugin(&self) -> Result<&CalcHistoryPlugin, Error> {
        self.builtin(self.calc_history.as_ref(), "calc_history")
    }

    /// Removes the calculator history entry named by `item_key` (`calc_history:history:<hex>`).
    /// Commits synchronously before updating RAM; marks results stale on success.
    pub fn calc_history_delete(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.calc_history_plugin()?.delete(item_key)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Removes every calculator history entry and returns how many rows went.
    /// Commits synchronously before updating RAM; marks results stale on success.
    pub fn calc_history_clear(&self) -> Result<u64, Error> {
        self.refuse_when_closing()?;
        let removed = self.calc_history_plugin()?.clear()?;
        self.search.mark_stale();
        Ok(removed)
    }

    /// One copy the app saw, routed to every plugin like the other
    /// events. The clipboard plugin hashes and folds it on this thread and queues the write, so the
    /// call never waits for the disk; the app calls it off its UI thread. An item a skip rule
    /// drops (empty, too large, an ignored app) is Ok; bad input is
    /// [`Error::InvalidArgument`].
    pub fn clipboard_changed(&self, item: &ClipItem<'_>) -> Result<(), Error> {
        self.clipboard_plugin()?;
        self.route(&PluginEvent::ClipboardChanged(item))
    }

    /// The clip with this 64-char hex id, with absolute paths of its side files. A
    /// clip still queued for the disk is flushed first (at most 5 s, then [`Error::Timeout`]).
    pub fn clip_get(&self, hex: &str) -> Result<Clip, Error> {
        self.clipboard_plugin()?.get(hex)
    }

    /// Removes one clip: its row and FTS row are committed, then its side files deleted.
    /// An unknown id is [`Error::NotFound`]; a failed write changes nothing.
    pub fn clip_delete(&self, hex: &str) -> Result<(), Error> {
        self.clipboard_plugin()?.delete(hex)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Pins or unpins one clip synchronously and posts `RESULTS_STALE` when the state changed.
    /// An unknown id is [`Error::NotFound`]; exceeding the 50-pin cap is [`Error::InvalidArgument`].
    pub fn clip_set_pinned(&self, hex: &str, pinned: bool) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.clipboard_plugin()?.set_pinned(hex, pinned)
    }

    /// Removes every clip `mode` names and returns how many rows went.
    /// `LastUsedBefore` needs a time above 0.
    pub fn clip_clear(&self, mode: ClipClear) -> Result<u64, Error> {
        let removed = self.clipboard_plugin()?.clear(mode)?;
        self.search.mark_stale();
        Ok(removed)
    }

    /// Unstable test hook: caps the RAM mirror at `items` (1-2000, 0 for the default
    /// 2000) and evicts at once, so tests reach the FTS path without 2000 copies.
    pub fn test_set_clip_mirror_cap(&self, items: usize) -> Result<(), Error> {
        self.clipboard_plugin()?.set_mirror_cap(items)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Sets the RAM-only text input for the text scope and posts `ResultsStale`.
    ///
    /// Requires `selected_text` on the core. With [`crate::TextSource::Selection`], `text` must
    /// be non-empty and at most [`crate::TEXT_INPUT_MAX_BYTES`]. With
    /// [`crate::TextSource::ClipboardHistory`], `text` must be empty and the newest text clip is
    /// loaded from the store (waiting up to 5 s for a queued write).
    pub fn text_input_set(
        &self,
        text: &str,
        source: crate::TextSource,
        flags: u32,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.selected_text || self.text.is_none() {
            return Err(Error::InvalidArgument {
                what: "selected_text",
            });
        }
        if flags & !crate::TEXT_INPUT_FLAGS_KNOWN != 0 {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        let prev_plugin = match source {
            crate::TextSource::Selection => {
                if text.is_empty() || text.len() > crate::TEXT_INPUT_MAX_BYTES {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                self.text_input.set(text, source, flags).1
            }
            crate::TextSource::ClipboardHistory => {
                if !text.is_empty() {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                let clip_text = self.clipboard_plugin()?.latest_text()?;
                if clip_text.len() > crate::TEXT_INPUT_MAX_BYTES {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                self.text_input.set_owned(clip_text, source, flags).1
            }
        };
        if let (Some(prev), Some(ext)) = (prev_plugin, &self.external) {
            ext.set_host_input(&prev, None);
        }
        self.search.mark_stale();
        Ok(())
    }

    /// Clears the held text input immediately and bumps its generation; allocates nothing.
    pub fn text_input_clear(&self) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let (_, prev_plugin) = self.text_input.clear();
        if let (Some(prev), Some(ext)) = (prev_plugin, &self.external) {
            ext.set_host_input(&prev, None);
        }
        Ok(())
    }
}
