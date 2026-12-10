//! Apps, clipboard, keys, and file-index scenario ops plus shared payload builders.

use std::path::Path;

use flash_ffi::{
    FLASH_CLIP_FORMAT_HTML, FLASH_CLIP_FORMAT_RTF, FLASH_FILE_BATCH_V1_SIZE,
    FLASH_INDEX_STATUS_V1_SIZE, FLASH_PATH_LIST_V1_SIZE, FlashAppRecord, FlashAppRecordV2,
    FlashClipClear, FlashClipItem, FlashClipRecord, FlashFileBatch, FlashFileChange,
    FlashIndexPriority, FlashKeyKind, FlashPathList, FlashStr, FlashTextRef,
};

use super::super::bridge::{self, fs};
use super::super::builders::{TextPack, flash_bytes, ptr_or_null};
use super::super::format::{self, App, Expect, Step};
use super::checks::{
    CHANGE_KINDS, CLIP_KINDS, STATES, check_status, clip_kind, decision_matches, eq, flags_of,
    index_of, key_kind, ok,
};
use super::{Bound, Out, PNG_1X1, Player};

/// Owned FFI views of a list of app records.
pub(super) struct Apps {
    pub(super) records: Vec<FlashAppRecordV2>,
    _strings: Vec<Vec<u8>>,
    _alts: Vec<Vec<FlashStr>>,
}

/// Owned backing buffers for a `FlashClipItem` shared by serial and parallel `copy` ops.
pub(super) struct ClipPayload {
    text: Vec<u8>,
    html: Vec<u8>,
    rtf: Vec<u8>,
    png: Vec<u8>,
    _paths: Vec<Vec<u8>>,
    path_strs: Vec<FlashStr>,
    source: Vec<u8>,
    kind: u32,
}

impl ClipPayload {
    pub(super) fn as_ffi(&self) -> FlashClipItem {
        FlashClipItem {
            struct_size: u32::try_from(size_of::<FlashClipItem>()).unwrap(),
            kind: self.kind,
            text: fs(&self.text),
            html: flash_bytes(&self.html),
            rtf: flash_bytes(&self.rtf),
            png: flash_bytes(&self.png),
            paths: ptr_or_null(&self.path_strs),
            path_count: self.path_strs.len(),
            source_app: fs(&self.source),
        }
    }
}

/// Owned backing buffers for a `FlashFileBatch` shared by serial and parallel `files_changed` ops.
pub(super) struct FileBatchBuf {
    records: Vec<FlashFileChange>,
    text: Vec<u8>,
    cursor: u64,
}

impl FileBatchBuf {
    pub(super) fn as_ffi(&self) -> FlashFileBatch {
        FlashFileBatch {
            struct_size: FLASH_FILE_BATCH_V1_SIZE,
            record_size: u32::try_from(size_of::<FlashFileChange>()).unwrap(),
            records: ptr_or_null(&self.records),
            count: self.records.len(),
            text: ptr_or_null(&self.text),
            text_len: self.text.len(),
            cursor: self.cursor,
        }
    }
}

impl Player<'_> {
    pub(super) fn app_records(&self, apps: &[App], rep: Option<u32>) -> Result<Apps, String> {
        let mut strings = Vec::new();
        let mut alts_all = Vec::new();
        let mut parts = Vec::new();
        for a in apps {
            let fields = [
                self.bytes(&a.stable_id, rep)?,
                self.bytes(&a.name, rep)?,
                self.bytes(&a.launch, rep)?,
                self.opt(&a.icon_key, rep)?,
                self.opt(&a.reveal_path, rep)?,
            ];
            let alts: Vec<Vec<u8>> = a
                .alt_names
                .iter()
                .map(|t| self.bytes(t, rep))
                .collect::<Result<_, _>>()?;
            parts.push((fields, alts, a.modified_ms.unwrap_or(0)));
        }
        let mut records = Vec::new();
        for (fields, alts, modified) in &parts {
            let alt_strs: Vec<FlashStr> = alts.iter().map(|a| fs(a)).collect();
            records.push(FlashAppRecordV2 {
                v1: FlashAppRecord {
                    stable_id: fs(&fields[0]),
                    name: fs(&fields[1]),
                    alt_names: ptr_or_null(&alt_strs),
                    alt_count: alt_strs.len(),
                    launch: fs(&fields[2]),
                    icon_key: fs(&fields[3]),
                    modified_ms: *modified,
                },
                reveal_path: fs(&fields[4]),
            });
            alts_all.push(alt_strs);
        }
        for (fields, alts, _) in parts {
            strings.extend(fields);
            strings.extend(alts);
        }
        Ok(Apps {
            records,
            _strings: strings,
            _alts: alts_all,
        })
    }

    pub(super) fn fixture_apps(&self, name: &str) -> Result<Vec<App>, String> {
        let path = self
            .repo
            .join("tests/scenarios/fixtures")
            .join(format!("{name}.json"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(super) fn removed_ids(
        &self,
        step: &Step,
        rep: Option<u32>,
    ) -> Result<Vec<Vec<u8>>, String> {
        step.removed
            .iter()
            .flatten()
            .map(|t| self.bytes(t, rep))
            .collect()
    }

    pub(super) fn build_clip_item(
        &self,
        step: &Step,
        rep: Option<u32>,
    ) -> Result<ClipPayload, String> {
        let kind = clip_kind(step.kind.as_deref().or(Some("text")))?;
        let text = self.opt(&step.text, rep)?;
        let html = self.opt(&step.html, rep)?;
        let rtf = self.opt(&step.rtf, rep)?;
        let png = match step.png.as_deref() {
            None => Vec::new(),
            Some("fixture:1x1") => PNG_1X1.to_vec(),
            Some(h) => format::hex(h)?,
        };
        let one: Vec<Vec<u8>> = step
            .paths
            .iter()
            .flatten()
            .map(|p| self.bytes(p, rep))
            .collect::<Result<_, _>>()?;
        let paths: Vec<Vec<u8>> = (0..step.paths_times.unwrap_or(1))
            .flat_map(|_| one.iter().cloned())
            .collect();
        let path_strs: Vec<FlashStr> = paths.iter().map(|p| fs(p)).collect();
        let source = self.opt(&step.source_app, rep)?;
        Ok(ClipPayload {
            text,
            html,
            rtf,
            png,
            _paths: paths,
            path_strs,
            source,
            kind,
        })
    }

    pub(super) fn build_file_batch(
        &self,
        step: &Step,
        rep: Option<u32>,
    ) -> Result<FileBatchBuf, String> {
        let mut pack = TextPack::default();
        let mut records = Vec::new();
        for ch in step.changes.iter().flatten() {
            let kind = u8::try_from(index_of(&CHANGE_KINDS, &ch.kind, "change kind")? + 1).unwrap();
            let path = match &ch.path {
                Some(t) => pack.push(&self.bytes(t, rep)?),
                None => FlashTextRef { offset: 0, len: 0 },
            };
            let old_path = match &ch.old_path {
                Some(t) => pack.push(&self.bytes(t, rep)?),
                None => FlashTextRef { offset: 0, len: 0 },
            };
            records.push(FlashFileChange {
                kind,
                is_dir: u8::from(ch.is_dir),
                reserved: 0,
                path,
                old_path,
            });
        }
        Ok(FileBatchBuf {
            records,
            text: pack.text,
            cursor: step.cursor.unwrap_or(0),
        })
    }

    pub(super) fn op_apps_sync(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let apps = match (&step.apps, &step.fixture) {
            (Some(a), None) => a.clone(),
            (None, Some(f)) => self.fixture_apps(f)?,
            _ => return Err("apps_sync needs apps or fixture".into()),
        };
        let recs = self.app_records(&apps, rep)?;
        let (c, ()) = bridge::apps_sync(self.core(label)?, &recs.records)?;
        check_status(step, &c)
    }

    pub(super) fn op_apps_changed(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let added = self.app_records(step.added.as_deref().unwrap_or(&[]), rep)?;
        let removed = self.removed_ids(step, rep)?;
        let strs: Vec<FlashStr> = removed.iter().map(|r| fs(r)).collect();
        let (c, ()) = bridge::apps_changed(self.core(label)?, &added.records, &strs)?;
        check_status(step, &c)
    }

    pub(super) fn op_copy(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        // Serial copy requires an explicit kind; parallel copy may omit it for plain text.
        if step.kind.is_none() {
            return Err("unknown copy kind None".into());
        }
        let payload = self.build_clip_item(step, rep)?;
        let item = payload.as_ffi();
        let (c, ()) = bridge::clipboard_changed(self.core(label)?, &item)?;
        check_status(step, &c)
    }

    pub(super) fn op_keys(&self, step: &Step, e: &Expect, label: usize, rep: Option<u32>) -> Out {
        let text = String::from_utf8(self.field(&step.text, "text", rep)?)
            .map_err(|_| "keys text must be UTF-8")?;
        let core = self.core(label)?;
        let chars: Vec<char> = text.chars().collect();
        for (i, ch) in chars.iter().enumerate() {
            let (c, d) = bridge::key_typed(core, FlashKeyKind::Char as u32, u32::from(*ch))?;
            check_status(step, &c)?;
            if i + 1 == chars.len() {
                if let Some(w) = &e.last {
                    decision_matches(w, &d).map_err(|m| format!("last key: {m}"))?;
                }
            } else if let Some(o) = &e.others {
                if o != "none" {
                    return Err(format!("unknown others {o:?}"));
                }
                eq(&format!("key {i} decision"), &d.0, &0)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_key(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let kind = key_kind(step.kind.as_deref())?;
        let ch = step
            .ch
            .as_deref()
            .and_then(|c| c.chars().next())
            .map_or(0, u32::from);
        let (c, d) = bridge::key_typed(self.core(label)?, kind, ch)?;
        check_status(step, &c)?;
        if let Some(w) = &e.decision {
            decision_matches(w, &d)?;
        }
        Ok(())
    }

    pub(super) fn op_files_changed(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        if rep.is_none() {
            self.guard_roots(label)?;
        }
        let buf = self.build_file_batch(step, rep)?;
        let batch = buf.as_ffi();
        let (c, skipped) = bridge::files_changed(self.core(label)?, &batch)?;
        check_status(step, &c)?;
        if let Some(w) = step.expect.as_ref().and_then(|e| e.skipped) {
            eq("skipped", &skipped, &w)?;
        }
        Ok(())
    }

    pub(super) fn op_files_set_blocked(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let mut pack = TextPack::default();
        let mut refs = Vec::new();
        for p in step.paths.iter().flatten() {
            refs.push(pack.push(&self.bytes(p, rep)?));
        }
        let text = pack.text;
        let list = FlashPathList {
            struct_size: FLASH_PATH_LIST_V1_SIZE,
            reserved: 0,
            paths: ptr_or_null(&refs),
            count: refs.len(),
            text: ptr_or_null(&text),
            text_len: text.len(),
        };
        let (c, ()) = bridge::files_set_blocked(self.core(label)?, &list)?;
        check_status(step, &c)
    }

    pub(super) fn op_index_scan(&self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        if rep.is_none() {
            self.guard_roots(label)?;
        }
        let (c, ()) = bridge::index_scan(self.core(label)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_index_set_priority(&self, step: &Step, label: usize) -> Out {
        let priority = match step.priority.as_deref() {
            Some("normal") => FlashIndexPriority::Normal as u32,
            Some("low") => FlashIndexPriority::Low as u32,
            other => return Err(format!("unknown priority {other:?}")),
        };
        let (c, ()) = bridge::index_set_priority(self.core(label)?, priority)?;
        check_status(step, &c)
    }

    pub(super) fn op_hotkey_fired(
        &self,
        step: &Step,
        e: &Expect,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let combo = self.field(&step.combo, "combo", rep)?;
        let (c, action) = bridge::hotkey_fired(self.core(label)?, &combo)?;
        check_status(step, &c)?;
        self.check_action(e, &action)
    }

    pub(super) fn op_clip_get(&self, step: &Step, label: usize) -> Out {
        let id = self.clip_id(step)?;
        let (c, list) = bridge::clip_get(self.core(label)?, &id)?;
        check_status(step, &c)?;
        let Some(list) = list else { return Ok(()) };
        let r: FlashClipRecord = list.record(0);
        for t in [
            r.id,
            r.text,
            r.source_app,
            r.image_path,
            r.html_path,
            r.rtf_path,
        ] {
            bridge::ref_ok(&list, t)?;
        }
        let e = step.expect.clone().unwrap_or_default();
        if let Some(k) = &e.kind {
            eq(
                "clip kind",
                &r.kind,
                &(index_of(&CLIP_KINDS, k, "clip kind")? + 1),
            )?;
        }
        if let Some(t) = &e.text {
            eq("clip text", &list.text(r.text), &self.expand(t)?)?;
        }
        if let Some(s) = &e.source_app {
            eq("clip source_app", &list.text(r.source_app), s)?;
        }
        if let Some(f) = &e.formats {
            let mut bits = 0;
            for name in f {
                bits |= match name.as_str() {
                    "html" => FLASH_CLIP_FORMAT_HTML,
                    "rtf" => FLASH_CLIP_FORMAT_RTF,
                    n => return Err(format!("unknown format {n:?}")),
                };
            }
            eq("formats", &r.formats, &bits)?;
        }
        let has = |t: FlashTextRef| {
            let p = list.text(t);
            !p.is_empty() && Path::new(&p).exists()
        };
        for (want, t, what) in [
            (e.has_image, r.image_path, "has_image"),
            (e.has_html, r.html_path, "has_html"),
            (e.has_rtf, r.rtf_path, "has_rtf"),
        ] {
            if let Some(w) = want {
                eq(what, &has(t), &w)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_clip_delete(&self, step: &Step, label: usize) -> Out {
        let id = self.clip_id(step)?;
        let (c, ()) = bridge::clip_delete(self.core(label)?, &id)?;
        check_status(step, &c)
    }

    pub(super) fn op_clip_set_pinned(&self, step: &Step, label: usize) -> Out {
        let id = self.clip_id(step)?;
        let pinned = step.pinned.ok_or("clip_set_pinned needs pinned")?;
        let (c, ()) = bridge::clip_set_pinned(self.core(label)?, &id, pinned)?;
        check_status(step, &c)
    }

    pub(super) fn op_clip_clear(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (mode, before) = match step.mode.as_deref() {
            Some("all") => (FlashClipClear::All as u32, 0),
            Some("last_used_before") => (
                FlashClipClear::LastUsedBefore as u32,
                self.now0 + step.before_plus_ms.unwrap_or(0),
            ),
            Some("unpinned") => (FlashClipClear::Unpinned as u32, 0),
            Some("unpinned_before") => (
                FlashClipClear::UnpinnedLastUsedBefore as u32,
                self.now0 + step.before_plus_ms.unwrap_or(0),
            ),
            m => return Err(format!("unknown clear mode {m:?}")),
        };
        let (c, removed) = bridge::clip_clear(self.core(label)?, mode, before)?;
        check_status(step, &c)?;
        if let Some(r) = e.removed {
            eq("removed", &removed, &r)?;
        }
        Ok(())
    }

    pub(super) fn op_clip_mirror_cap(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::mirror_cap(self.core(label)?, step.items.ok_or("missing items")?)?;
        check_status(step, &c)
    }

    pub(super) fn op_text_input_set(&self, step: &Step, label: usize) -> Out {
        let text = match &step.text {
            Some(t) => self.bytes(t, None)?,
            None => Vec::new(),
        };
        let source = match step.source.as_deref() {
            Some("selection") => flash_ffi::FlashTextSource::Selection as u32,
            Some("clipboard_history") => flash_ffi::FlashTextSource::ClipboardHistory as u32,
            other => return Err(format!("unknown text source {other:?}")),
        };
        let mut flags = 0u32;
        if step.turkish.unwrap_or(false) {
            flags |= flash_ffi::FLASH_TEXT_INPUT_FLAG_TURKISH;
        }
        if step.not_editable.unwrap_or(false) {
            flags |= flash_ffi::FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE;
        }
        let (c, ()) = bridge::text_input_set(self.core(label)?, &text, source, flags)?;
        check_status(step, &c)
    }

    pub(super) fn op_text_input_clear(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::text_input_clear(self.core(label)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_locale_set(&self, step: &Step, label: usize) -> Out {
        let tz = step.time_zone.as_deref().unwrap_or("");
        let hour_cycle = step.hour_cycle.unwrap_or(0);
        let (c, ()) = bridge::locale_set(self.core(label)?, tz.as_bytes(), hour_cycle)?;
        check_status(step, &c)
    }

    pub(super) fn op_index_status(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, s) = bridge::index_status(self.core(label)?)?;
        check_status(step, &c)?;
        if !ok(&c) {
            return Ok(());
        }
        eq("struct_size", &s.struct_size, &FLASH_INDEX_STATUS_V1_SIZE)?;
        if let Some(w) = &e.state {
            eq("state", &s.state, &index_of(&STATES, w, "state")?)?;
        }
        if let Some(any) = &e.state_any {
            let allowed: Vec<u32> = any
                .iter()
                .map(|w| index_of(&STATES, w, "state"))
                .collect::<Result<_, _>>()?;
            if !allowed.contains(&s.state) {
                return Err(format!("state {} not in {any:?}", STATES[s.state as usize]));
            }
        }
        if let Some(w) = e.entries {
            eq("entries", &s.entries, &w)?;
        }
        if let Some(w) = e.entries_min
            && s.entries < w
        {
            return Err(format!("entries {} < {w}", s.entries));
        }
        if let Some(w) = &e.flags {
            eq("flags", &s.flags, &flags_of(w)?)?;
        }
        if let Some(w) = e.cursor {
            eq("cursor", &s.cursor, &w)?;
        }
        if let Some(w) = e.skipped_total {
            eq("skipped", &s.skipped, &w)?;
        }
        if let Some(w) = e.skipped_min
            && s.skipped < w
        {
            return Err(format!("skipped {} < {w}", s.skipped));
        }
        self.bind(step, Bound::Int(i64::try_from(s.skipped).unwrap()));
        Ok(())
    }
}
