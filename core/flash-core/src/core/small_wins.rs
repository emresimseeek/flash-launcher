//! Small-wins plugin construction and registry wiring extracted from `core::start`.

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::bangs::BangsPlugin;
use crate::plugins::files::FilesPlugin;
use crate::plugins::files::recent::RecentFilesPlugin;
use crate::plugins::quicklinks::QuicklinksPlugin;
use crate::shortcuts::Shortcuts;

#[derive(Default)]
pub(super) struct SmallWinsBuiltins {
    pub(super) bangs: Option<Arc<BangsPlugin>>,
    pub(super) recent_files: Option<Arc<RecentFilesPlugin>>,
}

impl SmallWinsBuiltins {
    pub(super) fn attach_shortcuts(&self, shortcuts: Arc<Shortcuts>) {
        if let Some(bangs) = &self.bangs {
            bangs.attach_shortcuts(shortcuts);
        }
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(bangs) = &self.bangs {
            out.push(Arc::clone(bangs) as Arc<dyn Plugin>);
        }
        if let Some(recent_files) = &self.recent_files {
            out.push(Arc::clone(recent_files) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_small_wins_plugins(
    config: &CoreConfig,
    quicklinks: &Arc<QuicklinksPlugin>,
    files: &Arc<FilesPlugin>,
) -> SmallWinsBuiltins {
    SmallWinsBuiltins {
        bangs: Some(Arc::new(BangsPlugin::new(
            config.small_wins,
            config.web_panel,
            Some(Arc::clone(quicklinks)),
            None,
        ))),
        recent_files: Some(Arc::new(RecentFilesPlugin::new(
            config.small_wins,
            Arc::clone(files),
        ))),
    }
}
