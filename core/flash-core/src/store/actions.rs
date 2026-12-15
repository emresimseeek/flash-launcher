//! Store scope row construction, detail rendering, and install/remove/review actions.

use crate::abi::{Pick, RecordKind, StoreNoticeKind};
use crate::action::Action;
use crate::error::Error;
use crate::store::native::{NativeEntry, current_os, find_listed_native, listed_native_entries};
use crate::store::publish::submission_state_label;
use crate::store::source::STORE_SOURCE_COPY_BYTES;
use crate::store::worker::StoreCommand;
use crate::sync::lock;

use super::{OwnedStoreRow, StorePlugin};

impl StorePlugin {
    pub(super) fn build_store_scope_rows(&self) -> Vec<OwnedStoreRow> {
        let mut rows = Vec::new();
        let snap = self.settings_snapshot();
        let native_list = listed_native_entries(current_os(), self.runtime.native_features);
        let installed_store = self.runtime.installed_store_map();
        let revoked_ids = lock(&self.runtime.state).revoked_ids.clone();
        let icon_paths = lock(&self.runtime.icon_paths).clone();
        let catalog = lock(&self.runtime.catalog).clone();

        // 1. Notices section (at most 3).
        for notice in self.home_notice_rows() {
            rows.push(notice);
        }

        // 2. Updates section.
        if let Some(cat) = &catalog {
            for plugin in &cat.plugins {
                if let Some(info) = installed_store.get(&plugin.id)
                    && plugin.has_update(info)
                {
                    rows.push(plugin_to_row(
                        plugin,
                        Some(info),
                        &revoked_ids,
                        icon_paths.get(&plugin.id).map(std::path::PathBuf::as_path),
                    ));
                }
            }
        }

        // 3. Installed section (native + store plugins).
        for entry in &native_list {
            if snap.as_ref().is_some_and(|s| entry.is_installed(s)) {
                rows.push(native_to_row(entry, true));
            }
        }
        if let Some(cat) = &catalog {
            for plugin in &cat.plugins {
                if let Some(info) = installed_store.get(&plugin.id)
                    && !plugin.has_update(info)
                {
                    rows.push(plugin_to_row(
                        plugin,
                        Some(info),
                        &revoked_ids,
                        icon_paths.get(&plugin.id).map(std::path::PathBuf::as_path),
                    ));
                }
            }
        }

        // 4. Featured section (uninstalled native + first-party `flash/*` store plugins).
        for entry in &native_list {
            if !snap.as_ref().is_some_and(|s| entry.is_installed(s)) {
                rows.push(native_to_row(entry, false));
            }
        }
        if let Some(cat) = &catalog {
            for plugin in &cat.plugins {
                if plugin.is_first_party && !installed_store.contains_key(&plugin.id) {
                    rows.push(plugin_to_row(
                        plugin,
                        None,
                        &revoked_ids,
                        icon_paths.get(&plugin.id).map(std::path::PathBuf::as_path),
                    ));
                }
            }
            // 5. All Plugins (remaining uninstalled third-party store plugins).
            for plugin in &cat.plugins {
                if !plugin.is_first_party && !installed_store.contains_key(&plugin.id) {
                    rows.push(plugin_to_row(
                        plugin,
                        None,
                        &revoked_ids,
                        icon_paths.get(&plugin.id).map(std::path::PathBuf::as_path),
                    ));
                }
            }
        }
        rows
    }

    pub(super) fn build_source_scope_rows(&self) -> Vec<OwnedStoreRow> {
        let guard = lock(&self.runtime.source_files);
        let Some((_, files)) = guard.as_ref() else {
            return Vec::new();
        };
        files
            .iter()
            .enumerate()
            .map(|(idx, file)| OwnedStoreRow {
                stable_id: format!("file:{idx}"),
                kind: RecordKind::StoreFile,
                title: file.name.clone(),
                subtitle: file.folder.clone(),
                icon_key: "storeicon:file".to_owned(),
                accessory: file.size_label(),
            })
            .collect()
    }

    pub(super) fn build_publish_scope_rows(&self) -> Vec<OwnedStoreRow> {
        if let Some(draft) = lock(&self.runtime.draft).as_ref() {
            let mut rows = Vec::new();
            if !draft.has_errors {
                rows.push(OwnedStoreRow {
                    stable_id: "publish:send".to_owned(),
                    kind: RecordKind::StoreLine,
                    title: format!("Publish {} {}", draft.id, draft.version),
                    subtitle: draft.summary_subtitle(),
                    icon_key: "storeicon:publish".to_owned(),
                    accessory: "Ready".to_owned(),
                });
            }
            for (idx, finding) in draft.findings.iter().enumerate() {
                rows.push(OwnedStoreRow {
                    stable_id: format!("finding:{idx}"),
                    kind: RecordKind::StoreLine,
                    title: finding.text.clone(),
                    subtitle: String::new(),
                    icon_key: "storeicon:finding".to_owned(),
                    accessory: if finding.is_error {
                        "Error".to_owned()
                    } else {
                        "Warning".to_owned()
                    },
                });
            }
            return rows;
        }
        let st = lock(&self.runtime.state);
        st.submissions
            .iter()
            .map(|sub| OwnedStoreRow {
                stable_id: format!("sub:{}", sub.id),
                kind: RecordKind::StoreLine,
                title: format!("{} {}", sub.plugin_id, sub.version),
                subtitle: sub.stage.clone().unwrap_or_default(),
                icon_key: "storeicon:publish".to_owned(),
                accessory: submission_state_label(&sub.state).to_owned(),
            })
            .collect()
    }

    pub(super) fn activate_native(&self, id: &str, pick: Pick) -> Result<Action, Error> {
        let entry = find_listed_native(id, current_os(), self.runtime.native_features)
            .ok_or(Error::NotFound { what: "store item" })?;
        let installed = self
            .settings_snapshot()
            .is_some_and(|s| entry.is_installed(&s));
        match (installed, pick) {
            (false, Pick::Primary) => {
                self.runtime.enqueue(StoreCommand::SetNative {
                    id: id.to_owned(),
                    enabled: true,
                });
                Ok(Action::StoreTask("install_native".to_owned()))
            }
            (true, Pick::Primary) => Ok(Action::FlashCommand(format!(
                "settings:{}",
                entry.settings_page
            ))),
            (true, Pick::Alternate) => {
                self.runtime.enqueue(StoreCommand::SetNative {
                    id: id.to_owned(),
                    enabled: false,
                });
                Ok(Action::StoreTask("uninstall_native".to_owned()))
            }
            _ => Ok(Action::None),
        }
    }

    pub(super) fn activate_store_plugin(&self, id: &str, pick: Pick) -> Result<Action, Error> {
        let installed = self.runtime.installed_store_map();
        let info = installed.get(id);
        let revoked = lock(&self.runtime.state).revoked_ids.contains(id);
        let catalog = lock(&self.runtime.catalog).clone();
        let plugin = catalog.as_ref().and_then(|c| c.find(id));

        if revoked {
            return match pick {
                Pick::Primary => {
                    self.runtime
                        .enqueue(StoreCommand::RemovePlugin { id: id.to_owned() });
                    Ok(Action::StoreTask("remove".to_owned()))
                }
                Pick::Action3 => Ok(Action::CopyText(id.to_owned())),
                _ => Ok(Action::None),
            };
        }

        if let Some(info) = info {
            let has_update = plugin.is_some_and(|p| p.has_update(info));
            return match pick {
                Pick::Primary if has_update => {
                    self.runtime
                        .enqueue(StoreCommand::InstallPlugin { id: id.to_owned() });
                    Ok(Action::StoreTask("update".to_owned()))
                }
                Pick::Primary => Ok(Action::OpenPlugin(format!("{id}\n"))),
                Pick::Alternate => Ok(Action::OpenStoreSource(id.to_owned())),
                Pick::Action3 => {
                    self.runtime
                        .enqueue(StoreCommand::RemovePlugin { id: id.to_owned() });
                    Ok(Action::StoreTask("uninstall".to_owned()))
                }
                Pick::Action4 => Ok(Action::OpenPluginSettings(id.to_owned())),
                Pick::Action5 => Ok(Action::CopyText(id.to_owned())),
                _ => Ok(Action::None),
            };
        }

        let Some(plugin) = plugin else {
            return Err(Error::NotFound { what: "store item" });
        };
        let is_eligible = matches!(
            plugin.eligibility,
            crate::store::catalog::EntryEligibility::Eligible(_)
        );
        match pick {
            Pick::Primary if is_eligible => {
                self.runtime
                    .enqueue(StoreCommand::InstallPlugin { id: id.to_owned() });
                Ok(Action::StoreTask("install".to_owned()))
            }
            Pick::Alternate => Ok(Action::OpenStoreSource(id.to_owned())),
            Pick::Action3 => Ok(Action::CopyText(id.to_owned())),
            _ => Ok(Action::None),
        }
    }

    pub(super) fn activate_notice(&self, notice_id: u64, pick: Pick) -> Result<Action, Error> {
        let notice = {
            let st = lock(&self.runtime.state);
            st.notices.iter().find(|n| n.id == notice_id).cloned()
        }
        .ok_or(Error::NotFound { what: "notice" })?;
        match notice.notice_kind() {
            Some(StoreNoticeKind::Revoked) => match pick {
                Pick::Primary => {
                    let query = notice.plugin_name.or(notice.plugin_id).unwrap_or_default();
                    Ok(Action::SearchList(format!("store\n{query}")))
                }
                Pick::Alternate => {
                    if let Some(pid) = notice.plugin_id {
                        self.runtime.enqueue(StoreCommand::RemovePlugin { id: pid });
                    }
                    Ok(Action::StoreTask("remove".to_owned()))
                }
                Pick::Action3 => {
                    self.runtime
                        .enqueue(StoreCommand::DismissNotice { notice_id });
                    Ok(Action::StoreTask("dismiss".to_owned()))
                }
                _ => Ok(Action::None),
            },
            Some(StoreNoticeKind::CheckStale) => match pick {
                Pick::Primary => {
                    self.runtime.enqueue(StoreCommand::Check { forced: true });
                    Ok(Action::StoreTask("check".to_owned()))
                }
                Pick::Alternate => {
                    self.runtime
                        .enqueue(StoreCommand::DismissNotice { notice_id });
                    Ok(Action::StoreTask("dismiss".to_owned()))
                }
                _ => Ok(Action::None),
            },
            _ => Ok(Action::None),
        }
    }

    pub(super) fn activate_source_file(&self, idx: usize, pick: Pick) -> Result<Action, Error> {
        let guard = lock(&self.runtime.source_files);
        let Some((_, files)) = guard.as_ref() else {
            return Err(Error::NotFound {
                what: "source file",
            });
        };
        let file = files.get(idx).ok_or(Error::NotFound {
            what: "source file",
        })?;
        match pick {
            Pick::Primary => {
                if file.bytes.len() <= STORE_SOURCE_COPY_BYTES
                    && let Ok(text) = std::str::from_utf8(&file.bytes)
                {
                    Ok(Action::CopyText(text.to_owned()))
                } else {
                    Ok(Action::None)
                }
            }
            Pick::Alternate => Ok(Action::CopyText(file.path.clone())),
            _ => Ok(Action::None),
        }
    }
}

fn native_to_row(entry: &NativeEntry, installed: bool) -> OwnedStoreRow {
    OwnedStoreRow {
        stable_id: entry.id.to_owned(),
        kind: RecordKind::StoreEntry,
        title: entry.title.to_owned(),
        subtitle: entry.description.to_owned(),
        icon_key: entry.icon_key(),
        accessory: if installed {
            "Installed".to_owned()
        } else {
            String::new()
        },
    }
}

fn plugin_to_row(
    plugin: &crate::store::catalog::CatalogPlugin,
    installed: Option<&crate::store::catalog::InstalledStoreInfo>,
    revoked_ids: &std::collections::BTreeSet<String>,
    icon_path: Option<&std::path::Path>,
) -> OwnedStoreRow {
    let icon_key = icon_path.map_or_else(
        || "storeicon:default".to_owned(),
        |path| format!("storeicon:path:{}", path.display()),
    );
    OwnedStoreRow {
        stable_id: plugin.id.clone(),
        kind: RecordKind::StoreEntry,
        title: plugin.name.clone(),
        subtitle: plugin.description.clone(),
        icon_key,
        accessory: plugin.accessory(installed, revoked_ids).to_owned(),
    }
}

pub(super) fn notice_to_row(notice: &crate::store::state::PersistedNotice) -> OwnedStoreRow {
    match notice.notice_kind() {
        Some(StoreNoticeKind::Revoked) => {
            let name = notice
                .plugin_name
                .as_deref()
                .or(notice.plugin_id.as_deref())
                .unwrap_or("Store plugin");
            OwnedStoreRow {
                stable_id: format!("notice:{}", notice.id),
                kind: RecordKind::StoreNotice,
                title: format!("Flash turned off {name}"),
                subtitle: "The store removed it for safety".to_owned(),
                icon_key: "storeicon:warning".to_owned(),
                accessory: "Store".to_owned(),
            }
        }
        Some(StoreNoticeKind::CheckStale) => OwnedStoreRow {
            stable_id: format!("notice:{}", notice.id),
            kind: RecordKind::StoreNotice,
            title: "Flash couldn't check your store plugins for 30 days".to_owned(),
            subtitle: "They keep working. Check your connection.".to_owned(),
            icon_key: "storeicon:warning".to_owned(),
            accessory: "Store".to_owned(),
        },
        _ => OwnedStoreRow {
            stable_id: format!("notice:{}", notice.id),
            kind: RecordKind::StoreNotice,
            title: "Store update waiting".to_owned(),
            subtitle: String::new(),
            icon_key: "storeicon:default".to_owned(),
            accessory: "Store".to_owned(),
        },
    }
}
