//! Pack-16E (Batch 2d) plugin construction and lifecycle wiring extracted from `core::start`.

use std::sync::Arc;

use super::CoreConfig;
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::plugin::Plugin;
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::menu_items::MenuItemRecord;
use crate::plugins::otp::OtpPlugin;
use crate::plugins::shortcut_cheatsheet::ShortcutCheatsheetPlugin;
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack16EBuiltins {
    enabled: bool,
    shortcut_cheatsheet: Option<Arc<ShortcutCheatsheetPlugin>>,
    otp: Option<Arc<OtpPlugin>>,
}

impl Pack16EBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.shortcut_cheatsheet {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.otp {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    pub(super) fn set_menu_items(&self, icon_key: &str, records: &[MenuItemRecord]) -> bool {
        self.shortcut_cheatsheet
            .as_ref()
            .is_some_and(|p| p.set(icon_key, records))
    }

    pub(super) fn leave_scope(&self, scope: Scope) {
        match scope {
            Scope::ShortcutCheatsheet => {
                if let Some(p) = &self.shortcut_cheatsheet {
                    p.leave_scope();
                }
            }
            Scope::Otp => {
                if let Some(p) = &self.otp {
                    p.leave_scope();
                }
            }
            _ => {}
        }
    }

    pub(super) fn leave_other_scopes(&self, entering: Scope) {
        if entering != Scope::ShortcutCheatsheet
            && let Some(p) = &self.shortcut_cheatsheet
        {
            p.leave_scope();
        }
        if entering != Scope::Otp
            && let Some(p) = &self.otp
        {
            p.leave_scope();
        }
    }
}

pub(super) fn build_pack16_e_plugins(
    config: &CoreConfig,
    clock: &Arc<CoreClock>,
    clipboard: &Arc<ClipboardPlugin>,
    search: &Arc<Shared>,
) -> Pack16EBuiltins {
    let home = config.home_dir.clone().or_else(std::env::home_dir);
    Pack16EBuiltins {
        enabled: config.pack16_e,
        shortcut_cheatsheet: Some(Arc::new(ShortcutCheatsheetPlugin::new(config.pack16_e))),
        otp: Some(Arc::new(OtpPlugin::new(
            config.pack16_e,
            &config.data_dir,
            home.as_deref(),
            config.host_services.clone(),
            Arc::clone(clock),
            Arc::clone(clipboard),
            Arc::clone(search),
        ))),
    }
}
