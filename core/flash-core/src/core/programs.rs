//! Core entry points for Apple Shortcuts refresh and core-managed program runs.

use std::sync::Arc;

use crate::abi::MAX_APP_STRING_BYTES;
use crate::core::Core;
use crate::error::Error;
#[cfg(test)]
use crate::program_runs::ProgramRunner;
use crate::program_runs::{
    CannedAppleShortcutsRunner, CannedPackagesRunner, CannedShellRunner, ProgramStart,
};

impl Core {
    /// Starts or coalesces an Apple Shortcuts catalog refresh. Returns immediately.
    ///
    /// Returns [`Error::InvalidArgument`] when the core was started without `apple_shortcuts`,
    /// and [`Error::ShuttingDown`] once shutdown has started.
    pub fn refresh_apple_shortcuts(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let Some(plugin) = &self.apple_shortcuts else {
            return Err(Error::InvalidArgument {
                what: "apple_shortcuts",
            });
        };
        plugin.refresh(&self.search, &self.dangling)
    }

    /// Starts the core-managed program for `item_key` on a worker thread and returns its run id.
    ///
    /// Only built-in plugins that override `Plugin::program` can be started here; any other key
    /// returns [`Error::NotFound`]. Once `Ok(run_id)` is returned, one `Event::ProgramDone` with
    /// that `run_id` follows unless shutdown begins first.
    pub fn run_program(&self, item_key: &str) -> Result<u64, Error> {
        self.refuse_when_closing()?;
        if item_key.is_empty() || item_key.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let (plugin, stable_id) = self
            .plugin_of(item_key)
            .map_err(|_| Error::NotFound { what: "program" })?;
        let spec = plugin
            .program(stable_id)
            .ok_or(Error::NotFound { what: "program" })?;
        let plugin_id = plugin.id();
        let plugin_for_done = Arc::clone(plugin);
        let stable_for_done = stable_id.to_owned();
        self.program_runs.start_with_done(ProgramStart {
            plugin: plugin_id,
            item_key,
            spec,
            is_already_running: || self.is_capture_text_busy(plugin_id, stable_id),
            on_done: move |result: &flash_plugin_host::RunResult, duration_ms: u64| {
                plugin_for_done.on_program_done(&stable_for_done, result, duration_ms)
            },
            on_start_failed: |outcome| plugin.on_program_start_failed(stable_id, outcome),
        })
    }

    /// Tells the core which scope the panel now shows: invokes `scope_left` on the previous
    /// scope's plugins (if different) and `scope_entered` on the new scope's plugins. Calling
    /// with the already-shown scope invokes `scope_entered` again as a refresh.
    pub fn scope_shown(&self, scope: crate::abi::Scope) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        self.validate_search_scope(scope)?;
        let prev_raw = self
            .shown_scope
            .swap(scope as u32, std::sync::atomic::Ordering::AcqRel);
        if let Some(prev) = crate::abi::Scope::from_u32(prev_raw)
            && prev != scope
        {
            for plugin in self.plugins.iter() {
                if plugin.scope() == prev {
                    plugin.scope_left(prev);
                }
            }
        }
        if scope == crate::abi::Scope::Calendar {
            self.calendar.scope_opened();
        }
        for plugin in self.plugins.iter() {
            if plugin.scope() == scope {
                plugin.scope_entered(scope);
            }
        }
        if matches!(
            scope,
            crate::abi::Scope::Store
                | crate::abi::Scope::StoreSource
                | crate::abi::Scope::StorePublish
        ) && let Some(store) = &self.store
        {
            store.on_scope_shown(scope, "");
        }
        Ok(())
    }

    /// Deletes every stored shell history row, keeping `[shell] history` unchanged.
    pub fn clear_shell_history(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if let Some(shell) = &self.shell {
            shell.clear_history();
        }
        Ok(())
    }

    /// Returns the `Action::OpenTerminal` that opens `folder` (must be an absolute path) in a new
    /// window of the preferred installed terminal.
    pub fn terminal_open_action(&self, folder: &str) -> Result<crate::Action, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.terminals_enabled {
            return Err(Error::InvalidArgument { what: "terminals" });
        }
        if folder.is_empty()
            || folder.len() > MAX_APP_STRING_BYTES
            || !crate::plugins::terminals::is_safe_terminal_field(folder)
            || !std::path::Path::new(folder).is_absolute()
        {
            return Err(Error::InvalidArgument { what: "folder" });
        }
        let resolver = self
            .terminal_resolver
            .as_ref()
            .ok_or(Error::NotFound { what: "terminal" })?;
        resolver
            .open_terminal_at_folder(folder)
            .ok_or(Error::NotFound { what: "terminal" })
    }

    /// Stops a live program run for `item_key`, if one is running.
    ///
    /// Returns `Ok(())` when no run is currently alive for a valid program key.
    pub fn cancel_program(&self, item_key: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if item_key.is_empty() || item_key.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let (plugin, stable_id) = self
            .plugin_of(item_key)
            .map_err(|_| Error::NotFound { what: "program" })?;
        if self.program_runs.is_running(item_key) {
            self.program_runs.cancel(item_key);
            return Ok(());
        }
        if !plugin.has_program(stable_id) {
            return Err(Error::NotFound { what: "program" });
        }
        Ok(())
    }

    /// Test hook: replaces the Apple Shortcuts runner with an in-memory canned runner serving
    /// `list_bytes`. Must be called before the first refresh.
    pub fn test_set_apple_shortcuts_fake(&self, list_bytes: &[u8]) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let runner = Arc::new(CannedAppleShortcutsRunner::new(list_bytes.to_vec()));
        self.program_runs.set_apple_shortcuts_fake(runner)
    }

    /// Test hook: installs a bytes-only canned shell runner that streams `output` and exits with
    /// `exit_code` without spawning any OS process.
    pub fn test_set_shell_fake(&self, output: &[u8], exit_code: i32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.program_runs
            .set_shell_fake(Arc::new(CannedShellRunner::new(output.to_vec(), exit_code)));
        Ok(())
    }

    /// Test hook: installs a bytes-only canned Homebrew runner and synthetic brew path so tests
    /// never invoke a real `brew` binary.
    pub fn test_set_packages_fake(
        &self,
        formulae: &[u8],
        casks: &[u8],
        installed: &[u8],
        outdated: &[u8],
        op_exit_code: i32,
        op_output: &[u8],
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        self.program_runs
            .set_packages_fake(Arc::new(CannedPackagesRunner::new(
                formulae.to_vec(),
                casks.to_vec(),
                installed.to_vec(),
                outdated.to_vec(),
                op_exit_code,
                op_output.to_vec(),
            )));
        if let Some(packages) = &self.packages {
            packages.set_fake_brew_path(std::path::PathBuf::from("/opt/homebrew/bin/brew"));
        }
        Ok(())
    }

    /// Test hook: parses a JSON payload configuring the canned Homebrew runner.
    pub fn test_set_packages_fake_json(&self, payload: &[u8]) -> Result<(), Error> {
        #[derive(serde::Deserialize)]
        struct Payload {
            #[serde(default)]
            formulae: String,
            #[serde(default)]
            casks: String,
            #[serde(default)]
            installed: String,
            #[serde(default)]
            outdated: String,
            #[serde(default)]
            op_exit_code: i32,
            #[serde(default)]
            op_output: String,
        }
        let parsed: Payload = serde_json::from_slice(payload)
            .map_err(|_| Error::InvalidArgument { what: "payload" })?;
        self.test_set_packages_fake(
            parsed.formulae.as_bytes(),
            parsed.casks.as_bytes(),
            parsed.installed.as_bytes(),
            parsed.outdated.as_bytes(),
            parsed.op_exit_code,
            parsed.op_output.as_bytes(),
        )
    }

    /// Test seam: installs a custom [`ProgramRunner`] before any list refresh has started.
    #[cfg(test)]
    pub(crate) fn test_set_program_runner(
        &self,
        runner: Arc<dyn ProgramRunner>,
    ) -> Result<(), Error> {
        self.program_runs.set_runner_before_list(runner)
    }
}
