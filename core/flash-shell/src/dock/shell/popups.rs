//! The dock's popups and edits: the context and folder-stack menus, window previews, what a
//! menu choice does, and pin reordering and file drops (sent to Flash.exe as settings patches).
#![expect(
    clippy::many_single_char_names,
    reason = "geometry code names its axes"
)]

use std::time::Instant;

use serde_json::json;
use windows::Win32::Foundation::{POINT, RECT};

use super::super::actions;
use super::super::effects::Trigger;
use super::super::layout;
use super::super::menu::{Entry, Menu};
use super::super::model::{self, ItemKind};
use super::super::preview::Preview;
use super::super::system;
use super::{Dock, Drag, Popup};
use crate::ipc::HelperMessage;
use crate::ui::Ui;
use crate::units::px;

impl Dock {
    pub(super) fn anchor(&self, vi: usize, index: usize) -> (POINT, RECT, bool) {
        let l = &self.views[vi];
        let m = &l.view.metrics;
        let o = l.view.origin(l.layout.rest_length);
        let main = o + l
            .layout
            .slots
            .get(index)
            .map_or(l.layout.rest_length / 2.0, |s| s.center);
        let reach = m.margin
            + m.thickness
            + m.icon * self.config.dock.magnification * 0.5
            + 10.0 * l.view.scale;
        let (x, y) = l.view.local(main, reach);
        let r = l.view.screen_rect();
        let p = POINT {
            x: r.left + px(x),
            y: r.top + px(y),
        };
        (p, l.view.monitor.work, l.view.edge.horizontal())
    }
    pub(super) fn open_menu(&mut self, vi: usize, index: Option<usize>) {
        let index = index.filter(|&i| self.live_item(i).is_some());
        let item = index.and_then(|i| self.items.get(i));
        let mut entries = Vec::new();
        self.menu_jumps.clear();
        self.menu_app = None;
        match item.map(|i| i.kind) {
            Some(ItemKind::App) => {
                let it = item.cloned().unwrap_or_else(|| self.items[0].clone());
                // Jump list rows first, from the last read; a fresh read refreshes the open menu.
                if let Some(i) = index
                    && let Some(app) = self.jump_app(i)
                {
                    self.prefetch_jump(i);
                    let rows: Vec<(String, String)> = self
                        .jumps
                        .get(&app)
                        .unwrap_or_default()
                        .iter()
                        .map(|e| (e.label.clone(), e.target.clone()))
                        .collect();
                    for (row, (label, target)) in rows.into_iter().enumerate() {
                        entries.push(Entry::row(&label, 200 + u32::try_from(row).unwrap_or(0)));
                        self.menu_jumps.push(target);
                    }
                    if !entries.is_empty() {
                        entries.push(Entry::line());
                    }
                    self.menu_app = Some(app);
                }
                if it.running() {
                    entries.push(Entry::row("New window", 1));
                } else {
                    entries.push(Entry::row("Open", 1));
                }
                entries.push(Entry::row("Run as administrator", 2));
                if !it.target.starts_with("shell:") {
                    entries.push(Entry::row("Open file location", 3));
                }
                entries.push(Entry::line());
                entries.push(Entry::row(
                    if it.pinned {
                        "Unpin from dock"
                    } else {
                        "Pin to dock"
                    },
                    4,
                ));
                if it.running() {
                    entries.push(Entry::line());
                    entries.push(Entry::row(
                        if it.windows.len() > 1 {
                            "Close all windows"
                        } else {
                            "Close window"
                        },
                        5,
                    ));
                }
            }
            Some(ItemKind::Stack) => {
                entries.push(Entry::row("Open folder", 10));
                entries.push(Entry::row("Remove from dock", 11));
            }
            Some(ItemKind::RecycleBin) => {
                entries.push(Entry::row("Open", 20));
                if self.recycle == Some(true) {
                    entries.push(Entry::row("Empty Recycle Bin", 21));
                }
            }
            _ => {}
        }
        if !entries.is_empty() {
            entries.push(Entry::line());
        }
        entries.push(Entry::row(
            if self.anim.edit.is_some() {
                "Done customizing"
            } else {
                "Customize Dock\u{2026}"
            },
            31,
        ));
        entries.push(Entry::row("Dock settings\u{2026}", 30));
        self.show_menu(vi, index, entries);
    }
    pub(super) fn open_stack(&mut self, vi: usize, index: usize) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let found = actions::stack_entries(&item.target, 14);
        let mut entries: Vec<Entry> = found
            .iter()
            .enumerate()
            .map(|(i, (name, _))| Entry::row(name, 100 + u32::try_from(i).unwrap_or(0)))
            .collect();
        if entries.is_empty() {
            entries.push(Entry::row("Empty folder", 0));
        }
        entries.push(Entry::line());
        entries.push(Entry::row("Open folder", 10));
        self.stack_cache = found.into_iter().map(|(_, p)| p).collect();
        self.show_menu(vi, Some(index), entries);
    }
    pub(super) fn show_menu(&mut self, vi: usize, index: Option<usize>, entries: Vec<Entry>) {
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return;
        };
        let (anchor, work, above) = if let Some(i) = index {
            self.anchor(vi, i)
        } else {
            (system::cursor(), self.views[vi].view.monitor.work, true)
        };
        let scale = self.views[vi].view.scale;
        let fill = self.fill(scale);
        self.popup = None;
        if let Ok(menu) = Menu::open(
            gfx,
            host,
            entries,
            anchor,
            work,
            above,
            scale,
            self.dark(),
            fill,
        ) {
            self.popup = Some(Popup::Menu(menu, vi, index));
        }
    }
    pub(super) fn open_preview(&mut self, vi: usize, index: usize) {
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return;
        };
        let Some(item) = self.items.get(index) else {
            return;
        };
        if let Some(Popup::Preview(p)) = &self.popup
            && p.key == item.key
        {
            self.popup = None;
            return;
        }
        let (anchor, work, _) = self.anchor(vi, index);
        let scale = self.views[vi].view.scale;
        let fill = self.fill(scale);
        self.popup = None;
        if let Ok(p) = Preview::open(
            gfx,
            host,
            &item.key,
            &item.windows,
            anchor,
            work,
            scale,
            self.dark(),
            fill,
        ) {
            self.popup = Some(Popup::Preview(p));
        }
    }
    pub(super) fn run_menu(&mut self, ui: &Ui, _vi: usize, index: Option<usize>, id: u32) {
        let item = index.and_then(|i| self.live_item(i)).cloned();
        match (id, item) {
            (1, Some(it)) => {
                if actions::open(&it.target, None) {
                    self.play(&it.key, Trigger::Launch);
                }
            }
            (2, Some(it)) => {
                let _ = actions::open(&it.target, Some("runas"));
            }
            (3, Some(it)) => ui.send(HelperMessage::Action {
                name: "reveal_path".to_owned(),
                args: json!({ "path": it.target }),
            }),
            (4, Some(it)) if it.pinned => {
                if let Some(i) = index {
                    self.unpin_at(ui, i);
                }
            }
            (4, Some(it)) => Self::patch(
                ui,
                json!({ "op": "pin", "target": it.target, "match": it.key, "label": it.label }),
            ),
            (5, Some(it)) => it.windows.iter().for_each(|&w| actions::close(w)),
            (10, Some(it)) => {
                let _ = actions::open(&it.target, None);
            }
            (11, Some(it)) => Self::patch(ui, json!({ "op": "remove_stack", "path": it.target })),
            (20, _) => {
                let _ = actions::open(model::RECYCLE_BIN_TARGET, None);
            }
            (21, _) => actions::empty_recycle_bin(ui.courier.clone()),
            (31, _) => {
                self.anim.edit = match self.anim.edit {
                    Some(_) => None,
                    None => Some(Instant::now()),
                };
            }
            (n, _) if (200..300).contains(&n) => self.open_jump((n - 200) as usize),
            (30, _) => ui.send(HelperMessage::Action {
                name: "open_settings".to_owned(),
                args: json!({ "section": "dock" }),
            }),
            (n, _) if n >= 100 => {
                let at = (n - 100) as usize;
                if let Some(path) = self.stack_cache.get(at).cloned() {
                    let _ = actions::open(&path, None);
                }
            }
            _ => {}
        }
    }
    pub(super) fn patch(ui: &Ui, patch: serde_json::Value) {
        ui.send(HelperMessage::SettingsPatch { patch });
    }
    pub(super) fn finish_drag(&mut self, ui: &Ui, drag: &Drag) {
        let pins: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(i, it)| {
                it.pinned
                    && it.kind == ItemKind::App
                    && !self.ghost.get(*i).copied().unwrap_or(false)
            })
            .map(|(i, _)| i)
            .collect();
        let Some(from) = pins.iter().position(|&i| i == drag.item) else {
            return;
        };
        let l = &self.views[drag.view];
        let o = l.view.origin(l.layout.rest_length);
        let centers: Vec<f32> = pins
            .iter()
            .filter(|&&i| i != drag.item)
            .filter_map(|&i| l.layout.slots.get(i).map(|s| o + s.center))
            .collect();
        let to = layout::drop_index(&centers, drag.main);
        if to == from {
            return;
        }
        let keys: Vec<String> = pins.iter().map(|&i| self.items[i].key.clone()).collect();
        let order = model::reorder(&keys, from, to);
        // Show the new order at once; Flash.exe persists it and echoes the config.
        let mut reordered = self.config.dock.pins.clone();
        reordered.sort_by_key(|p| order.iter().position(|k| *k == p.key).unwrap_or(usize::MAX));
        self.config.dock.pins = reordered;
        self.rescan(ui);
        self.reshow();
        Self::patch(ui, json!({ "op": "reorder", "order": order }));
    }
    pub(super) fn on_drop(ui: &Ui, paths: Vec<String>) {
        for path in paths {
            let p = std::path::Path::new(&path);
            if p.is_dir() {
                Self::patch(ui, json!({ "op": "add_stack", "path": path }));
            } else {
                Self::patch(ui, json!({ "op": "pin_path", "path": path }));
            }
        }
    }
}
