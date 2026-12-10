//! Node.js lookup for the CLI: `FLASH_NODE` (must be absolute), else first `node` on `PATH`.
//! Always passed to `ChainDiscovery` as `setting` so the macOS GUI login-shell probe never runs.

use std::ffi::OsStr;
use std::path::PathBuf;

use flash_plugin_host::discovery::{ChainDiscovery, node_on_path};
use flash_plugin_host::{NodeDiscovery, NodeFound, ProbeRun};
use flash_plugin_protocol::Limits;

/// Resolves the candidate Node.js path from `FLASH_NODE` or `PATH` without probing a login shell.
#[must_use]
pub fn candidate_node(flash_node_env: Option<&OsStr>, path_env: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(raw) = flash_node_env
        && !raw.is_empty()
    {
        let path = PathBuf::from(raw);
        return path.is_absolute().then_some(path);
    }
    node_on_path(path_env)
}

/// Resolves and version-checks Node.js (>= 24.12) using `probe` for `node --version` only.
#[must_use]
pub fn resolve_node(
    flash_node_env: Option<&OsStr>,
    path_env: Option<&OsStr>,
    probe: &dyn ProbeRun,
    limits: &Limits,
) -> NodeFound {
    let Some(candidate) = candidate_node(flash_node_env, path_env) else {
        return NodeFound::NoNode;
    };
    let discovery = ChainDiscovery {
        setting: Some(candidate),
        shell: None,
        path: None,
    };
    discovery.discover(probe, limits)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Duration;

    use flash_testkit::Scratch;

    use super::*;

    struct RecordingProbe {
        calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
        reply: Option<String>,
    }

    impl ProbeRun for RecordingProbe {
        fn run(
            &self,
            program: &Path,
            args: &[&str],
            _timeout: Duration,
            _cap: usize,
        ) -> Option<String> {
            self.calls.lock().unwrap().push((
                program.to_path_buf(),
                args.iter().map(|s| (*s).to_owned()).collect(),
            ));
            self.reply.clone()
        }
    }

    #[test]
    fn resolve_node_uses_setting_and_only_runs_version() {
        let dir = Scratch::new("cli_node", "version_only");
        let fake_node = dir
            .path()
            .join(if cfg!(windows) { "node.exe" } else { "node" });
        std::fs::write(&fake_node, "").unwrap();

        let probe = RecordingProbe {
            calls: Mutex::new(Vec::new()),
            reply: Some("v24.12.0\n".to_owned()),
        };
        let found = resolve_node(
            Some(fake_node.as_os_str()),
            None,
            &probe,
            &Limits::default(),
        );
        assert_eq!(found, NodeFound::Found(fake_node.clone()));
        let calls = probe.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, fake_node);
        assert_eq!(calls[0].1, vec!["--version"]);

        // First node on PATH wins when FLASH_NODE is unset.
        let probe2 = RecordingProbe {
            calls: Mutex::new(Vec::new()),
            reply: Some("v24.22.0\n".to_owned()),
        };
        let found2 = resolve_node(
            None,
            Some(dir.path().as_os_str()),
            &probe2,
            &Limits::default(),
        );
        assert_eq!(found2, NodeFound::Found(fake_node));
        assert_eq!(probe2.calls.lock().unwrap().len(), 1);
    }
}
