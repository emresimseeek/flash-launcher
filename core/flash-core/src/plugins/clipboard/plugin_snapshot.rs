//! Privacy-safe RAM mirror snapshot for external plugin `clipboard.history` capability calls.

use std::path::{Path, PathBuf};

use super::mirror::ClipView;
use super::{ClipKind, ClipboardPlugin, image_path};

/// Privacy-safe RAM mirror snapshot entry handed to `CoreSystemCaps` for `clipboard.history`.
pub(crate) struct PluginClipSnapshot {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) text: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) last_used_ms: i64,
    pub(crate) image_path: Option<PathBuf>,
}

impl ClipboardPlugin {
    /// Returns recent non-concealed mirror entries for plugin `clipboard.history`.
    pub(crate) fn snapshot_for_plugin(&self, query: &str, limit: usize) -> Vec<PluginClipSnapshot> {
        let dir = self.attached.get().map(|a| a.data_dir.as_path());
        snapshot_view(&self.current.load(), query, limit, dir)
    }

    /// Returns recent RAM-mirror clip metadata for the opt-in `clipboard_quick` widget.
    /// Never reads disk and never logs clip contents; callers filter sensitive entries.
    pub(crate) fn widget_recent_clips(&self, limit: usize) -> Vec<crate::widgets::WidgetClipItem> {
        let view = self.current.load();
        let settings = self.settings.load();
        let mut out = Vec::with_capacity(limit.min(16));
        for &slot in &view.order {
            let Some(m) = view.slots.get(slot as usize) else {
                continue;
            };
            let kind_enum = ClipKind::from_u8(m.kind).unwrap_or(ClipKind::Text);
            let kind = match kind_enum {
                ClipKind::Text => "text",
                ClipKind::Image => "image",
                ClipKind::Files => "files",
            };
            let preview = view.text(m.title).to_owned();
            let source_app = if kind_enum == ClipKind::Image {
                String::new()
            } else {
                view.text(m.icon_key).to_owned()
            };
            let tags: Vec<String> = view
                .text(m.tags)
                .split('\n')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect();
            let concealed = settings.ignores(&source_app);
            out.push(crate::widgets::WidgetClipItem {
                id: view.text(m.hex).to_owned(),
                kind: kind.to_owned(),
                preview,
                source_app,
                tags,
                last_used_ms: m.last_used_at,
                pinned: m.pinned,
                concealed,
            });
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

fn snapshot_view(
    view: &ClipView,
    query: &str,
    limit: usize,
    data_dir: Option<&Path>,
) -> Vec<PluginClipSnapshot> {
    let needle = query.trim().to_ascii_lowercase();
    let mut out = Vec::with_capacity(limit.min(32));
    for &slot in &view.order {
        let Some(m) = view.slots.get(slot as usize) else {
            continue;
        };
        let title = view.text(m.title);
        if !needle.is_empty()
            && !title.to_ascii_lowercase().contains(&needle)
            && !view.keys.key(view.keys.title_key(slot)).contains(&needle)
        {
            continue;
        }
        let kind_enum = ClipKind::from_u8(m.kind).unwrap_or(ClipKind::Text);
        let kind = match kind_enum {
            ClipKind::Text => "text",
            ClipKind::Image => "image",
            ClipKind::Files => "files",
        };
        let img_path = if kind_enum == ClipKind::Image {
            data_dir.map(|dir| image_path(dir, &m.hash))
        } else {
            None
        };
        out.push(PluginClipSnapshot {
            id: view.text(m.hex).to_owned(),
            kind: kind.to_owned(),
            title: title.to_owned(),
            text: (kind_enum == ClipKind::Text).then(|| title.to_owned()),
            pinned: m.pinned,
            last_used_ms: m.last_used_at,
            image_path: img_path,
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}
