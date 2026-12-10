//! Settings through the C ABI.
use crate::common;

use std::ptr;

use common::{Ev, empty_str, events_core, flash_str, setting_set, take_error, wait_event};
use flash_ffi::{FlashCore, FlashStatus, flash_core_free, flash_setting_get, flash_string_free};

fn get(core: *const FlashCore, key: &str) -> Result<String, u32> {
    let mut out = empty_str();
    let mut err = ptr::null_mut();
    // SAFETY: live core, valid locals; the owned string is copied, then freed once.
    unsafe {
        let status = flash_setting_get(core, key.as_ptr(), key.len(), &raw mut out, &raw mut err);
        if status != FlashStatus::Ok {
            return Err(take_error(err).0);
        }
        let value = flash_str(out);
        flash_string_free(out);
        Ok(value)
    }
}

#[test]
fn set_then_get_and_a_borrowed_section_name_from_the_search_thread() {
    let (core, events, rx) = events_core("ffi-settings-set");
    assert_eq!(get(core, "core.developer_mode").unwrap(), "false");
    setting_set(core, "core.developer_mode", "true").unwrap();
    assert_eq!(get(core, "core.developer_mode").unwrap(), "true");
    let Ev::Settings { section, thread } = wait_event(&rx, "settings changed", |e| {
        matches!(e, Ev::Settings { .. })
    }) else {
        unreachable!()
    };
    assert_eq!(section, "core");
    assert_eq!(thread, "flash-search");
    assert_eq!(
        setting_set(core, "core.developer_mode", "\"yes\""),
        Err(FlashStatus::InvalidArgument as u32)
    );
    assert_eq!(
        setting_set(core, "core.nope", "true"),
        Err(FlashStatus::NotFound as u32)
    );
    assert_eq!(get(core, "core.nope"), Err(FlashStatus::NotFound as u32));
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn a_broken_hand_edit_arrives_as_a_borrowed_error() {
    let (core, events, rx) = events_core("ffi-settings-broken");
    let dir = common::temp_path("ffi-settings-broken");
    let tmp = dir.join("config.toml.new");
    std::fs::write(&tmp, "[core]\ndeveloper_mode = \n").unwrap();
    std::fs::rename(&tmp, dir.join("config.toml")).unwrap();
    let Ev::Error {
        kind,
        message,
        details,
    } = wait_event(&rx, "config error", |e| matches!(e, Ev::Error { .. }))
    else {
        unreachable!()
    };
    assert_eq!(kind, FlashStatus::ConfigInvalid as u32);
    assert!(message.starts_with("config.toml line 2"), "{message}");
    assert!(details.starts_with("line 2, column"), "{details}");
    assert_eq!(get(core, "core.developer_mode").unwrap(), "false");
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}
