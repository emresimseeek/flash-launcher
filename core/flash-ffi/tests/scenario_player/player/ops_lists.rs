//! Settings, shortcuts, snippets, pins, commands, fallbacks, and list-reading scenario ops.

use flash_ffi::{
    FLASH_DISABLED_FLAG_MISSING, FLASH_FALLBACK_FLAG_HIDDEN, FLASH_LINK_KIND_ITEM,
    FLASH_LINK_KIND_SEARCH, FLASH_ROOT_SOURCE_FLAG_OFF, FlashAliasRecord, FlashCommandRecord,
    FlashDisabledRecord, FlashFallbackEdit, FlashFallbackRecord, FlashHotkeyRecord,
    FlashIndexRootRecord, FlashLinkRecord, FlashPinRecord, FlashQueryRecord, FlashQuicklinkRecord,
    FlashRootSourceRecord, FlashRowActionRecordV2, FlashScope, FlashShortcutRecord,
    FlashSnippetRecord, FlashTextRef,
};

use super::super::bridge::{self, status_name};
use super::super::format::{BlockExpect, Expect, Step};
use super::checks::{
    ROOT_STATES, SETTING_KINDS, check_block, check_id_min, check_status, eq, index_of,
};
use super::{Bound, Out, Player};

impl Player<'_> {
    pub(super) fn op_setting_get(
        &mut self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let key = self.field(&step.key, "key", rep)?;
        let (c, v) = bridge::setting_get(self.core(label)?, &key)?;
        check_status(step, &c)?;
        if let Some(want) = &e.value {
            eq("value", &v, &self.expand(want)?)?;
        }
        self.bind(step, Bound::Text(v));
        Ok(())
    }

    pub(super) fn op_setting_set(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.key, "key", rep)?;
        let value = self.toml_field(&step.value, "value", rep)?;
        let (c, ()) = bridge::setting_set(self.core(label)?, &key, &value)?;
        check_status(step, &c)
    }

    pub(super) fn op_setting_describe(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, (key, kind, default)) =
            bridge::setting_describe(self.core(label)?, step.index.ok_or("missing index")?)?;
        if std::env::var_os("FLASH_SCENARIO_DUMP").is_some() {
            eprintln!(
                "DUMP describe {:?} {} {key:?} {kind} {default:?}",
                step.index,
                status_name(c.status)
            );
        }
        check_status(step, &c)?;
        if let Some(k) = &e.key {
            eq("key", &key, k)?;
        }
        if let Some(k) = &e.kind {
            eq("kind", &kind, &index_of(&SETTING_KINDS, k, "setting kind")?)?;
        }
        if let Some(d) = &e.default {
            eq("default", &default, d)?;
        }
        self.bind(step, Bound::Text(key));
        Ok(())
    }

    pub(super) fn op_quicklink_add(
        &mut self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let name = self.field(&step.name, "name", rep)?;
        let url = self.field(&step.url_template, "url_template", rep)?;
        let (c, id) = bridge::quicklink_add(self.core(label)?, &name, &url)?;
        check_status(step, &c)?;
        check_id_min(&c, id, e)?;
        self.bind(step, Bound::Int(id));
        Ok(())
    }

    pub(super) fn op_quicklink_update(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let id = self.id(&step.id)?;
        let name = self.field(&step.name, "name", rep)?;
        let url = self.field(&step.url_template, "url_template", rep)?;
        let (c, ()) = bridge::quicklink_update(self.core(label)?, id, &name, &url)?;
        check_status(step, &c)
    }

    pub(super) fn op_quicklink_remove(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::quicklink_remove(self.core(label)?, self.id(&step.id)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_quicklink_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::quicklink_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let (Some(list), Some(want)) = (list, &e.names) {
            let mut names = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashQuicklinkRecord = list.record(i);
                bridge::ref_ok(&list, r.name)?;
                bridge::ref_ok(&list, r.url_template)?;
                names.push(list.text(r.name));
            }
            eq("quicklink names", &names, want)?;
        }
        Ok(())
    }

    pub(super) fn op_row_actions(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (q, block_no, row) = self.target_row(step)?;
        let (c, list) = bridge::row_actions(self.core(label)?, q, block_no, row)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let v2: FlashRowActionRecordV2 = list.record(i);
                let r = v2.v1;
                for t in [r.title, r.footer, v2.title_with_app, v2.footer_with_app] {
                    bridge::ref_ok(&list, t)?;
                }
                if r.title.len == 0 {
                    return Err(format!("row action {i} has no title"));
                }
                got.push([r.kind, r.pick, r.key, r.modifiers, r.flags]);
            }
            if let Some(want) = &e.actions {
                let expected = match want {
                    super::super::format::ActionsExpect::All(list) => list,
                    super::super::format::ActionsExpect::PerOs { macos, windows } => {
                        if cfg!(target_os = "windows") {
                            windows
                        } else {
                            macos
                        }
                    }
                };
                eq("row actions", &got, expected)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_index_roots(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::index_roots(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashIndexRootRecord = list.record(i);
                bridge::ref_ok(&list, r.path)?;
                if r.reserved != 0 {
                    return Err(format!("root {i} has reserved {}", r.reserved));
                }
                let state = ROOT_STATES
                    .get(r.state as usize)
                    .ok_or_else(|| format!("root {i} has state {}", r.state))?;
                got.push([list.text(r.path), (*state).to_owned()]);
            }
            if let Some(want) = &e.roots {
                let mut expanded = Vec::new();
                for [path, state] in want {
                    index_of(&ROOT_STATES, state, "root state")?;
                    expanded.push([self.expand(path)?, state.clone()]);
                }
                eq("index roots", &got, &expanded)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_row_action_shortcuts(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::row_action_shortcuts(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashShortcutRecord = list.record(i);
                bridge::ref_ok(&list, r.combo)?;
                if r.modifiers == 0 || r.combo.len == 0 {
                    return Err(format!("shortcut {i} is bare or has no combo"));
                }
                got.push([r.key, r.modifiers]);
            }
            for want in e.shortcuts.as_deref().unwrap_or(&[]) {
                if !got.contains(want) {
                    return Err(format!("shortcut {want:?} missing from {got:?}"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn op_fallback_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::fallback_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut entries = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashFallbackRecord = list.record(i);
                for t in [r.item_key, r.title] {
                    bridge::ref_ok(&list, t)?;
                }
                let hidden = r.flags & FLASH_FALLBACK_FLAG_HIDDEN != 0;
                entries.push((list.text(r.item_key), hidden));
            }
            if let Some(want) = &e.fallback_entries {
                eq("fallback entries", &entries, want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_command_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::command_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut keys = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashCommandRecord = list.record(i);
                for t in [r.item_key, r.title, r.icon_key, r.accessory] {
                    bridge::ref_ok(&list, t)?;
                }
                keys.push(list.text(r.item_key));
            }
            if let Some(n) = e.count {
                eq("command count", &keys.len(), &(n as usize))?;
            }
            if let Some(want) = &e.keys {
                eq("command keys", &keys, want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_fallback_edit(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let edit = match step.edit.as_deref() {
            Some("move") => FlashFallbackEdit::Move,
            Some("remove") => FlashFallbackEdit::Remove,
            Some("add") => FlashFallbackEdit::Add,
            other => return Err(format!("unknown fallback edit {other:?}")),
        };
        let position = step.position.unwrap_or(u32::MAX);
        let (c, ()) = bridge::fallback_edit(self.core(label)?, &key, edit as u32, position)?;
        check_status(step, &c)
    }

    pub(super) fn op_pin_set(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::pin_set(self.core(label)?, &key, step.position.unwrap_or(u32::MAX))?;
        check_status(step, &c)
    }

    pub(super) fn op_pin_remove(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::pin_remove(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_pin_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::pin_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut keys = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashPinRecord = list.record(i);
                bridge::ref_ok(&list, r.item_key)?;
                keys.push(list.text(r.item_key));
            }
            if let Some(want) = &e.keys {
                let want: Vec<String> = want
                    .iter()
                    .map(|k| self.expand(k))
                    .collect::<Result<_, String>>()?;
                eq("pins", &keys, &want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_suggestion_hide(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::suggestion_hide(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_suggestion_unhide_all(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::suggestion_unhide_all(self.core(label)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_item_disable(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::item_disable(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_item_enable(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::item_enable(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_disabled_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::disabled_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashDisabledRecord = list.record(i);
                bridge::ref_ok(&list, r.item_key)?;
                bridge::ref_ok(&list, r.title)?;
                got.push((
                    list.text(r.item_key),
                    (r.flags & FLASH_DISABLED_FLAG_MISSING) != 0,
                ));
            }
            if let Some(want) = &e.disabled_entries {
                eq("disabled_entries", &got, want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_snippet_render(
        &self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let text = self.field(&step.text, "text", rep)?;
        let flags = if step.unrecorded.unwrap_or(false) {
            flash_ffi::FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
        } else {
            0
        };
        let utc_offset_s = step.utc_offset_s.unwrap_or(0);
        let words_bytes = match step.words.as_deref() {
            None | Some("builtin") => Vec::new(),
            Some(fixture) => {
                let path = crate::scenario_player::repo()
                    .join("tests/scenarios/fixtures")
                    .join(fixture);
                let raw = std::fs::read_to_string(&path)
                    .map_err(|err| format!("words fixture {fixture}: {err}"))?;
                raw.replace("\r\n", "\n")
                    .trim_end_matches('\n')
                    .as_bytes()
                    .to_vec()
            }
        };
        let (c, list) =
            bridge::snippet_render(self.core(label)?, &text, flags, utc_offset_s, &words_bytes)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            eq("snippet_render item_count", &list.records.len(), &1)?;
            let r: flash_ffi::FlashSnippetRenderRecord = list.record(0);
            bridge::ref_ok(&list, r.text)?;
            let rendered = list.text(r.text);
            if let Some(want) = &e.text {
                eq("text", &rendered, &self.expand(want)?)?;
            }
            if let Some(want) = e.cursor_at {
                eq("cursor_at", &r.cursor_at, &want)?;
            }
            if let Some(want) = &e.mode {
                let mode_str = match r.mode {
                    x if x == flash_ffi::FlashExpandMode::Type as u32 => "type",
                    x if x == flash_ffi::FlashExpandMode::Paste as u32 => "paste",
                    _ => "?",
                };
                eq("mode", &mode_str, &want.as_str())?;
            }
        }
        Ok(())
    }

    pub(super) fn op_root_sources(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::root_sources(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashRootSourceRecord = list.record(i);
                bridge::ref_ok(&list, r.name)?;
                bridge::ref_ok(&list, r.title)?;
                got.push((
                    list.text(r.name),
                    list.text(r.title),
                    (r.flags & FLASH_ROOT_SOURCE_FLAG_OFF) != 0,
                ));
            }
            if let Some(want) = &e.sources {
                eq("sources", &got, want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_query_history(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::query_history(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashQueryRecord = list.record(i);
                bridge::ref_ok(&list, r.text)?;
                got.push(list.text(r.text));
            }
            if let Some(want) = &e.texts {
                eq("texts", &got, want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_link_parse(
        &self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let url = self.field(&step.url, "url", rep)?;
        let (c, list) = bridge::link_parse(self.core(label)?, &url)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            eq("link_parse item_count", &list.records.len(), &1)?;
            let r: FlashLinkRecord = list.record(0);
            bridge::ref_ok(&list, r.text)?;
            bridge::ref_ok(&list, r.item_key)?;
            if let Some(want) = &e.kind {
                let kind_str = match r.kind {
                    FLASH_LINK_KIND_ITEM => "item",
                    FLASH_LINK_KIND_SEARCH => "search",
                    _ => "?",
                };
                eq("kind", &kind_str, &want.as_str())?;
            }
            if let Some(want) = &e.scope {
                let scope_str = match r.scope {
                    x if x == FlashScope::Root as u32 => "root",
                    x if x == FlashScope::Files as u32 => "files",
                    _ => "?",
                };
                eq("scope", &scope_str, &want.as_str())?;
            }
            if let Some(want) = &e.text {
                eq("text", &list.text(r.text), &self.expand(want)?)?;
            }
            if let Some(want) = &e.item_key {
                eq("item_key", &list.text(r.item_key), &self.expand(want)?)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_link_item_block(
        &mut self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let text = if step.text.is_some() {
            self.field(&step.text, "text", rep)?
        } else {
            Vec::new()
        };
        let (c, got) = bridge::link_item_block(self.core(label)?, &key, &text)?;
        check_status(step, &c)?;
        let Some(block) = got else {
            return Ok(());
        };
        let want = BlockExpect {
            titles: e.titles.clone(),
            count: e.count,
            rows: e.rows.clone(),
            ..BlockExpect::default()
        };
        let x = |s: &str| self.expand(s);
        check_block(&block, &want, &x)?;
        let q = block.query_no;
        self.bind_query(step, label, q, vec![block]);
        Ok(())
    }

    pub(super) fn op_link_for(
        &self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, link) = bridge::link_for(self.core(label)?, &key)?;
        check_status(step, &c)?;
        if let Some(want) = &e.link {
            eq("link", &link, &self.expand(want)?)?;
        }
        Ok(())
    }

    pub(super) fn op_ranking_forget(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::ranking_forget(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_alias_add(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let alias = self.field(&step.alias, "alias", rep)?;
        let (c, ()) = bridge::alias_add(self.core(label)?, &key, &alias)?;
        check_status(step, &c)
    }

    pub(super) fn op_alias_remove(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let alias = self.field(&step.alias, "alias", rep)?;
        let (c, ()) = bridge::alias_remove(self.core(label)?, &alias)?;
        check_status(step, &c)
    }

    pub(super) fn op_alias_or_hotkey_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let is_alias = step.op == "alias_list";
        let (c, list) = if is_alias {
            bridge::alias_list(self.core(label)?)?
        } else {
            bridge::hotkey_list(self.core(label)?)?
        };
        check_status(step, &c)?;
        let want = if is_alias {
            &e.alias_pairs
        } else {
            &e.hotkey_pairs
        };
        if let Some(list) = list {
            let mut pairs = Vec::new();
            for i in 0..list.records.len() {
                let (a, b): (FlashTextRef, FlashTextRef) = if is_alias {
                    let r: FlashAliasRecord = list.record(i);
                    (r.alias, r.item_key)
                } else {
                    let r: FlashHotkeyRecord = list.record(i);
                    (r.combo, r.item_key)
                };
                bridge::ref_ok(&list, a)?;
                bridge::ref_ok(&list, b)?;
                pairs.push([list.text(a), list.text(b)]);
            }
            if let Some(n) = e.count {
                eq("list count", &pairs.len(), &(n as usize))?;
            }
            if let Some(want) = want {
                let want: Vec<[String; 2]> = want
                    .iter()
                    .map(|[a, b]| Ok([self.expand(a)?, self.expand(b)?]))
                    .collect::<Result<_, String>>()?;
                eq(&step.op, &pairs, &want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_hotkey_set(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let combo = self.field(&step.combo, "combo", rep)?;
        let (c, ()) = bridge::hotkey_set(self.core(label)?, &key, &combo)?;
        check_status(step, &c)
    }

    pub(super) fn op_hotkey_remove(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::hotkey_remove(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_snippet_add(
        &mut self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let name = self.field(&step.name, "name", rep)?;
        let kw = self.field(&step.keyword, "keyword", rep)?;
        let text = self.field(&step.text, "text", rep)?;
        let (c, id) = bridge::snippet_add(self.core(label)?, &name, &kw, &text)?;
        check_status(step, &c)?;
        check_id_min(&c, id, e)?;
        self.bind(step, Bound::Int(id));
        Ok(())
    }

    pub(super) fn op_snippet_update(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let id = self.id(&step.id)?;
        let name = self.field(&step.name, "name", rep)?;
        let kw = self.field(&step.keyword, "keyword", rep)?;
        let text = self.field(&step.text, "text", rep)?;
        let (c, ()) = bridge::snippet_update(self.core(label)?, id, &name, &kw, &text)?;
        check_status(step, &c)
    }

    pub(super) fn op_snippet_remove(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::snippet_remove(self.core(label)?, self.id(&step.id)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_snippet_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::snippet_list(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(list) = list {
            let mut got = Vec::new();
            for i in 0..list.records.len() {
                let r: FlashSnippetRecord = list.record(i);
                for t in [r.name, r.keyword, r.text] {
                    bridge::ref_ok(&list, t)?;
                }
                got.push((list.text(r.keyword), r.flags));
            }
            if let Some(n) = e.count {
                eq("snippet count", &got.len(), &(n as usize))?;
            }
            if let Some(want) = &e.keywords {
                let kws: Vec<String> = got.iter().map(|g| g.0.clone()).collect();
                eq("snippet keywords", &kws, want)?;
            }
            if let Some(want) = &e.snippets {
                let want: Vec<(String, u32)> = want
                    .iter()
                    .map(|s| {
                        let disabled = s.flags.iter().any(|f| f == "disabled");
                        (s.keyword.clone(), u32::from(disabled))
                    })
                    .collect();
                eq("snippets", &got, &want)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_shortcuts_dangling(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, (a, h)) = bridge::shortcuts_dangling(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(w) = e.aliases {
            eq("aliases", &a, &w)?;
        }
        if let Some(w) = e.hotkeys {
            eq("hotkeys", &h, &w)?;
        }
        Ok(())
    }
}
