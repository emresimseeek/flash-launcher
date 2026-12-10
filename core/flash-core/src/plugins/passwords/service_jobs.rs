//! Background CLI job runners for 1Password (`op`) and Bitwarden (`bw`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop, SecretBytes};
use tracing::info;

use crate::abi::{SecretKind, SecretOutcome, SecretReady, VaultState, VaultStatus};
use crate::notice::Notice;

use super::Provider;
use super::bitwarden::{self, BW_QUICK_DEADLINE, BW_UNLOCK_DEADLINE, BwErrorKind, BwStatus};
use super::onepassword::{self, OP_APPROVAL_DEADLINE, OP_QUICK_DEADLINE, OpErrorKind};
use super::service::{BitwardenSession, Passwords, SecretRequest, lock};
use super::view::{PasswordCatalog, StatusAction, StatusRow};
use super::words;

impl Passwords {
    pub(super) fn resolve_program(&self, provider: Provider) -> Option<PathBuf> {
        let cached = {
            let g = lock(&self.inner);
            let q = match provider {
                Provider::OnePassword => &g.op_queue,
                Provider::Bitwarden => &g.bw_queue,
            };
            if let Some(ov) = &q.override_program {
                return Some(ov.clone());
            }
            q.cached_program.clone()
        };
        if cached.is_some() {
            return cached;
        }
        let found = match provider {
            Provider::OnePassword => onepassword::find_op_cli(),
            Provider::Bitwarden => bitwarden::find_bw_cli(),
        };
        if let Some(path) = &found {
            let mut g = lock(&self.inner);
            g.queue_mut(provider).cached_program = Some(path.clone());
        }
        found
    }

    pub(super) fn clear_cached_program(&self, provider: Provider) {
        lock(&self.inner).queue_mut(provider).cached_program = None;
    }

    pub(super) fn execute_provider(&self, provider: Provider, spec: &RunSpec) -> RunResult {
        let stop = Arc::new(RunStop::new());
        {
            let mut g = lock(&self.inner);
            g.queue_mut(provider).active_stop = Some(Arc::clone(&stop));
        }
        self.runs.register_stop(&stop);
        let result = self.runs.execute_sync(spec, &stop);
        self.runs.unregister_stop(&stop);
        {
            let mut g = lock(&self.inner);
            let q = g.queue_mut(provider);
            if q.active_stop
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &stop))
            {
                q.active_stop = None;
            }
        }
        if result.outcome == RunOutcome::NotStarted {
            self.clear_cached_program(provider);
        }
        result
    }

    pub(super) fn do_load_op(&self) {
        let Some(program) = self.resolve_program(Provider::OnePassword) else {
            self.publish_status(
                Provider::OnePassword,
                StatusRow {
                    title: words::cli_not_found(Provider::OnePassword).to_owned(),
                    action: StatusAction::OpenUrl(words::OP_INSTALL_URL),
                },
            );
            return;
        };
        let acc_res =
            self.execute_provider(Provider::OnePassword, &onepassword::accounts_spec(&program));
        let Some(accounts) = self.handle_op_accounts_result(&acc_res) else {
            return;
        };
        if accounts.is_empty() {
            self.publish_status(
                Provider::OnePassword,
                StatusRow {
                    title: words::OP_NO_ACCOUNTS.to_owned(),
                    action: StatusAction::OpenUrl(words::MAC_PRIVACY_URL),
                },
            );
            return;
        }
        info!(
            target: "flash::core",
            core_id = self.core_id,
            accounts = accounts.len(),
            "1Password accounts listed"
        );
        self.load_op_account_items(&program, &accounts);
    }

    fn load_op_account_items(&self, program: &Path, accounts: &[String]) {
        let mut all_items = Vec::new();
        let mut status: Option<StatusRow> = None;
        for (idx, account_id) in accounts.iter().enumerate() {
            if self.is_closing.load(Ordering::Acquire) {
                return;
            }
            let res = self.execute_provider(
                Provider::OnePassword,
                &onepassword::list_spec(program, account_id),
            );
            match res.outcome {
                RunOutcome::Exited(0) => {
                    if let Ok((mut items, skipped)) =
                        onepassword::parse_items(account_id, res.secret_output.as_bytes())
                    {
                        info!(
                            target: "flash::core",
                            core_id = self.core_id,
                            account_index = idx,
                            items = items.len(),
                            skipped,
                            "1Password account items listed"
                        );
                        all_items.append(&mut items);
                        self.store_catalog(
                            Provider::OnePassword,
                            PasswordCatalog::build(
                                Provider::OnePassword,
                                status.clone(),
                                all_items.clone(),
                            ),
                        );
                        self.search.mark_stale();
                    } else {
                        info!(
                            target: "flash::core",
                            core_id = self.core_id,
                            account_index = idx,
                            "1Password account list failed to parse"
                        );
                        status = Some(StatusRow {
                            title: words::list_parse_failed(Provider::OnePassword).to_owned(),
                            action: StatusAction::Retry,
                        });
                    }
                }
                RunOutcome::OutputCapped => {
                    status = Some(StatusRow {
                        title: words::list_capped(Provider::OnePassword).to_owned(),
                        action: StatusAction::None,
                    });
                }
                RunOutcome::TimedOut => {
                    status = Some(StatusRow {
                        title: words::timed_out(Provider::OnePassword, OP_APPROVAL_DEADLINE),
                        action: StatusAction::Retry,
                    });
                }
                RunOutcome::Cancelled => return,
                RunOutcome::NotStarted => {
                    status = Some(StatusRow {
                        title: words::cli_not_found(Provider::OnePassword).to_owned(),
                        action: StatusAction::OpenUrl(words::OP_INSTALL_URL),
                    });
                    break;
                }
                RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                    status = Some(op_list_error_row(res.stderr.as_bytes()));
                }
            }
        }
        self.store_catalog(
            Provider::OnePassword,
            PasswordCatalog::build(Provider::OnePassword, status, all_items),
        );
        self.search.mark_stale();
    }

    fn handle_op_accounts_result(&self, res: &RunResult) -> Option<Vec<String>> {
        match res.outcome {
            RunOutcome::Exited(0) => {
                if let Ok((accounts, _skipped)) =
                    onepassword::parse_accounts(res.secret_output.as_bytes())
                {
                    Some(accounts)
                } else {
                    self.publish_status(
                        Provider::OnePassword,
                        StatusRow {
                            title: words::list_parse_failed(Provider::OnePassword).to_owned(),
                            action: StatusAction::Retry,
                        },
                    );
                    None
                }
            }
            RunOutcome::TimedOut => {
                self.publish_status(
                    Provider::OnePassword,
                    StatusRow {
                        title: words::timed_out(Provider::OnePassword, OP_QUICK_DEADLINE),
                        action: StatusAction::Retry,
                    },
                );
                None
            }
            RunOutcome::NotStarted => {
                self.publish_status(
                    Provider::OnePassword,
                    StatusRow {
                        title: words::cli_not_found(Provider::OnePassword).to_owned(),
                        action: StatusAction::OpenUrl(words::OP_INSTALL_URL),
                    },
                );
                None
            }
            RunOutcome::Cancelled => None,
            RunOutcome::OutputCapped | RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                self.publish_status(
                    Provider::OnePassword,
                    op_list_error_row(res.stderr.as_bytes()),
                );
                None
            }
        }
    }

    pub(super) fn do_load_bw_status(&self) {
        let Some(program) = self.resolve_program(Provider::Bitwarden) else {
            self.publish_status(
                Provider::Bitwarden,
                StatusRow {
                    title: words::cli_not_found(Provider::Bitwarden).to_owned(),
                    action: StatusAction::OpenUrl(words::BW_INSTALL_URL),
                },
            );
            return;
        };
        let res = self.execute_provider(Provider::Bitwarden, &bitwarden::status_spec(&program));
        let row = match res.outcome {
            RunOutcome::Exited(0) => match bitwarden::parse_status(res.secret_output.as_bytes()) {
                Ok(BwStatus::Unauthenticated) => StatusRow {
                    title: words::BW_NOT_SIGNED_IN.to_owned(),
                    action: StatusAction::CopyLoginCommand,
                },
                Ok(BwStatus::Locked | BwStatus::Unlocked) => StatusRow {
                    title: words::BW_LOCKED.to_owned(),
                    action: StatusAction::AskMasterPassword,
                },
                Err(()) => StatusRow {
                    title: words::list_parse_failed(Provider::Bitwarden).to_owned(),
                    action: StatusAction::Retry,
                },
            },
            RunOutcome::TimedOut => StatusRow {
                title: words::timed_out(Provider::Bitwarden, BW_QUICK_DEADLINE),
                action: StatusAction::Retry,
            },
            RunOutcome::NotStarted => StatusRow {
                title: words::cli_not_found(Provider::Bitwarden).to_owned(),
                action: StatusAction::OpenUrl(words::BW_INSTALL_URL),
            },
            RunOutcome::Cancelled => return,
            RunOutcome::OutputCapped | RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                StatusRow {
                    title: words::list_failed(Provider::Bitwarden, res.stderr.as_bytes()),
                    action: StatusAction::Retry,
                }
            }
        };
        self.publish_status(Provider::Bitwarden, row);
    }

    pub(super) fn do_unlock_bw(&self, run_id: u64, master: SecretBytes) {
        let Some(program) = self.resolve_program(Provider::Bitwarden) else {
            lock(&self.inner).bw_unlock_in_flight = false;
            self.post_vault_state(VaultState {
                status: VaultStatus::Locked,
                run_id,
                message: words::cli_not_found(Provider::Bitwarden).to_owned(),
                lock_after_ms: 0,
            });
            return;
        };
        let spec = bitwarden::unlock_spec(&program, master);
        let mut res = self.execute_provider(Provider::Bitwarden, &spec);
        drop(spec);
        lock(&self.inner).bw_unlock_in_flight = false;

        match res.outcome {
            RunOutcome::Exited(0) => {
                res.secret_output.trim_one_trailing_newline();
                if res.secret_output.is_empty() {
                    self.post_vault_state(VaultState {
                        status: VaultStatus::Locked,
                        run_id,
                        message: words::unlock_failed(res.stderr.as_bytes()),
                        lock_after_ms: 0,
                    });
                    return;
                }
                let lock_after_ms = {
                    let mut g = lock(&self.inner);
                    let mins = u64::from(g.bw_cfg.lock_after_min);
                    let ms = mins.saturating_mul(60_000);
                    let lock_at = self
                        .clock
                        .now_ms()
                        .saturating_add(i64::try_from(ms).unwrap_or(i64::MAX));
                    g.bw_session = Some(BitwardenSession {
                        key: std::mem::take(&mut res.secret_output),
                        lock_at_ms: lock_at,
                    });
                    ms
                };
                self.post_vault_state(VaultState {
                    status: VaultStatus::Unlocked,
                    run_id,
                    message: String::new(),
                    lock_after_ms,
                });
                self.do_load_bw_items(true);
            }
            RunOutcome::TimedOut => {
                self.post_vault_state(VaultState {
                    status: VaultStatus::Locked,
                    run_id,
                    message: words::timed_out(Provider::Bitwarden, BW_UNLOCK_DEADLINE),
                    lock_after_ms: 0,
                });
            }
            RunOutcome::Cancelled => {
                self.post_vault_state(VaultState {
                    status: VaultStatus::Locked,
                    run_id,
                    message: String::new(),
                    lock_after_ms: 0,
                });
            }
            RunOutcome::NotStarted => {
                self.post_vault_state(VaultState {
                    status: VaultStatus::Locked,
                    run_id,
                    message: words::cli_not_found(Provider::Bitwarden).to_owned(),
                    lock_after_ms: 0,
                });
            }
            RunOutcome::OutputCapped | RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                let message = match bitwarden::classify_bw_error(res.stderr.as_bytes()) {
                    BwErrorKind::WrongMasterPassword => words::BW_WRONG_MASTER.to_owned(),
                    _ => words::unlock_failed(res.stderr.as_bytes()),
                };
                self.post_vault_state(VaultState {
                    status: VaultStatus::Locked,
                    run_id,
                    message,
                    lock_after_ms: 0,
                });
            }
        }
    }

    pub(super) fn do_load_bw_items(&self, sync_first: bool) {
        let Some(program) = self.resolve_program(Provider::Bitwarden) else {
            self.publish_status(
                Provider::Bitwarden,
                StatusRow {
                    title: words::cli_not_found(Provider::Bitwarden).to_owned(),
                    action: StatusAction::OpenUrl(words::BW_INSTALL_URL),
                },
            );
            return;
        };
        let mut sync_warning: Option<StatusRow> = None;
        if sync_first {
            let Some(session) = self.clone_bw_session_and_bump_deadline() else {
                return;
            };
            let sync_res = self.execute_provider(
                Provider::Bitwarden,
                &bitwarden::sync_spec(&program, session),
            );
            if sync_res.outcome == RunOutcome::Cancelled {
                return;
            }
            if sync_res.outcome != RunOutcome::Exited(0) {
                sync_warning = Some(StatusRow {
                    title: words::BW_SYNC_FAILED.to_owned(),
                    action: StatusAction::None,
                });
            }
        }
        let Some(session) = self.clone_bw_session_and_bump_deadline() else {
            return;
        };
        let res = self.execute_provider(
            Provider::Bitwarden,
            &bitwarden::list_spec(&program, session),
        );
        match res.outcome {
            RunOutcome::Exited(0) => {
                if let Ok((items, skipped)) = bitwarden::parse_items(res.secret_output.as_bytes()) {
                    info!(
                        target: "flash::core",
                        core_id = self.core_id,
                        items = items.len(),
                        skipped,
                        "Bitwarden items listed"
                    );
                    self.store_catalog(
                        Provider::Bitwarden,
                        PasswordCatalog::build(Provider::Bitwarden, sync_warning, items),
                    );
                    self.search.mark_stale();
                } else {
                    self.publish_status(
                        Provider::Bitwarden,
                        StatusRow {
                            title: words::list_parse_failed(Provider::Bitwarden).to_owned(),
                            action: StatusAction::Retry,
                        },
                    );
                }
            }
            RunOutcome::OutputCapped => {
                self.publish_status(
                    Provider::Bitwarden,
                    StatusRow {
                        title: words::list_capped(Provider::Bitwarden).to_owned(),
                        action: StatusAction::None,
                    },
                );
            }
            RunOutcome::TimedOut => {
                self.publish_status(
                    Provider::Bitwarden,
                    StatusRow {
                        title: words::timed_out(Provider::Bitwarden, BW_UNLOCK_DEADLINE),
                        action: StatusAction::Retry,
                    },
                );
            }
            RunOutcome::Cancelled => {}
            RunOutcome::NotStarted => {
                self.publish_status(
                    Provider::Bitwarden,
                    StatusRow {
                        title: words::cli_not_found(Provider::Bitwarden).to_owned(),
                        action: StatusAction::OpenUrl(words::BW_INSTALL_URL),
                    },
                );
            }
            RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                self.publish_status(
                    Provider::Bitwarden,
                    StatusRow {
                        title: words::list_failed(Provider::Bitwarden, res.stderr.as_bytes()),
                        action: StatusAction::Retry,
                    },
                );
            }
        }
    }

    pub(super) fn do_lock_bw(&self) {
        let Some(program) = self.resolve_program(Provider::Bitwarden) else {
            return;
        };
        let _ = self.execute_provider(
            Provider::Bitwarden,
            &bitwarden::lock_spec(&program, BW_QUICK_DEADLINE),
        );
    }

    pub(super) fn do_fetch_secret(&self, run_id: u64, req: &SecretRequest) {
        let Some(program) = self.resolve_program(req.provider) else {
            self.post_secret_failed(
                run_id,
                req.kind,
                words::cli_not_found(req.provider).to_owned(),
            );
            return;
        };
        let Some((spec, deadline)) = self.build_secret_spec(&program, run_id, req) else {
            return;
        };
        let mut res = self.execute_provider(req.provider, &spec);
        self.finish_fetch_secret(run_id, req, deadline, &mut res);
    }

    fn build_secret_spec(
        &self,
        program: &Path,
        run_id: u64,
        req: &SecretRequest,
    ) -> Option<(RunSpec, std::time::Duration)> {
        match req.provider {
            Provider::OnePassword => {
                let spec = match req.kind {
                    SecretKind::Password => onepassword::password_spec(
                        program,
                        &req.account_id,
                        &req.vault_id,
                        &req.item_id,
                    ),
                    SecretKind::OneTimeCode => {
                        onepassword::otp_spec(program, &req.account_id, &req.vault_id, &req.item_id)
                    }
                };
                Some((spec, OP_APPROVAL_DEADLINE))
            }
            Provider::Bitwarden => {
                let Some(session) = self.clone_bw_session_and_bump_deadline() else {
                    self.post_secret_failed(run_id, req.kind, words::BW_LOCKED.to_owned());
                    return None;
                };
                let spec = match req.kind {
                    SecretKind::Password => {
                        bitwarden::password_spec(program, session, &req.item_id)
                    }
                    SecretKind::OneTimeCode => bitwarden::otp_spec(program, session, &req.item_id),
                };
                Some((spec, BW_QUICK_DEADLINE))
            }
        }
    }

    fn finish_fetch_secret(
        &self,
        run_id: u64,
        req: &SecretRequest,
        deadline: std::time::Duration,
        res: &mut RunResult,
    ) {
        match res.outcome {
            RunOutcome::Exited(0) => {
                res.secret_output.trim_one_trailing_newline();
                if res.secret_output.is_empty() {
                    self.post_secret_failed(
                        run_id,
                        req.kind,
                        words::empty_secret(req.kind).to_owned(),
                    );
                    return;
                }
                if std::str::from_utf8(res.secret_output.as_bytes()).is_err() {
                    self.post_secret_failed(
                        run_id,
                        req.kind,
                        words::non_utf8_secret(req.kind).to_owned(),
                    );
                    return;
                }
                let clear_after_ms = {
                    let g = lock(&self.inner);
                    g.cfg(req.provider).clear_after_s.saturating_mul(1000)
                };
                if !self.is_closing.load(Ordering::Acquire) {
                    self.search.post(Notice::SecretReady(SecretReady {
                        outcome: SecretOutcome::Copied,
                        run_id,
                        secret: std::mem::take(&mut res.secret_output),
                        message: String::new(),
                        kind: req.kind,
                        clear_after_ms,
                    }));
                }
            }
            RunOutcome::TimedOut => {
                self.post_secret_failed(run_id, req.kind, words::timed_out(req.provider, deadline));
            }
            RunOutcome::Cancelled => {
                self.post_secret_failed(run_id, req.kind, words::CANCELLED.to_owned());
            }
            RunOutcome::NotStarted => {
                self.post_secret_failed(
                    run_id,
                    req.kind,
                    words::cli_not_found(req.provider).to_owned(),
                );
            }
            RunOutcome::OutputCapped | RunOutcome::Exited(_) | RunOutcome::Signalled(_) => {
                self.post_secret_failed(
                    run_id,
                    req.kind,
                    secret_error_message(req.provider, req.kind, res.stderr.as_bytes()),
                );
            }
        }
    }

    fn clone_bw_session_and_bump_deadline(&self) -> Option<SecretBytes> {
        let mut g = lock(&self.inner);
        let mins = u64::from(g.bw_cfg.lock_after_min);
        let ms = mins.saturating_mul(60_000);
        let next_lock_at = self
            .clock
            .now_ms()
            .saturating_add(i64::try_from(ms).unwrap_or(i64::MAX));
        let session = g.bw_session.as_mut()?;
        session.lock_at_ms = next_lock_at;
        Some(SecretBytes::from_slice(session.key.as_bytes()))
    }

    pub(super) fn publish_status(&self, provider: Provider, row: StatusRow) {
        self.store_catalog(provider, PasswordCatalog::empty(provider, Some(row)));
        self.search.mark_stale();
    }

    pub(super) fn post_secret_failed(&self, run_id: u64, kind: SecretKind, message: String) {
        if !self.is_closing.load(Ordering::Acquire) {
            self.search.post(Notice::SecretReady(SecretReady {
                outcome: SecretOutcome::Failed,
                run_id,
                secret: SecretBytes::default(),
                message,
                kind,
                clear_after_ms: 0,
            }));
        }
    }

    pub(super) fn post_vault_state(&self, state: VaultState) {
        if !self.is_closing.load(Ordering::Acquire) {
            self.search.post(Notice::VaultState(state));
        }
    }
}

fn secret_error_message(provider: Provider, kind: SecretKind, stderr: &[u8]) -> String {
    match provider {
        Provider::OnePassword => match onepassword::classify_op_error(stderr) {
            OpErrorKind::NotReachable => words::OP_NOT_REACHABLE.to_owned(),
            OpErrorKind::NotApproved => words::OP_NOT_APPROVED.to_owned(),
            OpErrorKind::NoOtp => words::empty_secret(SecretKind::OneTimeCode).to_owned(),
            OpErrorKind::NoAccounts => words::OP_NO_ACCOUNTS.to_owned(),
            OpErrorKind::Other => words::copy_failed(kind, stderr),
        },
        Provider::Bitwarden => match bitwarden::classify_bw_error(stderr) {
            BwErrorKind::NoPremium => words::BW_NO_PREMIUM.to_owned(),
            BwErrorKind::Locked => words::BW_LOCKED.to_owned(),
            BwErrorKind::NotFound => words::empty_secret(kind).to_owned(),
            BwErrorKind::WrongMasterPassword | BwErrorKind::NotSignedIn | BwErrorKind::Other => {
                words::copy_failed(kind, stderr)
            }
        },
    }
}

fn op_list_error_row(stderr: &[u8]) -> StatusRow {
    match onepassword::classify_op_error(stderr) {
        OpErrorKind::NoAccounts => StatusRow {
            title: words::OP_NO_ACCOUNTS.to_owned(),
            action: StatusAction::OpenUrl(words::MAC_PRIVACY_URL),
        },
        OpErrorKind::NotReachable => StatusRow {
            title: words::OP_NOT_REACHABLE.to_owned(),
            action: StatusAction::None,
        },
        OpErrorKind::NotApproved => StatusRow {
            title: words::OP_NOT_APPROVED.to_owned(),
            action: StatusAction::Retry,
        },
        OpErrorKind::NoOtp | OpErrorKind::Other => StatusRow {
            title: words::list_failed(Provider::OnePassword, stderr),
            action: StatusAction::Retry,
        },
    }
}
