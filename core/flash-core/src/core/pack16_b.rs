//! Pack-16B (Batch 2a) plugin construction and registry wiring extracted from `core::start`.

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::file_selection::FileSelectionPlugin;
use crate::plugins::files::FilesPlugin;
use crate::plugins::files::batch_rename::BatchRenamePlugin;
use crate::plugins::files::buffer_plugin::FileBufferPlugin;
use crate::plugins::files::buffer_state::FileBufferState;
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack16BBuiltins {
    enabled: bool,
    file_buffer: Option<Arc<FileBufferPlugin>>,
    batch_rename: Option<Arc<BatchRenamePlugin>>,
}

impl Pack16BBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.file_buffer {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.batch_rename {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack16_b_plugins(
    config: &CoreConfig,
    files: &Arc<FilesPlugin>,
    file_selection: &Arc<FileSelectionPlugin>,
    search: &Arc<Shared>,
) -> Pack16BBuiltins {
    let buffer = Arc::new(FileBufferState::new(Some(Arc::clone(search))));
    if config.pack16_b {
        files.attach_buffer(Arc::clone(&buffer));
        file_selection.attach_buffer(Arc::clone(&buffer));
    }
    let home = config.home_dir.clone().or_else(std::env::home_dir);
    Pack16BBuiltins {
        enabled: config.pack16_b,
        file_buffer: Some(Arc::new(FileBufferPlugin::new(
            config.pack16_b,
            Arc::clone(&buffer),
            Arc::clone(files),
        ))),
        batch_rename: Some(Arc::new(BatchRenamePlugin::new(
            config.pack16_b,
            buffer,
            home,
        ))),
    }
}
