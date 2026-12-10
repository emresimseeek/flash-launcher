//! Scenario ops for processes, audio devices and timers.

use flash_ffi::{
    FLASH_APP_NOTE_FLAG_LOCKED, FLASH_CONTACT_VALUE_EMAIL, FLASH_CONTACT_VALUE_PHONE,
    FLASH_MENU_ITEM_NO_PARENT, FLASH_NO_LOCAL_DAY, FLASH_NO_LOCAL_MINUTE,
    FLASH_REMINDER_FLAG_COMPLETED, FLASH_TIMER_EDIT_PAUSE, FLASH_TIMER_EDIT_RESUME,
    FLASH_TIMER_EDIT_SKIP, FLASH_TIMER_EDIT_STOP, FlashAppNoteRecord, FlashAudioDeviceRecord,
    FlashContactRecord, FlashMenuItemRecord, FlashOpenWindowRecord, FlashProcessRecord,
    FlashReminderRecord, FlashTimerRecord,
};

use super::super::bridge;
use super::super::format::{Expect, Step};
use super::checks::{check_status, eq, ok};
use super::{Out, Player};

impl Player<'_> {
    pub(super) fn op_open_windows_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("open_windows_set: missing records".into());
        };
        let mut owned: Vec<(String, String, String, String, u32)> = Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("open_windows_set: each record must be an array")?;
            if arr.len() != 5 {
                return Err(
                    "open_windows_set: each record is [token, title, app_name, icon_key, flags]"
                        .into(),
                );
            }
            let token = arr[0].as_str().ok_or("open_windows_set: token")?.to_owned();
            let title = arr[1].as_str().ok_or("open_windows_set: title")?.to_owned();
            let app_name = arr[2]
                .as_str()
                .ok_or("open_windows_set: app_name")?
                .to_owned();
            let icon_key = arr[3]
                .as_str()
                .ok_or("open_windows_set: icon_key")?
                .to_owned();
            let flags = u32::try_from(arr[4].as_u64().ok_or("open_windows_set: flags")?)
                .map_err(|_| "open_windows_set: flags")?;
            owned.push((token, title, app_name, icon_key, flags));
        }
        let records: Vec<FlashOpenWindowRecord> = owned
            .iter()
            .map(
                |(token, title, app_name, icon_key, flags)| FlashOpenWindowRecord {
                    token: flash_ffi::FlashStr {
                        ptr: token.as_ptr(),
                        len: token.len(),
                    },
                    title: flash_ffi::FlashStr {
                        ptr: title.as_ptr(),
                        len: title.len(),
                    },
                    app_name: flash_ffi::FlashStr {
                        ptr: app_name.as_ptr(),
                        len: app_name.len(),
                    },
                    icon_key: flash_ffi::FlashStr {
                        ptr: icon_key.as_ptr(),
                        len: icon_key.len(),
                    },
                    flags: *flags,
                },
            )
            .collect();
        let (c, ()) = bridge::open_windows_set(self.core(label)?, &records)?;
        check_status(step, &c)
    }

    pub(super) fn op_contacts_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("contacts_set: missing records".into());
        };
        let mut owned: Vec<[String; 7]> = Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("contacts_set: each record must be an array")?;
            if arr.len() != 7 {
                return Err(
                    "contacts_set: each record is [token, name, org, nickname, value, label, kind]"
                        .into(),
                );
            }
            let mut fields = [const { String::new() }; 7];
            for (idx, slot) in fields.iter_mut().enumerate() {
                *slot = arr[idx]
                    .as_str()
                    .ok_or("contacts_set: string field")?
                    .to_owned();
            }
            owned.push(fields);
        }
        let s = |text: &str| flash_ffi::FlashStr {
            ptr: if text.is_empty() {
                std::ptr::null()
            } else {
                text.as_ptr()
            },
            len: text.len(),
        };
        let mut records = Vec::with_capacity(owned.len());
        for f in &owned {
            let value_kind = match f[6].as_str() {
                "email" => FLASH_CONTACT_VALUE_EMAIL,
                "phone" => FLASH_CONTACT_VALUE_PHONE,
                other => return Err(format!("contacts_set: unknown kind {other:?}")),
            };
            records.push(FlashContactRecord {
                token: s(&f[0]),
                name: s(&f[1]),
                organization: s(&f[2]),
                nickname: s(&f[3]),
                value: s(&f[4]),
                label: s(&f[5]),
                value_kind,
            });
        }
        let (c, ()) = bridge::contacts_set(self.core(label)?, &records)?;
        check_status(step, &c)
    }

    pub(super) fn op_reminders_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("reminders_set: missing records".into());
        };
        let today = step.today.ok_or("reminders_set: missing today")?;
        let now_minute = step.now_minute.ok_or("reminders_set: missing now_minute")?;
        let default_list = step
            .default_list
            .as_ref()
            .map(|t| self.bytes(t, None))
            .transpose()?
            .unwrap_or_default();
        let mut owned: Vec<(String, String, String, i32, u16, u16)> =
            Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("reminders_set: each record must be an array")?;
            if arr.len() != 6 {
                return Err(
                    "reminders_set: each record is [token, title, list, due_day, due_minute, completed]"
                        .into(),
                );
            }
            let token = arr[0].as_str().ok_or("reminders_set: token")?.to_owned();
            let title = arr[1].as_str().ok_or("reminders_set: title")?.to_owned();
            let list = arr[2].as_str().ok_or("reminders_set: list")?.to_owned();
            let due_day = if arr[3].is_null() {
                FLASH_NO_LOCAL_DAY
            } else {
                i32::try_from(arr[3].as_i64().ok_or("reminders_set: due_day")?)
                    .map_err(|_| "reminders_set: due_day range")?
            };
            let due_minute = if arr[4].is_null() {
                u16::try_from(FLASH_NO_LOCAL_MINUTE).unwrap()
            } else {
                u16::try_from(arr[4].as_u64().ok_or("reminders_set: due_minute")?)
                    .map_err(|_| "reminders_set: due_minute range")?
            };
            let completed = arr[5]
                .as_bool()
                .ok_or("reminders_set: completed must be bool")?;
            let flags = if completed {
                FLASH_REMINDER_FLAG_COMPLETED
            } else {
                0
            };
            owned.push((token, title, list, due_day, due_minute, flags));
        }
        let s = |text: &str| flash_ffi::FlashStr {
            ptr: if text.is_empty() {
                std::ptr::null()
            } else {
                text.as_ptr()
            },
            len: text.len(),
        };
        let records: Vec<FlashReminderRecord> = owned
            .iter()
            .map(
                |(tok, title, list, due_day, due_minute, flags)| FlashReminderRecord {
                    token: s(tok),
                    title: s(title),
                    list_name: s(list),
                    due_local_day: *due_day,
                    due_local_minute: *due_minute,
                    flags: *flags,
                },
            )
            .collect();
        let (c, ()) = bridge::reminders_set(
            self.core(label)?,
            today,
            now_minute,
            &default_list,
            &records,
        )?;
        check_status(step, &c)
    }

    pub(super) fn op_app_notes_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("app_notes_set: missing records".into());
        };
        let today = step.today.ok_or("app_notes_set: missing today")?;
        let now_minute = step.now_minute.ok_or("app_notes_set: missing now_minute")?;
        let default_folder = step
            .default_folder
            .as_ref()
            .map(|t| self.bytes(t, None))
            .transpose()?
            .unwrap_or_default();
        let mut owned: Vec<(String, String, String, i32, u16, u16)> =
            Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("app_notes_set: each record must be an array")?;
            if arr.len() != 6 {
                return Err(
                    "app_notes_set: each record is [token, title, folder, day, minute, locked]"
                        .into(),
                );
            }
            let token = arr[0].as_str().ok_or("app_notes_set: token")?.to_owned();
            let title = arr[1].as_str().ok_or("app_notes_set: title")?.to_owned();
            let folder = arr[2].as_str().ok_or("app_notes_set: folder")?.to_owned();
            let modified_day = if arr[3].is_null() {
                FLASH_NO_LOCAL_DAY
            } else {
                i32::try_from(arr[3].as_i64().ok_or("app_notes_set: day")?)
                    .map_err(|_| "app_notes_set: day range")?
            };
            let modified_minute = if arr[4].is_null() {
                u16::try_from(FLASH_NO_LOCAL_MINUTE).unwrap()
            } else {
                u16::try_from(arr[4].as_u64().ok_or("app_notes_set: minute")?)
                    .map_err(|_| "app_notes_set: minute range")?
            };
            let locked = arr[5]
                .as_bool()
                .ok_or("app_notes_set: locked must be bool")?;
            let flags = if locked {
                FLASH_APP_NOTE_FLAG_LOCKED
            } else {
                0
            };
            owned.push((token, title, folder, modified_day, modified_minute, flags));
        }
        let s = |text: &str| flash_ffi::FlashStr {
            ptr: if text.is_empty() {
                std::ptr::null()
            } else {
                text.as_ptr()
            },
            len: text.len(),
        };
        let records: Vec<FlashAppNoteRecord> = owned
            .iter()
            .map(
                |(tok, title, folder, day, minute, flags)| FlashAppNoteRecord {
                    token: s(tok),
                    title: s(title),
                    folder: s(folder),
                    modified_local_day: *day,
                    modified_local_minute: *minute,
                    flags: *flags,
                },
            )
            .collect();
        let (c, ()) = bridge::app_notes_set(
            self.core(label)?,
            today,
            now_minute,
            &default_folder,
            &records,
        )?;
        check_status(step, &c)
    }

    pub(super) fn op_menu_items_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("menu_items_set: missing records".into());
        };
        let icon_key = step.icon_key.as_deref().unwrap_or("").as_bytes();
        let mut owned: Vec<(String, String, u32, String, u32)> = Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("menu_items_set: each record must be an array")?;
            if arr.len() != 5 {
                return Err(
                    "menu_items_set: each record is [token, title, parent, shortcut, flags]".into(),
                );
            }
            let token = arr[0].as_str().ok_or("menu_items_set: token")?.to_owned();
            let title = arr[1].as_str().ok_or("menu_items_set: title")?.to_owned();
            let parent = if arr[2].is_null() {
                FLASH_MENU_ITEM_NO_PARENT
            } else {
                u32::try_from(arr[2].as_u64().ok_or("menu_items_set: parent")?)
                    .map_err(|_| "menu_items_set: parent")?
            };
            let shortcut = arr[3]
                .as_str()
                .ok_or("menu_items_set: shortcut")?
                .to_owned();
            let flags = u32::try_from(arr[4].as_u64().ok_or("menu_items_set: flags")?)
                .map_err(|_| "menu_items_set: flags")?;
            owned.push((token, title, parent, shortcut, flags));
        }
        let records: Vec<FlashMenuItemRecord> = owned
            .iter()
            .map(
                |(token, title, parent, shortcut, flags)| FlashMenuItemRecord {
                    token: flash_ffi::FlashStr {
                        ptr: token.as_ptr(),
                        len: token.len(),
                    },
                    title: flash_ffi::FlashStr {
                        ptr: title.as_ptr(),
                        len: title.len(),
                    },
                    shortcut: flash_ffi::FlashStr {
                        ptr: shortcut.as_ptr(),
                        len: shortcut.len(),
                    },
                    parent: *parent,
                    flags: *flags,
                },
            )
            .collect();
        let (c, ()) = bridge::menu_items_set(self.core(label)?, icon_key, &records)?;
        check_status(step, &c)
    }

    pub(super) fn op_lookup_answer(&self, step: &Step, label: usize) -> Out {
        let kind = match step.kind.as_deref() {
            Some("translate") => flash_ffi::FlashLookupKind::Translate as u32,
            Some("define") => flash_ffi::FlashLookupKind::Define as u32,
            other => return Err(format!("lookup_answer: unknown kind {other:?}")),
        };
        let status = match step.status.as_deref() {
            Some("ok") => flash_ffi::FlashLookupStatus::Ok as u32,
            Some("no_result") => flash_ffi::FlashLookupStatus::NoResult as u32,
            Some("not_installed") => flash_ffi::FlashLookupStatus::NotInstalled as u32,
            Some("unsupported") => flash_ffi::FlashLookupStatus::Unsupported as u32,
            Some("same_language") => flash_ffi::FlashLookupStatus::SameLanguage as u32,
            Some("undetected") => flash_ffi::FlashLookupStatus::Undetected as u32,
            Some("too_long") => flash_ffi::FlashLookupStatus::TooLong as u32,
            Some("failed") => flash_ffi::FlashLookupStatus::Failed as u32,
            other => return Err(format!("lookup_answer: unknown status {other:?}")),
        };
        let fstr = |s: &str| flash_ffi::FlashStr {
            ptr: if s.is_empty() {
                std::ptr::null()
            } else {
                s.as_ptr()
            },
            len: s.len(),
        };
        let source = step.source.as_deref().unwrap_or("");
        let result = step.result.as_deref().unwrap_or("");
        let term = step.term.as_deref().unwrap_or("");
        let from_name = step.from_name.as_deref().unwrap_or("");
        let to_name = step.to_name.as_deref().unwrap_or("");
        let answer = flash_ffi::FlashLookupAnswer {
            struct_size: u32::try_from(std::mem::size_of::<flash_ffi::FlashLookupAnswer>())
                .unwrap_or(96),
            kind,
            status,
            reserved: 0,
            source: fstr(source),
            result: fstr(result),
            term: fstr(term),
            from_name: fstr(from_name),
            to_name: fstr(to_name),
        };
        let (c, ()) = bridge::lookup_answer(self.core(label)?, &answer)?;
        check_status(step, &c)
    }

    pub(super) fn op_lookup_clear(&self, step: &Step, label: usize) -> Out {
        let (c, ()) = bridge::lookup_clear(self.core(label)?)?;
        check_status(step, &c)
    }

    pub(super) fn op_calc_history_delete(
        &self,
        step: &Step,
        label: usize,
        rep: Option<u32>,
    ) -> Out {
        let key = self.field(&step.item_key, "item_key", rep)?;
        let (c, ()) = bridge::calc_history_delete(self.core(label)?, &key)?;
        check_status(step, &c)
    }

    pub(super) fn op_calc_history_clear(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, removed) = bridge::calc_history_clear(self.core(label)?)?;
        check_status(step, &c)?;
        if let Some(want) = e.removed
            && removed != want
        {
            return Err(format!(
                "calc_history_clear: removed {removed}, want {want}"
            ));
        }
        Ok(())
    }

    pub(super) fn op_processes_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("processes_set: missing records".into());
        };
        let mut names = Vec::with_capacity(rows.len());
        let mut ports_vecs: Vec<Vec<u16>> = Vec::with_capacity(rows.len());
        let mut raw_meta = Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("processes_set: each record must be an array")?;
            if arr.len() != 5 {
                return Err(
                    "processes_set: each record is [pid, start_us, name, ports, footprint_bytes]"
                        .into(),
                );
            }
            let pid = u32::try_from(arr[0].as_u64().ok_or("processes_set: pid")?)
                .map_err(|_| "processes_set: pid")?;
            let start_us = arr[1].as_u64().ok_or("processes_set: start_us")?;
            let name = arr[2]
                .as_str()
                .ok_or("processes_set: name")?
                .as_bytes()
                .to_vec();
            let ports: Vec<u16> = arr[3]
                .as_array()
                .ok_or("processes_set: ports")?
                .iter()
                .map(|v| {
                    u16::try_from(v.as_u64().ok_or("processes_set: port")?)
                        .map_err(|_| "processes_set: port".to_owned())
                })
                .collect::<Result<_, _>>()?;
            let footprint = arr[4].as_u64().ok_or("processes_set: footprint_bytes")?;
            names.push(name);
            ports_vecs.push(ports);
            raw_meta.push((pid, start_us, footprint));
        }
        let records: Vec<FlashProcessRecord> = raw_meta
            .iter()
            .enumerate()
            .map(
                |(i, &(pid, start_us, footprint_bytes))| FlashProcessRecord {
                    pid,
                    port_count: u32::try_from(ports_vecs[i].len()).unwrap(),
                    start_us,
                    footprint_bytes,
                    name: bridge::fs(&names[i]),
                    icon_key: bridge::fs(b""),
                    ports: if ports_vecs[i].is_empty() {
                        std::ptr::null()
                    } else {
                        ports_vecs[i].as_ptr()
                    },
                },
            )
            .collect();
        let (c, ()) = bridge::processes_set(self.core(label)?, &records)?;
        check_status(step, &c)
    }

    pub(super) fn op_audio_devices_set(&self, step: &Step, label: usize) -> Out {
        let Some(rows) = &step.records else {
            return Err("audio_devices_set: missing records".into());
        };
        let mut uids = Vec::with_capacity(rows.len());
        let mut names = Vec::with_capacity(rows.len());
        let mut meta = Vec::with_capacity(rows.len());
        for row in rows {
            let arr = row
                .as_array()
                .ok_or("audio_devices_set: each record must be an array")?;
            if arr.len() != 5 {
                return Err(
                    "audio_devices_set: each record is [uid, name, directions, transport, flags]"
                        .into(),
                );
            }
            let uid = arr[0]
                .as_str()
                .ok_or("audio_devices_set: uid")?
                .as_bytes()
                .to_vec();
            let name = arr[1]
                .as_str()
                .ok_or("audio_devices_set: name")?
                .as_bytes()
                .to_vec();
            let directions = u32::try_from(arr[2].as_u64().ok_or("audio_devices_set: directions")?)
                .map_err(|_| "audio_devices_set: directions")?;
            let transport = u32::try_from(arr[3].as_u64().ok_or("audio_devices_set: transport")?)
                .map_err(|_| "audio_devices_set: transport")?;
            let flags = u32::try_from(arr[4].as_u64().ok_or("audio_devices_set: flags")?)
                .map_err(|_| "audio_devices_set: flags")?;
            uids.push(uid);
            names.push(name);
            meta.push((directions, transport, flags));
        }
        let records: Vec<FlashAudioDeviceRecord> = meta
            .iter()
            .enumerate()
            .map(
                |(i, &(directions, transport, flags))| FlashAudioDeviceRecord {
                    uid: bridge::fs(&uids[i]),
                    name: bridge::fs(&names[i]),
                    directions,
                    transport,
                    flags,
                },
            )
            .collect();
        let (c, ()) = bridge::audio_devices_set(self.core(label)?, &records)?;
        check_status(step, &c)
    }

    pub(super) fn op_timer_list(&self, step: &Step, e: &Expect, label: usize) -> Out {
        let (c, list) = bridge::timer_list(self.core(label)?)?;
        check_status(step, &c)?;
        if ok(&c)
            && let Some(want) = &e.timers
        {
            let list = list.ok_or("timer_list: missing list")?;
            let mut got = Vec::with_capacity(list.records.len());
            for i in 0..list.records.len() {
                let r: FlashTimerRecord = list.record(i);
                let short_text = list.text(r.short_text);
                got.push((r.kind, r.state, short_text));
            }
            eq("timers", &got, want)?;
        }
        Ok(())
    }

    pub(super) fn op_timer_edit(&self, step: &Step, label: usize) -> Out {
        let id = u64::try_from(self.id(&step.id)?).map_err(|_| "timer_edit: negative id")?;
        let edit_str = step.edit.as_deref().ok_or("timer_edit: missing edit")?;
        let edit = match edit_str {
            "pause" => FLASH_TIMER_EDIT_PAUSE,
            "resume" => FLASH_TIMER_EDIT_RESUME,
            "stop" => FLASH_TIMER_EDIT_STOP,
            "skip" => FLASH_TIMER_EDIT_SKIP,
            other => return Err(format!("timer_edit: unknown edit {other:?}")),
        };
        let (c, ()) = bridge::timer_edit(self.core(label)?, id, edit)?;
        check_status(step, &c)
    }
}
