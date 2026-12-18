//! JSON command handlers for workspace diffs, git worktrees, skills, automations, presence,
//! and driver availability (`diff_*`, `worktree_*`, `skills_*`, `automation_*`, `presence_get`,
//! `driver_status`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_agents::{
    AgentAutomation, AgentProject, AgentRun, AgentThread, ApprovalPolicy, DriverKind,
    InteractionMode, MissPolicy, ReasoningEffort, RunStatus, ScheduleKind, allocate_id,
    append_project_memory, check_apply_patch, compute_next_run_ms, diff_file, diff_summary,
    discover_skills, is_dirty, load_skill_body, scrubbed_env_keys_from_current,
    validate_automation_policy,
};
use flash_ai::{AiProviderKind, detect_cli_provider};
use flash_plugin_host::program::{Capture, RunOutcome, RunSpec, RunStop, run as run_program};
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{automation_to_row, map_agent_err, opt_str, require_str, run_to_row, to_json};
use super::{AgentsService, commit_op, emit_agents_changed_force};

const GIT_COMMIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

impl AgentsService {
    pub(super) fn op_thread_promote_from_chat(&self, v: &JsonValue) -> Result<String, Error> {
        let chat_id = require_str(v, "chat_id")?;
        let project_id = require_str(v, "project_id")?;
        let ai_svc = lock(&self.inner)
            .ai
            .clone()
            .ok_or(Error::NotFound { what: "ai service" })?;
        let (title, _provider, model, messages) = ai_svc.chat_transcript_for_promote(chat_id)?;
        let create_req = json!({
            "project_id": project_id,
            "title": title,
            "model": opt_str(v, "model").unwrap_or(&model),
            "worktree_mode": opt_str(v, "worktree_mode"),
            "driver": opt_str(v, "driver"),
        });
        let created_raw = self.op_thread_create(&create_req)?;
        let created_val: JsonValue = serde_json::from_str(&created_raw).unwrap_or_default();
        let thread_id = created_val
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .to_owned();

        // Seed promoted AI transcript as a completed context run so follow-up runs inherit it.
        if !thread_id.is_empty() && !messages.is_empty() {
            let now = self.clock.now_ms();
            let mut transcript = String::new();
            for (role, content) in &messages {
                transcript.push_str(role);
                transcript.push_str(": ");
                transcript.push_str(content);
                transcript.push_str("\n\n");
            }
            let seed_run = AgentRun {
                id: allocate_id("run"),
                thread_id: thread_id.clone(),
                driver: DriverKind::Native,
                model,
                interaction_mode: InteractionMode::Default,
                reasoning_effort: ReasoningEffort::Medium,
                status: RunStatus::Completed,
                prompt: format!("Promoted from AI Chat: {title}"),
                error_message: None,
                input_tokens: 0,
                output_tokens: 0,
                started_at_ms: now,
                finished_at_ms: Some(now),
            };
            let (writer, shared) = {
                let mut g = lock(&self.inner);
                g.live_text.insert(seed_run.id.clone(), transcript);
                g.runs.push(seed_run.clone());
                (g.writer.clone(), g.shared.clone())
            };
            commit_op(writer, WriteOp::AgentRunPut(run_to_row(&seed_run)))?;
            emit_agents_changed_force(shared.as_ref());
        }
        Ok(created_raw)
    }

    pub(super) fn op_project_memory_get(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        validate_safe_project_segment(project_id)?;
        let exists = lock(&self.inner)
            .projects
            .iter()
            .any(|p| p.id == project_id);
        if !exists {
            return Err(Error::NotFound {
                what: "agent project",
            });
        }
        let path = self
            .data_dir
            .join("agents")
            .join("projects")
            .join(project_id)
            .join("memory.md");
        let content = std::fs::read_to_string(&path).unwrap_or_default();
        to_json(&json!({ "project_id": project_id, "content": content }))
    }

    pub(super) fn op_project_memory_save(&self, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        validate_safe_project_segment(project_id)?;
        let exists = lock(&self.inner)
            .projects
            .iter()
            .any(|p| p.id == project_id);
        if !exists {
            return Err(Error::NotFound {
                what: "agent project",
            });
        }
        let append = v
            .get("append")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let content = v
            .get("content")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument { what: "content" })?;
        let saved = if append {
            let _ = append_project_memory(&self.data_dir, project_id, content)
                .map_err(|e| map_agent_err(&e))?;
            let path = self
                .data_dir
                .join("agents")
                .join("projects")
                .join(project_id)
                .join("memory.md");
            std::fs::read_to_string(&path).unwrap_or_default()
        } else {
            let dir = self
                .data_dir
                .join("agents")
                .join("projects")
                .join(project_id);
            std::fs::create_dir_all(&dir).map_err(|source| Error::Io {
                context: "creating project memory directory",
                source,
            })?;
            let clamped: String = content
                .chars()
                .take(flash_agents::MAX_PROJECT_MEMORY_BYTES)
                .collect();
            std::fs::write(dir.join("memory.md"), &clamped).map_err(|source| Error::Io {
                context: "writing project memory",
                source,
            })?;
            clamped
        };
        to_json(&json!({ "project_id": project_id, "content": saved }))
    }

    pub(super) fn op_diff_summary(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let val = self.remote_call_json(
                &env_id,
                &json!({ "op": "diff_summary", "thread_id": remote_tid }),
            )?;
            return to_json(&val);
        }
        let (thread, project) = self.find_thread_and_project(thread_id)?;
        let summary = Self::compute_thread_diff_summary(&thread, project.as_ref())?;
        to_json(&summary)
    }

    pub(super) fn op_diff_file(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let path = require_str(v, "path")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let val = self.remote_call_json(
                &env_id,
                &json!({ "op": "diff_file", "thread_id": remote_tid, "path": path }),
            )?;
            return to_json(&val);
        }
        let (thread, project) = self.find_thread_and_project(thread_id)?;
        let root = thread
            .worktree_path
            .as_deref()
            .or_else(|| project.as_ref().map(|p| p.root_path.as_str()))
            .ok_or(Error::NotFound {
                what: "agent workspace",
            })?;
        let stop = RunStop::new();
        let file_diff = diff_file(Path::new(root), path, thread.base_commit.as_deref(), &stop)
            .map_err(|e| map_agent_err(&e))?;
        to_json(&file_diff)
    }

    pub(super) fn op_worktree_commit(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let message = require_str(v, "message")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let val = self.remote_call_json(
                &env_id,
                &json!({ "op": "worktree_commit", "thread_id": remote_tid, "message": message }),
            )?;
            return to_json(&val);
        }
        let (thread, project) = self.find_thread_and_project(thread_id)?;
        let root = thread
            .worktree_path
            .as_deref()
            .or_else(|| project.as_ref().map(|p| p.root_path.as_str()))
            .ok_or(Error::NotFound {
                what: "agent workspace",
            })?;
        let stop = RunStop::new();
        let add_out = run_git_cmd(Path::new(root), &["add", "-A"], "agents.git.add", &stop);
        if !matches!(add_out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "git add exited non-zero".to_owned(),
            });
        }
        let commit_out = run_git_cmd(
            Path::new(root),
            &["commit", "-m", message],
            "agents.git.commit",
            &stop,
        );
        if !matches!(commit_out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::InvalidArgument {
                what: "git commit failed (nothing to commit or hook refused)",
            });
        }
        let sha_out = run_git_cmd(
            Path::new(root),
            &["rev-parse", "HEAD"],
            "agents.git.rev_parse",
            &stop,
        );
        let commit_sha = if matches!(sha_out.outcome, RunOutcome::Exited(0)) {
            String::from_utf8_lossy(&sha_out.output).trim().to_owned()
        } else {
            String::new()
        };
        emit_agents_changed_force(lock(&self.inner).shared.as_ref());
        to_json(&json!({ "ok": true, "commit": commit_sha }))
    }

    pub(super) fn op_worktree_discard(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let val = self.remote_call_json(
                &env_id,
                &json!({ "op": "worktree_discard", "thread_id": remote_tid }),
            )?;
            return to_json(&val);
        }
        let (thread, project) = self.find_thread_and_project(thread_id)?;
        let root = thread
            .worktree_path
            .as_deref()
            .or_else(|| project.as_ref().map(|p| p.root_path.as_str()))
            .ok_or(Error::NotFound {
                what: "agent workspace",
            })?;
        let stop = RunStop::new();
        let reset_out = run_git_cmd(
            Path::new(root),
            &["reset", "--hard", "HEAD"],
            "agents.git.reset",
            &stop,
        );
        if !matches!(reset_out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "git reset failed".to_owned(),
            });
        }
        let clean_out = run_git_cmd(
            Path::new(root),
            &["clean", "-fd"],
            "agents.git.clean",
            &stop,
        );
        if !matches!(clean_out.outcome, RunOutcome::Exited(0)) {
            return Err(Error::Internal {
                message: "git clean failed".to_owned(),
            });
        }
        let dirty = is_dirty(Path::new(root), &stop).map_err(|e| map_agent_err(&e))?;
        emit_agents_changed_force(lock(&self.inner).shared.as_ref());
        to_json(&json!({ "ok": !dirty, "dirty": dirty }))
    }

    pub(super) fn op_worktree_apply_patch_check(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let patch = v
            .get("patch")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::InvalidArgument { what: "patch" })?;
        let (thread, project) = self.find_thread_and_project(thread_id)?;
        let root = thread
            .worktree_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                project
                    .as_ref()
                    .filter(|p| {
                        p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
                            && !p.root_path.trim().is_empty()
                    })
                    .map(|p| p.root_path.as_str())
            })
            .ok_or(Error::NotFound {
                what: "agent workspace",
            })?;
        let stop = RunStop::new();
        let applies_cleanly =
            check_apply_patch(Path::new(root), patch, &stop).map_err(|e| map_agent_err(&e))?;
        to_json(&json!({ "applies_cleanly": applies_cleanly }))
    }

    pub(super) fn op_skills_list(&self, v: &JsonValue) -> Result<String, Error> {
        let project_root = opt_str(v, "project_id").and_then(|pid| {
            lock(&self.inner)
                .projects
                .iter()
                .find(|p| {
                    p.id == pid
                        && p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
                        && !p.root_path.trim().is_empty()
                })
                .map(|p| PathBuf::from(&p.root_path))
        });
        let root = project_root.as_deref().unwrap_or(&self.data_dir);
        let skills = discover_skills(root, &self.data_dir).map_err(|e| map_agent_err(&e))?;
        to_json(&json!({ "skills": skills }))
    }

    pub(super) fn op_skill_get(&self, v: &JsonValue) -> Result<String, Error> {
        let skill_id = opt_str(v, "id")
            .or_else(|| opt_str(v, "slug"))
            .ok_or(Error::InvalidArgument { what: "id" })?;
        let project_root = opt_str(v, "project_id").and_then(|pid| {
            lock(&self.inner)
                .projects
                .iter()
                .find(|p| {
                    p.id == pid
                        && p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
                        && !p.root_path.trim().is_empty()
                })
                .map(|p| PathBuf::from(&p.root_path))
        });
        let root = project_root.as_deref().unwrap_or(&self.data_dir);
        let skills = discover_skills(root, &self.data_dir).map_err(|e| map_agent_err(&e))?;
        let summary = skills
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(skill_id))
            .ok_or(Error::NotFound { what: "skill" })?;
        let doc = load_skill_body(summary).map_err(|e| map_agent_err(&e))?;
        to_json(&json!({
            "skill": {
                "summary": doc.summary,
                "body": doc.body,
                "truncated": doc.truncated,
            }
        }))
    }

    pub(super) fn op_automation_list(&self) -> Result<String, Error> {
        let automations = lock(&self.inner).automations.clone();
        to_json(&json!({ "automations": automations }))
    }

    pub(super) fn op_automation_save(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let project_id = require_str(v, "project_id")?;
        let name = require_str(v, "name")?;
        let prompt = require_str(v, "prompt")?;
        let schedule_val = v
            .get("schedule")
            .ok_or(Error::InvalidArgument { what: "schedule" })?;
        let schedule: ScheduleKind = serde_json::from_value(schedule_val.clone())
            .map_err(|_| Error::InvalidArgument { what: "schedule" })?;
        let approval_policy = opt_str(v, "approval_policy")
            .and_then(|s| s.parse::<ApprovalPolicy>().ok())
            .unwrap_or(ApprovalPolicy::WorkspaceAuto);
        validate_automation_policy(approval_policy).map_err(|e| map_agent_err(&e))?;

        let now = self.clock.now_ms();
        let next_run_at_ms = compute_next_run_ms(&schedule, now).map_err(|e| map_agent_err(&e))?;
        let enabled = v
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true);
        if enabled && next_run_at_ms.is_none() {
            return Err(Error::InvalidArgument {
                what: "schedule has no future fire time",
            });
        }
        let driver = opt_str(v, "driver")
            .and_then(|s| s.parse::<DriverKind>().ok())
            .unwrap_or(DriverKind::Native);
        let model = v
            .get("model")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let miss_policy = opt_str(v, "miss_policy")
            .and_then(|s| s.parse::<MissPolicy>().ok())
            .unwrap_or(MissPolicy::Skip);
        let id = opt_str(v, "id").map_or_else(|| allocate_id("auto"), str::to_owned);

        let (writer, shared, saved) = {
            let mut g = lock(&self.inner);
            if !g.projects.iter().any(|p| {
                p.id == project_id
                    && p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
                    && !p.root_path.trim().is_empty()
            }) {
                return Err(Error::NotFound {
                    what: "local agent project",
                });
            }
            let (created_at_ms, last_run_at_ms, last_thread_id) = g
                .automations
                .iter()
                .find(|a| a.id == id)
                .map_or((now, None, None), |existing| {
                    (
                        existing.created_at_ms,
                        existing.last_run_at_ms,
                        existing.last_thread_id.clone(),
                    )
                });
            let record = AgentAutomation {
                id: id.clone(),
                project_id: project_id.to_owned(),
                name: name.to_owned(),
                prompt: prompt.to_owned(),
                driver,
                model,
                approval_policy,
                schedule,
                miss_policy,
                enabled,
                next_run_at_ms: if enabled { next_run_at_ms } else { None },
                last_run_at_ms,
                last_thread_id,
                created_at_ms,
                updated_at_ms: now,
            };
            if let Some(slot) = g.automations.iter_mut().find(|a| a.id == id) {
                *slot = record.clone();
            } else {
                g.automations.push(record.clone());
            }
            (g.writer.clone(), g.shared.clone(), record)
        };

        let row = automation_to_row(&saved)?;
        commit_op(writer, WriteOp::AgentAutomationPut(row))?;
        self.sync_scheduler();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "automation": saved }))
    }

    pub(super) fn op_automation_toggle(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let enabled = v
            .get("enabled")
            .and_then(JsonValue::as_bool)
            .ok_or(Error::InvalidArgument { what: "enabled" })?;
        let now = self.clock.now_ms();
        let (writer, shared, updated) = {
            let mut g = lock(&self.inner);
            let auto = g
                .automations
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or(Error::NotFound {
                    what: "agent automation",
                })?;
            let next_run = if enabled {
                let computed =
                    compute_next_run_ms(&auto.schedule, now).map_err(|e| map_agent_err(&e))?;
                if computed.is_none() {
                    return Err(Error::InvalidArgument {
                        what: "schedule has no future fire time",
                    });
                }
                computed
            } else {
                None
            };
            auto.enabled = enabled;
            auto.next_run_at_ms = next_run;
            auto.updated_at_ms = now;
            let updated = auto.clone();
            (g.writer.clone(), g.shared.clone(), updated)
        };
        let row = automation_to_row(&updated)?;
        commit_op(writer, WriteOp::AgentAutomationPut(row))?;
        self.sync_scheduler();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "automation": updated }))
    }

    pub(super) fn op_automation_delete(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (writer, shared) = {
            let mut g = lock(&self.inner);
            let prev = g.automations.len();
            g.automations.retain(|a| a.id != id);
            if g.automations.len() == prev {
                return Err(Error::NotFound {
                    what: "agent automation",
                });
            }
            (g.writer.clone(), g.shared.clone())
        };
        commit_op(writer, WriteOp::AgentAutomationDelete { id: id.to_owned() })?;
        self.sync_scheduler();
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "ok": true }))
    }

    pub(super) fn op_automation_run_now(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let id = require_str(v, "id")?;
        let (thread_id, run) = self.fire_automation_by_id(id)?;
        to_json(&json!({ "ok": true, "thread_id": thread_id, "run": run }))
    }

    pub(super) fn op_presence_get(&self) -> Result<String, Error> {
        let summary = self.presence_summary();
        to_json(&summary)
    }

    pub(super) fn op_driver_status(&self) -> Result<String, Error> {
        let claude = detect_cli_provider(AiProviderKind::ClaudeCli);
        let codex = detect_cli_provider(AiProviderKind::CodexCli);
        let agy = detect_cli_provider(AiProviderKind::AgyCli);
        let acp_configured = !lock(&self.inner).settings.acp_binary.trim().is_empty();
        to_json(&json!({
            "drivers": [
                { "id": "native", "label": "Flash Native", "available": true },
                { "id": "claude_cli", "label": "Claude Code CLI", "available": claude.installed },
                { "id": "codex_cli", "label": "Codex CLI", "available": codex.installed },
                { "id": "agy_cli", "label": "Agy CLI", "available": agy.installed },
                { "id": "acp_stdio", "label": "ACP Stdio", "available": acp_configured },
            ]
        }))
    }

    fn find_thread_and_project(
        &self,
        thread_id: &str,
    ) -> Result<(AgentThread, Option<AgentProject>), Error> {
        let g = lock(&self.inner);
        let thread = g
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .cloned()
            .ok_or(Error::NotFound {
                what: "agent thread",
            })?;
        let project = g
            .projects
            .iter()
            .find(|p| p.id == thread.project_id)
            .cloned();
        Ok((thread, project))
    }

    pub(super) fn compute_thread_diff_summary(
        thread: &AgentThread,
        project: Option<&AgentProject>,
    ) -> Result<flash_agents::DiffSummary, Error> {
        compute_thread_diff_summary_pub(thread, project)
    }

    pub(super) fn load_persisted_events_for_runs(&self, runs: &[AgentRun]) -> JsonValue {
        let Ok(reader) = flash_store::open_reader(&crate::core::db_dir(&self.data_dir)) else {
            return json!({});
        };
        let mut map = serde_json::Map::new();
        for run in runs {
            if let Ok(rows) = reader.load_agent_events(&run.id) {
                let parsed: Vec<flash_agents::AgentEvent> = rows
                    .iter()
                    .filter_map(|r| {
                        serde_json::from_str::<flash_agents::AgentEvent>(&r.payload_json).ok()
                    })
                    .collect();
                map.insert(run.id.clone(), json!(parsed));
            }
        }
        JsonValue::Object(map)
    }
}

pub(super) fn compute_thread_diff_summary_pub(
    thread: &AgentThread,
    project: Option<&AgentProject>,
) -> Result<flash_agents::DiffSummary, Error> {
    let root = thread
        .worktree_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            project
                .filter(|p| {
                    p.environment_id == flash_agents::DEFAULT_ENVIRONMENT_ID
                        && !p.root_path.trim().is_empty()
                })
                .map(|p| p.root_path.as_str())
        })
        .ok_or(Error::NotFound {
            what: "agent workspace",
        })?;
    let stop = RunStop::new();
    diff_summary(Path::new(root), thread.base_commit.as_deref(), &stop)
        .map_err(|e| map_agent_err(&e))
}

fn validate_safe_project_segment(id: &str) -> Result<(), Error> {
    if id.is_empty()
        || id.len() > 128
        || id.contains('/')
        || id.contains('\\')
        || id.contains('\0')
        || id.contains("..")
    {
        return Err(Error::InvalidArgument { what: "project_id" });
    }
    Ok(())
}

fn run_git_cmd(
    cwd: &Path,
    args: &[&str],
    purpose: &'static str,
    stop: &RunStop,
) -> flash_plugin_host::program::RunResult {
    let spec = RunSpec {
        program: PathBuf::from("git"),
        args: args.iter().map(OsString::from).collect(),
        cwd: Some(cwd.to_path_buf()),
        env_add: vec![
            (OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0")),
            (OsString::from("LC_ALL"), OsString::from("C")),
        ],
        env_secret: Vec::new(),
        env_remove: scrubbed_env_keys_from_current(),
        deadline: GIT_COMMIT_TIMEOUT,
        capture: Some(Capture::plain(256 * 1024, false)),
        purpose,
        is_secret: false,
    };
    run_program(&spec, stop)
}

pub(super) fn detect_git_branch(dir: &Path) -> Option<String> {
    if !dir.join(".git").exists() {
        return None;
    }
    let stop = RunStop::new();
    let out = run_git_cmd(
        dir,
        &["rev-parse", "--abbrev-ref", "HEAD"],
        "agents.git.detect_branch",
        &stop,
    );
    if !matches!(out.outcome, RunOutcome::Exited(0)) {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.output).trim().to_owned();
    (!branch.is_empty() && branch != "HEAD").then_some(branch)
}

/// Detects and normalizes `git remote get-url origin` (credentials stripped) for cross-machine
/// project auto-matching.
pub(super) fn detect_git_remote_norm(dir: &Path) -> String {
    if !dir.join(".git").exists() {
        return String::new();
    }
    let stop = RunStop::new();
    let out = run_git_cmd(
        dir,
        &["remote", "get-url", "origin"],
        "agents.git.detect_remote",
        &stop,
    );
    if !matches!(out.outcome, RunOutcome::Exited(0)) {
        return String::new();
    }
    let raw = String::from_utf8_lossy(&out.output);
    flash_agents::remote::normalize_git_remote_url(&raw).unwrap_or_default()
}
