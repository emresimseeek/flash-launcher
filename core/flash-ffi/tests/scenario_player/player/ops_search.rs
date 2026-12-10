//! Core lifecycle, search, home, and activation scenario ops.

use flash_ffi::{
    FLASH_CLIP_KINDS_FILES, FLASH_CLIP_KINDS_IMAGE, FLASH_CLIP_KINDS_TEXT,
    FLASH_CONFIG_FLAG_APP_ACTIONS, FLASH_CONFIG_FLAG_APP_COMMANDS, FLASH_CONFIG_FLAG_AUDIO_DEVICES,
    FLASH_CONFIG_FLAG_CLIP_ACTIONS, FLASH_CONFIG_FLAG_COLOR_PICKER,
    FLASH_CONFIG_FLAG_DARK_MODE_COMMAND, FLASH_CONFIG_FLAG_DEV_TOOLS, FLASH_CONFIG_FLAG_FALLBACKS,
    FLASH_CONFIG_FLAG_FILE_ACTIONS, FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND,
    FLASH_CONFIG_FLAG_MEDIA_COMMANDS, FLASH_CONFIG_FLAG_MENU_ITEMS, FLASH_CONFIG_FLAG_OPEN_WINDOWS,
    FLASH_CONFIG_FLAG_PROCESSES, FLASH_CONFIG_FLAG_ROW_CONTROLS,
    FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES, FLASH_CONFIG_FLAG_SELECTED_TEXT,
    FLASH_CONFIG_FLAG_SETTINGS_PANES, FLASH_CONFIG_FLAG_TERTIARY_KEY, FLASH_CONFIG_FLAG_TIMERS,
    FLASH_CONFIG_FLAG_WINDOW_LAYOUTS, FLASH_CONFIG_FLAG_WINDOWS,
};

use super::super::bridge::{self, status_name};
use super::super::format::{BlockExpect, Expect, SectionsExpect, Step};
use super::checks::{
    check_block, check_status, eq, ok, record_kind_name, record_kind_num, search_scope, titles,
};
use super::{Bound, FLUSH_TIMEOUT_MS, MS_PER_DAY, Out, Player};

impl Player<'_> {
    pub(super) fn op_start(&mut self, step: &Step, label: usize) -> Out {
        if self.cores[label].is_some() {
            return Err("start: the core is already running".into());
        }
        let on = |set: Option<bool>, bit: u64| if set == Some(true) { bit } else { 0 };
        let flags = on(step.fallbacks, FLASH_CONFIG_FLAG_FALLBACKS)
            | on(step.seed_web_searches, FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES)
            | on(step.app_actions, FLASH_CONFIG_FLAG_APP_ACTIONS)
            | on(step.file_actions, FLASH_CONFIG_FLAG_FILE_ACTIONS)
            | on(step.clip_actions, FLASH_CONFIG_FLAG_CLIP_ACTIONS)
            | on(step.media_commands, FLASH_CONFIG_FLAG_MEDIA_COMMANDS)
            | on(step.app_commands, FLASH_CONFIG_FLAG_APP_COMMANDS)
            | on(
                step.hidden_files_command,
                FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND,
            )
            | on(step.dark_mode_command, FLASH_CONFIG_FLAG_DARK_MODE_COMMAND)
            | on(step.settings_panes, FLASH_CONFIG_FLAG_SETTINGS_PANES)
            | on(step.processes, FLASH_CONFIG_FLAG_PROCESSES)
            | on(step.audio_devices, FLASH_CONFIG_FLAG_AUDIO_DEVICES)
            | on(step.timers, FLASH_CONFIG_FLAG_TIMERS)
            | on(step.selected_text, FLASH_CONFIG_FLAG_SELECTED_TEXT)
            | on(step.windows, FLASH_CONFIG_FLAG_WINDOWS)
            | on(step.window_layouts, FLASH_CONFIG_FLAG_WINDOW_LAYOUTS)
            | on(step.row_controls, FLASH_CONFIG_FLAG_ROW_CONTROLS)
            | on(step.dev_tools, FLASH_CONFIG_FLAG_DEV_TOOLS)
            | on(step.color_picker, FLASH_CONFIG_FLAG_COLOR_PICKER)
            | on(step.open_windows, FLASH_CONFIG_FLAG_OPEN_WINDOWS)
            | on(step.tertiary_key, FLASH_CONFIG_FLAG_TERTIARY_KEY)
            | on(
                step.snippet_templates,
                flash_ffi::FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
            )
            | on(step.menu_items, FLASH_CONFIG_FLAG_MENU_ITEMS)
            | on(step.link_entries, flash_ffi::FLASH_CONFIG_FLAG_LINK_ENTRIES)
            | on(step.lookups, flash_ffi::FLASH_CONFIG_FLAG_LOOKUPS)
            | on(step.calc_history, flash_ffi::FLASH_CONFIG_FLAG_CALC_HISTORY)
            | on(step.integrations, flash_ffi::FLASH_CONFIG_FLAG_INTEGRATIONS)
            | on(step.contacts, flash_ffi::FLASH_CONFIG_FLAG_CONTACTS);
        let flags2 = on(step.reminders, flash_ffi::FLASH_CONFIG_FLAG2_REMINDERS)
            | on(step.app_notes, flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTES)
            | on(
                step.app_note_create,
                flash_ffi::FLASH_CONFIG_FLAG2_APP_NOTE_CREATE,
            )
            | on(step.emoji, flash_ffi::FLASH_CONFIG_FLAG2_EMOJI)
            | on(step.small_wins, flash_ffi::FLASH_CONFIG_FLAG2_SMALL_WINS)
            | on(step.notes, flash_ffi::FLASH_CONFIG_FLAG2_NOTES)
            | on(step.pack16_a, flash_ffi::FLASH_CONFIG_FLAG2_PACK16_A);
        let random_key = parse_random_key(step.random_key.as_deref())?;
        let c = self.start(
            label,
            step.decimal_separator.clone(),
            flags,
            flags2,
            random_key,
            step.host_services == Some(true),
        )?;
        check_status(step, &c)?;
        if ok(&c)
            && let Some(raw_home) = step.integration_home.as_deref()
        {
            let home = self.expand(raw_home)?;
            let _ = std::fs::create_dir_all(&home);
            let home_str = flash_ffi::FlashStr {
                ptr: home.as_ptr(),
                len: home.len(),
            };
            let mut err: *mut flash_ffi::FlashError = std::ptr::null_mut();
            // SAFETY: `self.core(label)` is a live core handle and `home_str` borrows `home`.
            let status = unsafe {
                flash_ffi::flash_test_set_integration_home(
                    self.core(label)?,
                    home_str,
                    &raw mut err,
                )
            };
            if !err.is_null() {
                // SAFETY: `err` was allocated by `flash_test_set_integration_home`.
                unsafe { flash_ffi::flash_error_free(err) };
            }
            if status != flash_ffi::FlashStatus::Ok {
                return Err(format!("integration_home failed: {status:?}"));
            }
        }
        Ok(())
    }

    pub(super) fn op_color_picked(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let hex = step.rgba.as_deref().ok_or("color_picked needs rgba")?;
        if hex.len() != 8 {
            return Err(format!(
                "color_picked rgba must be 8 hex digits, got {hex:?}"
            ));
        }
        let rgba = u32::from_str_radix(hex, 16)
            .map_err(|err| format!("color_picked rgba {hex:?}: {err}"))?;
        let (c, action) = bridge::color_picked(self.core(label)?, rgba)?;
        check_status(step, &c)?;
        if ok(&c) {
            self.check_action(e, &action)?;
        }
        Ok(())
    }

    pub(super) fn op_restart(&mut self, label: usize) -> Out {
        let core = self.core(label)?;
        let (c, ()) = bridge::flush(core, FLUSH_TIMEOUT_MS)?;
        if !ok(&c) {
            return Err(format!("restart flush: {}", status_name(c.status)));
        }
        self.free(label)?;
        let sep = self.separator[label].clone();
        let c = self.start(
            label,
            sep,
            self.flags[label],
            self.flags2[label],
            self.random_key[label],
            self.host_services_on[label],
        )?;
        if !ok(&c) {
            return Err(format!(
                "restart: {} ({})",
                status_name(c.status),
                c.details
            ));
        }
        self.bound.retain(|_, b| !matches!(b, Bound::Query { .. }));
        Ok(())
    }

    pub(super) fn op_flush(&self, step: &Step, label: usize) -> Out {
        let timeout = step.timeout_ms.unwrap_or(FLUSH_TIMEOUT_MS);
        let (c, ()) = bridge::flush(self.core(label)?, timeout)?;
        check_status(step, &c)
    }

    pub(super) fn op_set_clock(&mut self, step: &Step, label: usize) -> Out {
        if let Some(at_ms) = step.at_ms {
            let (c, ()) = bridge::set_clock(self.core(label)?, at_ms)?;
            return check_status(step, &c);
        }
        let offset = step.plus_ms.unwrap_or(0) + step.plus_days.unwrap_or(0) * MS_PER_DAY;
        if offset < self.clock {
            return Err("set_clock offsets must never decrease".into());
        }
        self.clock = offset;
        let (c, ()) = bridge::set_clock(self.core(label)?, self.now0 + offset)?;
        check_status(step, &c)
    }

    pub(super) fn op_abi(step: &Step, e: &Expect) -> Out {
        let (c, (abi, build)) = bridge::versions()?;
        check_status(step, &c)?;
        if let Some(v) = e.abi_version {
            eq("abi_version", &abi, &v)?;
        }
        if let Some(v) = &e.build_version {
            eq("build_version", &build, v)?;
        }
        Ok(())
    }

    pub(super) fn op_ranking_clear(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::ranking_clear(self.core(label)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_home(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let flags = u32::from(step.whats_new == Some(true));
        let (c, got) = bridge::home(
            self.core(label)?,
            step.suggestion_limit.unwrap_or(0),
            flags,
            step.fill_rows,
        )?;
        check_status(step, &c)?;
        let Some((block, numbers)) = got else {
            return Ok(());
        };
        match &e.sections {
            Some(SectionsExpect::Home(s)) => {
                eq(
                    "home sections",
                    &[numbers[1], numbers[2], numbers[3]],
                    &[s.flash_rows, s.pinned, s.suggested],
                )?;
                if let Some(n) = s.commands {
                    eq("home commands", &numbers[4], &n)?;
                }
            }
            Some(SectionsExpect::Search(_)) => {
                return Err("home sections are flash_rows, pinned, suggested".into());
            }
            None => {}
        }
        let want = BlockExpect {
            titles: e.titles.clone(),
            count: e.count,
            ..BlockExpect::default()
        };
        let x = |s: &str| self.expand(s);
        check_block(&block, &want, &x)?;
        let q = block.query_no;
        self.bind_query(step, label, q, vec![block]);
        Ok(())
    }

    pub(super) fn op_row_item_key(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let (q, block_no, row) = self.target_row(step)?;
        let (c, key) = bridge::row_item_key(self.core(label)?, q, block_no, row)?;
        check_status(step, &c)?;
        if let Some(want) = &e.key {
            eq("row item key", &key, &self.expand(want)?)?;
        }
        self.bind(step, Bound::Text(key));
        Ok(())
    }

    pub(super) fn op_search(&mut self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let core = self.core(label)?;
        let text = self.field(&step.text, "text", rep)?;
        let scope = search_scope(step)?;
        let plugin = step.plugin.as_deref().unwrap_or("").as_bytes();
        if rep.is_none() {
            self.check_extra_block()?;
        }
        let mut clip_kinds = 0_u32;
        for name in step.clip_kinds.iter().flatten() {
            clip_kinds |= match name.as_str() {
                "text" => FLASH_CLIP_KINDS_TEXT,
                "image" => FLASH_CLIP_KINDS_IMAGE,
                "files" => FLASH_CLIP_KINDS_FILES,
                other => return Err(format!("unknown clip kind {other:?}")),
            };
        }
        let (c, q) = bridge::search_with_kinds(
            core,
            &text,
            (scope, plugin),
            step.limit.unwrap_or(0),
            step.offset.unwrap_or(0),
            clip_kinds,
        )?;
        check_status(step, &c)?;
        if rep.is_some() || !ok(&c) {
            return Ok(());
        }
        if step.superseded == Some(true) {
            // An outcome set: this query may get zero or one block before the next
            // search's first block, and none after; the next search checks it.
            self.bind_query(step, label, q, Vec::new());
            return Ok(());
        }
        let n = usize::from(step.blocks.ok_or("search needs blocks")?);
        let blocks = self.take_blocks(label, q, n)?;
        dump_blocks(&text, &blocks);
        self.unchecked_query = Some((label, q));
        self.check_search_expect(core, q, step, &blocks)?;
        self.bind_query(step, label, q, blocks);
        Ok(())
    }

    fn check_search_expect(
        &self,
        core: *mut flash_ffi::FlashCore,
        q: u64,
        step: &Step,
        blocks: &[super::super::recorder::Block],
    ) -> Out {
        let e = step.expect.clone().unwrap_or_default();
        let last = blocks.last().ok_or("no block")?;
        let x = |s: &str| self.expand(s);
        let last_want = BlockExpect {
            top: e.top.clone(),
            titles: e.titles.clone(),
            contains: e.contains.clone(),
            absent: e.absent.clone(),
            count: e.count,
            rows: e.rows.clone(),
        };
        check_block(last, &last_want, &x)?;
        if let Some(f) = &e.first {
            check_block(&blocks[0], f, &x).map_err(|m| format!("first block: {m}"))?;
        }
        match &e.sections {
            Some(SectionsExpect::Search(want)) => {
                let (c, got) = bridge::block_sections(core, q, last.block_no)?;
                if !ok(&c) {
                    return Err(format!("block sections: {}", status_name(c.status)));
                }
                match want.len() {
                    3 => eq(
                        "block sections",
                        &[got[1], got[2], got[3]][..],
                        want.as_slice(),
                    )?,
                    4 => eq(
                        "block sections",
                        &[got[1], got[2], got[3], got[4]][..],
                        want.as_slice(),
                    )?,
                    _ => {
                        return Err(
                            "search sections are [results, files, fallbacks] or [results, files, fallbacks, pinned]"
                                .into(),
                        );
                    }
                }
            }
            Some(SectionsExpect::Home(_)) => {
                return Err("search sections are [results, files, fallbacks]".into());
            }
            None => {}
        }
        for k in e.absent_kinds.iter().flatten() {
            let kind = record_kind_num(k)?;
            if let Some(r) = last.rows.iter().find(|r| r.kind == kind) {
                return Err(format!("absent_kinds: a {k} row {:?} is there", r.title));
            }
        }
        Ok(())
    }

    pub(super) fn op_activate(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let (q, block_no, row) = self.activate_target(step)?;
        let pick = match step.pick.as_deref().unwrap_or("primary") {
            "primary" => 0,
            "alternate" => 1,
            "action3" => 2,
            "action4" => 3,
            "action5" => 4,
            "action6" => 5,
            "action7" => 6,
            "action8" => 7,
            "plain_text" => 8,
            p => return Err(format!("unknown pick {p:?}")),
        };
        let (c, action) = bridge::activate(self.core(label)?, q, block_no, row, pick)?;
        check_status(step, &c)?;
        self.check_action(e, &action)?;
        if ok(&c)
            && let Some(name) = &e.arg_as
        {
            self.bound.insert(name.clone(), Bound::Text(action.1));
        }
        Ok(())
    }

    fn activate_target(&self, step: &Step) -> Result<(u64, u64, u32), String> {
        let (_, q, blocks) = self.query(step.query.as_deref().unwrap_or("last"))?;
        match step.block.as_deref() {
            // block_no 0 and one past the last delivered block test stale-block rejection.
            Some("zero") => Ok((q, 0, step.row.ok_or("activate needs row or title")?)),
            Some("past_last") => {
                let next = blocks.last().map_or(1, |b| b.block_no + 1);
                Ok((q, next, step.row.ok_or("activate needs row or title")?))
            }
            _ if blocks.is_empty() => Ok((q, 0, step.row.ok_or("activate needs row or title")?)),
            _ => self.target_row(step),
        }
    }

    pub(super) fn target_row(&self, step: &Step) -> Result<(u64, u64, u32), String> {
        let (_, q, blocks) = self.query(step.query.as_deref().unwrap_or("last"))?;
        let block = match step.block.as_deref().unwrap_or("final") {
            "final" => blocks.last(),
            "first" => blocks.first(),
            b => return Err(format!("unknown block {b:?}")),
        }
        .ok_or_else(|| format!("{} needs a block that arrived", step.op))?;
        let row = match (step.row, &step.title) {
            (Some(r), None) => r,
            (None, Some(t)) => u32::try_from(
                block
                    .rows
                    .iter()
                    .position(|r| &r.title == t)
                    .ok_or_else(|| format!("no row titled {t:?} in {:?}", titles(block)))?,
            )
            .unwrap(),
            _ => return Err(format!("{} needs row or title", step.op)),
        };
        Ok((q, block.block_no, row))
    }
}

fn parse_random_key(hex: Option<&str>) -> Result<[u8; 32], String> {
    let Some(hex) = hex else {
        return Ok([0u8; 32]);
    };
    if hex.len() != 64 {
        return Err(format!(
            "random_key must be 64 hex chars, got {}",
            hex.len()
        ));
    }
    let mut key = [0u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        let byte_str = &hex[i * 2..i * 2 + 2];
        *slot = u8::from_str_radix(byte_str, 16)
            .map_err(|err| format!("random_key byte {i} ({byte_str:?}): {err}"))?;
    }
    Ok(key)
}

fn dump_blocks(text: &[u8], blocks: &[super::super::recorder::Block]) {
    if std::env::var_os("FLASH_SCENARIO_DUMP").is_none() {
        return;
    }
    for (i, b) in blocks.iter().enumerate() {
        let rows: Vec<String> = b
            .rows
            .iter()
            .map(|r| {
                format!(
                    "{{\"title\": {:?}, \"subtitle\": {:?}, \"kind\": {:?}, \"plugin\": {}, \"accessory\": {:?}, \"matches\": {:?}}}",
                    r.title,
                    r.subtitle,
                    record_kind_name(r.kind),
                    r.plugin,
                    r.accessory,
                    r.matches
                )
            })
            .collect();
        eprintln!(
            "DUMP {:?} block {i}: [{}]",
            String::from_utf8_lossy(text),
            rows.join(", ")
        );
    }
}
