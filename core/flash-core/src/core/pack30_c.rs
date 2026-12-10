//! Pack-30 Batch 3 (`PACK30_C`) plugin construction:
//! Offline Markdown Table/TOC/Links Formatter (`Scope::MarkdownTools`) and
//! Offline IPv4/IPv6 CIDR Subnet Calculator (`Scope::SubnetCalc`).

use std::sync::Arc;

use super::CoreConfig;
use crate::plugin::Plugin;
use crate::plugins::markdown_tools::MarkdownToolsPlugin;
use crate::plugins::subnet_calc::SubnetCalcPlugin;

#[derive(Default, Clone)]
pub(crate) struct Pack30CBuiltins {
    enabled: bool,
    markdown_tools: Option<Arc<MarkdownToolsPlugin>>,
    subnet_calc: Option<Arc<SubnetCalcPlugin>>,
}

impl Pack30CBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.markdown_tools {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.subnet_calc {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }
}

pub(super) fn build_pack30_c_plugins(config: &CoreConfig) -> Pack30CBuiltins {
    let markdown_tools = Arc::new(MarkdownToolsPlugin::new(config.pack30_c));
    let subnet_calc = Arc::new(SubnetCalcPlugin::new(config.pack30_c));
    Pack30CBuiltins {
        enabled: config.pack30_c,
        markdown_tools: Some(markdown_tools),
        subnet_calc: Some(subnet_calc),
    }
}
