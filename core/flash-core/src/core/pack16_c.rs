//! Pack-16 Batch 2b (`PACK16_C`) plugin construction, lifecycle, and test seams:
//! Local Docker Control (`Scope::Docker`) and Paste Stack (`Scope::PasteStack`).

use std::sync::Arc;

use super::CoreConfig;
use crate::abi::Scope;
use crate::plugin::Plugin;
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::docker::DockerPlugin;
use crate::plugins::paste_stack::{PasteStackPlugin, PasteStackState};
use crate::plugins::terminals::TerminalResolver;
use crate::program_runs::ProgramRuns;
use crate::search::Shared;

#[derive(Default, Clone)]
pub(crate) struct Pack16CBuiltins {
    enabled: bool,
    docker: Option<Arc<DockerPlugin>>,
    paste_stack: Option<Arc<PasteStackPlugin>>,
    #[cfg(test)]
    paste_stack_state: Option<Arc<PasteStackState>>,
}

impl Pack16CBuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.docker {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.paste_stack {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    pub(super) fn leave_scope(&self, scope: Scope) {
        if scope == Scope::Docker
            && let Some(docker) = &self.docker
        {
            docker.leave_scope();
        }
    }

    pub(super) fn leave_other_scopes(&self, entering: Scope) {
        if entering != Scope::Docker
            && let Some(docker) = &self.docker
        {
            docker.leave_scope();
        }
    }

    #[cfg(test)]
    pub(crate) fn paste_stack_state(&self) -> Option<&Arc<PasteStackState>> {
        self.paste_stack_state.as_ref()
    }
}

pub(super) fn build_pack16_c_plugins(
    config: &CoreConfig,
    runs: &Arc<ProgramRuns>,
    terminals: &Arc<TerminalResolver>,
    search: &Arc<Shared>,
    clipboard: &Arc<ClipboardPlugin>,
    commands: &Arc<CommandsPlugin>,
) -> Pack16CBuiltins {
    let paste_stack_state = Arc::new(PasteStackState::new(Arc::clone(search)));
    clipboard.attach_paste_stack(Arc::clone(&paste_stack_state));
    commands.attach_paste_stack(Arc::clone(&paste_stack_state));
    let docker = Arc::new(DockerPlugin::new(
        config.pack16_c,
        Arc::clone(runs),
        Arc::clone(terminals),
        Arc::clone(search),
        config.home_dir.clone(),
    ));
    let paste_stack = Arc::new(PasteStackPlugin::new(
        config.pack16_c,
        Arc::clone(&paste_stack_state),
    ));
    Pack16CBuiltins {
        enabled: config.pack16_c,
        docker: Some(docker),
        paste_stack: Some(paste_stack),
        #[cfg(test)]
        paste_stack_state: Some(paste_stack_state),
    }
}

#[cfg(test)]
impl super::Core {
    /// Test seam: swaps the Docker runner for a deterministic in-memory fake.
    pub(crate) fn set_docker_fake(&self, fake: Arc<crate::program_runs::CannedDockerRunner>) {
        self.program_runs.set_docker_fake(fake);
    }

    /// Test seam: accesses the RAM-only paste stack state directly.
    pub(crate) fn paste_stack_state(&self) -> Option<&Arc<PasteStackState>> {
        self.pack16_c.paste_stack_state()
    }
}
