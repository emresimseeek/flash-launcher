//! Pack-16A plugin construction, lifecycle, and registry wiring extracted from `core::start`
//! and `core::mod`.

use std::path::PathBuf;
use std::sync::Arc;

use super::CoreConfig;
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::plugin::Plugin;
use crate::plugins::calculator::CalculatorPlugin;
use crate::plugins::dev_tester::DevTesterPlugin;
use crate::plugins::files::FilesPlugin;
use crate::plugins::files::browse::FolderBrowsePlugin;
use crate::plugins::files::large::LargeFilesPlugin;
use crate::plugins::git_repos::GitReposPlugin;
use crate::plugins::ssh::SshHostsPlugin;
use crate::plugins::terminals::TerminalResolver;

#[derive(Default, Clone)]
pub(crate) struct Pack16ABuiltins {
    enabled: bool,
    folder_browse: Option<Arc<FolderBrowsePlugin>>,
    large_files: Option<Arc<LargeFilesPlugin>>,
    git_repos: Option<Arc<GitReposPlugin>>,
    ssh_hosts: Option<Arc<SshHostsPlugin>>,
    dev_tester: Option<Arc<DevTesterPlugin>>,
}

impl Pack16ABuiltins {
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn git_repos(&self) -> Option<Arc<GitReposPlugin>> {
        self.git_repos.clone()
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(p) = &self.folder_browse {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.large_files {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.git_repos {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.ssh_hosts {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
        if let Some(p) = &self.dev_tester {
            out.push(Arc::clone(p) as Arc<dyn Plugin>);
        }
    }

    pub(super) fn leave_scope(&self, scope: Scope) {
        match scope {
            Scope::GitRepos => {
                if let Some(git) = &self.git_repos {
                    git.leave_scope();
                }
            }
            Scope::SshHosts => {
                if let Some(ssh) = &self.ssh_hosts {
                    ssh.leave_scope();
                }
            }
            _ => {}
        }
    }

    pub(super) fn leave_other_scopes(&self, entering: Scope) {
        if entering != Scope::GitRepos
            && let Some(git) = &self.git_repos
        {
            git.leave_scope();
        }
        if entering != Scope::SshHosts
            && let Some(ssh) = &self.ssh_hosts
        {
            ssh.leave_scope();
        }
    }

    pub(super) fn set_integration_home(&self, home: PathBuf) {
        if let Some(ssh) = &self.ssh_hosts {
            ssh.set_home_override(home);
        }
    }
}

pub(super) fn build_pack16_a_plugins(
    config: &CoreConfig,
    files: &Arc<FilesPlugin>,
    clock: &Arc<CoreClock>,
    calculator: &Arc<CalculatorPlugin>,
    terminals: &Arc<TerminalResolver>,
) -> Pack16ABuiltins {
    Pack16ABuiltins {
        enabled: config.pack16_a,
        folder_browse: Some(Arc::new(FolderBrowsePlugin::new(
            config.pack16_a,
            Arc::clone(files),
        ))),
        large_files: Some(Arc::new(LargeFilesPlugin::new(
            config.pack16_a,
            Arc::clone(files),
            Arc::clone(clock),
        ))),
        git_repos: Some(Arc::new(GitReposPlugin::new(
            config.pack16_a,
            Arc::clone(files),
            Arc::clone(terminals),
        ))),
        ssh_hosts: Some(Arc::new(SshHostsPlugin::new(
            config.pack16_a,
            config.home_dir.clone(),
            Arc::clone(terminals),
        ))),
        dev_tester: Some(Arc::new(DevTesterPlugin::new(
            config.pack16_a,
            Arc::clone(clock),
            Some(Arc::clone(calculator)),
        ))),
    }
}
