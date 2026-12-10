//! Pack-16G (Batch 2f) Fast Image Tools plugin construction extracted from `core::start`.

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::file_selection::FileSelectionPlugin;
use crate::plugins::image_tools::ImageToolsPlugin;

#[derive(Default, Clone)]
pub(crate) struct Pack16GBuiltins {
    enabled: bool,
    image_tools: Option<Arc<ImageToolsPlugin>>,
}

impl Pack16GBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.image_tools {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack16_g_plugins(
    config: &CoreConfig,
    file_selection: &Arc<FileSelectionPlugin>,
    clipboard: &Arc<ClipboardPlugin>,
) -> Pack16GBuiltins {
    let home = config.home_dir.clone().or_else(std::env::home_dir);
    Pack16GBuiltins {
        enabled: config.pack16_g,
        image_tools: Some(Arc::new(ImageToolsPlugin::new(
            config.pack16_g,
            Arc::clone(file_selection),
            Arc::clone(clipboard),
            home,
        ))),
    }
}
