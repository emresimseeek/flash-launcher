//! Bounded in-memory store and JSON command handlers for sandboxed `html_render` artifact
//! preview cards (`html_render`, `artifact_get`, `artifact_list`).

use std::collections::{HashMap, VecDeque};

use flash_agents::{
    AgentEvent, ArtifactKind, ArtifactPreviewRecord, MAX_ARTIFACT_HTML_BYTES,
    MAX_ARTIFACTS_PER_THREAD, allocate_id,
};
use flash_store::WriteOp;
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{event_to_row, opt_str, require_str, to_json};
use super::{AgentsService, emit_agents_changed_force};

const MAX_TOTAL_ARTIFACTS: usize = 128;
const MAX_TITLE_CHARS: usize = 160;

/// Bounded in-memory ring store of rendered HTML/SVG/Markdown artifact previews keyed by thread.
#[derive(Default)]
pub(in crate::agents) struct ArtifactStore {
    inner: std::sync::Mutex<ArtifactStoreState>,
}

#[derive(Default)]
struct ArtifactStoreState {
    by_thread: HashMap<String, VecDeque<ArtifactPreviewRecord>>,
    global_order: VecDeque<(String, String)>,
}

impl ArtifactStore {
    #[must_use]
    pub(in crate::agents) fn new() -> Self {
        Self::default()
    }

    pub(in crate::agents) fn insert(&self, record: ArtifactPreviewRecord) {
        let mut g = lock(&self.inner);
        let tid = record.thread_id.clone();
        let aid = record.id.clone();
        let mut evicted_ids = Vec::new();
        {
            let deque = g.by_thread.entry(tid.clone()).or_default();
            while deque.len() >= MAX_ARTIFACTS_PER_THREAD {
                if let Some(evicted) = deque.pop_front() {
                    evicted_ids.push(evicted.id);
                }
            }
            deque.push_back(record);
        }
        if !evicted_ids.is_empty() {
            g.global_order
                .retain(|(t, id)| !(t == &tid && evicted_ids.iter().any(|e| e == id)));
        }
        g.global_order.push_back((tid, aid));
        while g.global_order.len() > MAX_TOTAL_ARTIFACTS {
            if let Some((ev_tid, ev_id)) = g.global_order.pop_front() {
                let empty = if let Some(list) = g.by_thread.get_mut(&ev_tid) {
                    list.retain(|r| r.id != ev_id);
                    list.is_empty()
                } else {
                    false
                };
                if empty {
                    g.by_thread.remove(&ev_tid);
                }
            }
        }
    }

    #[must_use]
    pub(in crate::agents) fn get(
        &self,
        artifact_id: &str,
        thread_id: Option<&str>,
    ) -> Option<ArtifactPreviewRecord> {
        let g = lock(&self.inner);
        if let Some(tid) = thread_id {
            return g
                .by_thread
                .get(tid)
                .and_then(|list| list.iter().find(|r| r.id == artifact_id).cloned());
        }
        for list in g.by_thread.values() {
            if let Some(found) = list.iter().find(|r| r.id == artifact_id) {
                return Some(found.clone());
            }
        }
        None
    }

    #[must_use]
    pub(in crate::agents) fn list_metadata(&self, thread_id: &str) -> Vec<JsonValue> {
        let g = lock(&self.inner);
        let Some(list) = g.by_thread.get(thread_id) else {
            return Vec::new();
        };
        list.iter().map(artifact_metadata_json).collect()
    }

    pub(in crate::agents) fn drop_thread(&self, thread_id: &str) {
        let mut g = lock(&self.inner);
        g.by_thread.remove(thread_id);
        g.global_order.retain(|(t, _)| t != thread_id);
    }

    pub(in crate::agents) fn clear(&self) {
        let mut g = lock(&self.inner);
        g.by_thread.clear();
        g.global_order.clear();
    }
}

fn artifact_metadata_json(r: &ArtifactPreviewRecord) -> JsonValue {
    json!({
        "id": r.id,
        "thread_id": r.thread_id,
        "run_id": r.run_id,
        "title": r.title,
        "kind": r.kind,
        "byte_len": r.html.len(),
        "created_at_ms": r.created_at_ms,
    })
}

impl AgentsService {
    /// Stores a sandboxed HTML/SVG/Markdown preview card and emits [`AgentEvent::ArtifactPreview`].
    #[expect(
        clippy::too_many_lines,
        reason = "validates artifact bounds, records event, persists, and emits remote live update"
    )]
    pub(super) fn render_artifact_for_thread(
        &self,
        thread_id: &str,
        run_id_override: Option<&str>,
        title_raw: &str,
        html_raw: &str,
        kind_raw: Option<&str>,
    ) -> Result<JsonValue, Error> {
        if html_raw.trim().is_empty() {
            return Err(Error::InvalidArgument {
                what: "artifact html must not be empty",
            });
        }
        if html_raw.len() > MAX_ARTIFACT_HTML_BYTES {
            return Err(Error::InvalidArgument {
                what: "artifact html exceeds 512 KiB limit",
            });
        }
        let kind = kind_raw
            .unwrap_or("html")
            .parse::<ArtifactKind>()
            .map_err(|_| Error::InvalidArgument {
                what: "artifact kind (expected html, svg, or markdown)",
            })?;
        let title: String = title_raw
            .trim()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_TITLE_CHARS)
            .collect();
        let clean_title = if title.is_empty() {
            "Preview".to_owned()
        } else {
            title
        };
        let now = self.clock.now_ms();
        let artifact_id = allocate_id("art");
        let byte_len = html_raw.len();

        let (shared, resolved_run_id, live_event) = {
            let mut g = lock(&self.inner);
            if !g.threads.iter().any(|t| t.id == thread_id) {
                return Err(Error::NotFound {
                    what: "agent thread",
                });
            }
            let rid = match run_id_override.filter(|s| !s.is_empty()) {
                Some(explicit) => {
                    if !g
                        .runs
                        .iter()
                        .any(|r| r.id == explicit && r.thread_id == thread_id)
                    {
                        return Err(Error::InvalidArgument {
                            what: "run_id does not belong to thread_id",
                        });
                    }
                    explicit.to_owned()
                }
                None => g
                    .runs
                    .iter()
                    .filter(|r| r.thread_id == thread_id)
                    .max_by_key(|r| r.started_at_ms)
                    .map_or_default(|r| r.id.clone()),
            };
            let ev = AgentEvent::ArtifactPreview {
                run_id: rid.clone(),
                thread_id: thread_id.to_owned(),
                artifact_id: artifact_id.clone(),
                title: clean_title.clone(),
                kind,
                byte_len,
            };
            if !rid.is_empty() {
                g.live_events
                    .entry(rid.clone())
                    .or_default()
                    .push(ev.clone());
            }
            let row = if rid.is_empty() {
                None
            } else {
                event_to_row(&rid, thread_id, now, &ev, now)
            };
            if let (Some(w), Some(r)) = (g.writer.as_ref(), row) {
                w.send(WriteOp::AgentEventPut(r));
            }
            (g.shared.clone(), rid, ev)
        };

        let record = ArtifactPreviewRecord {
            id: artifact_id,
            thread_id: thread_id.to_owned(),
            run_id: resolved_run_id.clone(),
            title: clean_title,
            kind,
            html: html_raw.to_owned(),
            created_at_ms: now,
        };
        let meta = artifact_metadata_json(&record);
        self.artifact_store.insert(record);
        emit_agents_changed_force(shared.as_ref());
        if !resolved_run_id.is_empty() {
            self.broadcast_remote_live_for_thread(
                thread_id,
                None,
                "run_live",
                &json!({
                    "remote_thread_id": thread_id,
                    "remote_run_id": resolved_run_id,
                    "event": live_event,
                }),
            );
        }
        Ok(json!({ "artifact": meta }))
    }

    pub(super) fn op_html_render(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        let title = v
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("Preview");
        let html = v
            .get("html")
            .and_then(JsonValue::as_str)
            .ok_or(Error::InvalidArgument { what: "html" })?;
        let kind = opt_str(v, "kind");
        let run_id = opt_str(v, "run_id");
        let res = self.render_artifact_for_thread(thread_id, run_id, title, html, kind)?;
        to_json(&res)
    }

    pub(super) fn op_artifact_get(&self, v: &JsonValue) -> Result<String, Error> {
        let artifact_id = require_str(v, "artifact_id")?;
        let thread_id = opt_str(v, "thread_id");
        if let Some(tid) = thread_id
            && let Some((env_id, remote_tid, _)) = self.remote_proxy_target(tid)
        {
            let res = self.remote_call_json(
                &env_id,
                &json!({
                    "op": "artifact_get",
                    "thread_id": remote_tid,
                    "artifact_id": artifact_id,
                }),
            )?;
            return to_json(&res);
        }
        let found = self
            .artifact_store
            .get(artifact_id, thread_id)
            .ok_or(Error::NotFound {
                what: "artifact preview",
            })?;
        to_json(&json!({ "artifact": found }))
    }

    pub(super) fn op_artifact_list(&self, v: &JsonValue) -> Result<String, Error> {
        let thread_id = require_str(v, "thread_id")?;
        if let Some((env_id, remote_tid, _)) = self.remote_proxy_target(thread_id) {
            let res = self.remote_call_json(
                &env_id,
                &json!({
                    "op": "artifact_list",
                    "thread_id": remote_tid,
                }),
            )?;
            return to_json(&res);
        }
        let items = self.artifact_store.list_metadata(thread_id);
        to_json(&json!({ "artifacts": items }))
    }
}
