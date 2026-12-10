//! The installed-plugin ops: install a fixture folder, list, turn on and off, remove. No scenario
//! starts a plugin process, so these run in every player without Node.

use std::path::Path;

use super::bridge;
use super::format::{Expect, Step};
use super::player::{Player, check_status, eq};

const STATES: [&str; 13] = [
    "ready",
    "off",
    "crashed",
    "changed",
    "invalid",
    "no_node",
    "old_node",
    "needs_newer_flash",
    "no_build_for_os",
    "duplicate",
    "loading",
    "preparing",
    "no_box",
];

/// The fixture folder `name` under `tests/scenarios/<subdir>`, spelled with this OS's separators.
fn fixture_folder(repo: &Path, subdir: &str, name: &str) -> String {
    let mut path = repo.join("tests").join("scenarios").join(subdir);
    for part in name.split('/') {
        path = path.join(part);
    }
    path.to_string_lossy().into_owned()
}

impl Player<'_> {
    pub(crate) fn plugin_op(
        &mut self,
        step: &Step,
        e: &Expect,
        label: usize,
    ) -> Result<(), String> {
        let core = self.core(label)?;
        match step.op.as_str() {
            "plugin_install" => {
                let name = step
                    .fixture
                    .as_deref()
                    .ok_or("plugin_install needs fixture")?;
                let folder = fixture_folder(&self.repo, "plugins", name);
                let (c, ()) = bridge::plugin_text_call(
                    core,
                    folder.as_bytes(),
                    flash_ffi::flash_plugin_install,
                    "flash_plugin_install",
                )?;
                check_status(step, &c)
            }
            "plugin_install_box" => {
                let name = step
                    .fixture
                    .as_deref()
                    .ok_or("plugin_install_box needs fixture")?;
                let folder = fixture_folder(&self.repo, "plugins", name);
                let (c, ()) = bridge::plugin_text_call(
                    core,
                    folder.as_bytes(),
                    flash_ffi::flash_plugin_install_box,
                    "flash_plugin_install_box",
                )?;
                check_status(step, &c)
            }
            "scripts_install" => {
                let name = step
                    .fixture
                    .as_deref()
                    .ok_or("scripts_install needs fixture")?;
                let folder = fixture_folder(&self.repo, "scripts", name);
                let (c, ()) = bridge::plugin_text_call(
                    core,
                    folder.as_bytes(),
                    flash_ffi::flash_scripts_install,
                    "flash_scripts_install",
                )?;
                check_status(step, &c)
            }
            "plugin_remove" => {
                let id = self.field(&step.key, "key", None)?;
                let (c, ()) = bridge::plugin_text_call(
                    core,
                    &id,
                    flash_ffi::flash_plugin_remove,
                    "flash_plugin_remove",
                )?;
                check_status(step, &c)
            }
            "plugin_set_enabled" => {
                let id = self.field(&step.key, "key", None)?;
                let value = self.field(&step.value, "value", None)?;
                let enabled = String::from_utf8_lossy(&value)
                    .parse::<u32>()
                    .map_err(|_| "plugin_set_enabled value is a number")?;
                let (c, ()) = bridge::plugin_set_enabled(core, &id, enabled)?;
                check_status(step, &c)
            }
            _ => {
                let (c, list) = bridge::plugin_list(core)?;
                check_status(step, &c)?;
                let (Some(list), Some(want)) = (list, &e.plugins) else {
                    return Ok(());
                };
                let mut got = Vec::new();
                for i in 0..list.records.len() {
                    let r: flash_ffi::FlashPluginRecord = list.record(i);
                    for t in [
                        r.id,
                        r.name,
                        r.keyword,
                        r.description,
                        r.folder,
                        r.icon_path,
                        r.detail,
                    ] {
                        bridge::ref_ok(&list, t)?;
                    }
                    let state = STATES.get(r.state as usize).ok_or("unknown plugin state")?;
                    let mut flags = Vec::new();
                    if r.flags & flash_ffi::FLASH_PLUGIN_FLAG_RUNNING != 0 {
                        flags.push("running".to_owned());
                    }
                    if r.flags & flash_ffi::FLASH_PLUGIN_FLAG_SCRIPTS != 0 {
                        flags.push("scripts".to_owned());
                    }
                    if r.flags & flash_ffi::FLASH_PLUGIN_FLAG_BOX != 0 {
                        flags.push("box".to_owned());
                    }
                    got.push((list.text(r.id), (*state).to_owned(), flags));
                }
                eq("plugins", &got, want)
            }
        }
    }
}
