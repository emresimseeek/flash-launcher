//! In-memory fake sync server implementing [`CloudTransport`] using `flash_types::sync::rule::decide`
//! so client tests run the exact conflict, quota, cursor-pruning, and generation rules without
//! starting Postgres or a network socket.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use flash_http::{FirstPartyError, FirstPartyResponse};
use flash_types::sync::limits::{ACCOUNT_BYTES, ACCOUNT_ITEMS, CONFLICT_KEEP_DAYS};
use flash_types::sync::rule::{
    ChangeFacts, ConflictCopy, Head, Outcome, decide, effective_changed_at,
};
use flash_types::sync::{
    ChangeResult, ChangesPage, Conflict, ConflictParts, ItemKey, ItemState, PushReply, PushRequest,
    Scope, SyncSummary, SyncSummaryParts,
};
use flash_types::{ErrorBody, ErrorCode};

use crate::cloud::api::CloudTransport;
use crate::sync_engine::values::{stored_size, value_digest};

#[derive(Clone)]
struct StoredItem {
    key: String,
    scope: Scope,
    revision: i64,
    changed_at: i64,
    deleted: bool,
    value: Option<String>,
}

/// Shared mutable state of the fake sync server for assertions and fault injection.
#[derive(Default)]
pub struct FakeSyncServerState {
    pub account_ref: String,
    pub generation: u32,
    pub revision: i64,
    pub pruned_through: i64,
    pub now_s: i64,
    pub next_conflict_id: i64,
    pub items_limit: u32,
    pub bytes_limit: u64,
    pub rate_limit_retry_after: Option<u64>,
    pub force_unauthorized: bool,
    pub force_push_500: bool,
    pub pull_page_limit: Option<usize>,
    pub push_count: usize,
    pub pull_count: usize,
    pub delete_conflict_count: usize,
    items: BTreeMap<String, StoredItem>,
    conflicts: Vec<Conflict>,
}

impl FakeSyncServerState {
    #[must_use]
    pub fn new(account_ref: &str) -> Self {
        Self {
            account_ref: account_ref.to_owned(),
            generation: 1,
            revision: 0,
            pruned_through: 0,
            now_s: 1_700_000_000,
            next_conflict_id: 1,
            items_limit: ACCOUNT_ITEMS,
            bytes_limit: ACCOUNT_BYTES,
            rate_limit_retry_after: None,
            force_unauthorized: false,
            force_push_500: false,
            pull_page_limit: None,
            push_count: 0,
            pull_count: 0,
            delete_conflict_count: 0,
            items: BTreeMap::new(),
            conflicts: Vec::new(),
        }
    }

    pub fn get_item(&self, key: &str) -> Option<(i64, bool, Option<&str>)> {
        self.items
            .get(key)
            .map(|i| (i.revision, i.deleted, i.value.as_deref()))
    }

    /// Seeds an item directly on the server (simulating another device).
    pub fn put_item(&mut self, key: &str, changed_at: i64, value: Option<String>) -> i64 {
        let parsed = ItemKey::parse(key).expect("valid test key");
        self.revision += 1;
        let rev = self.revision;
        self.items.insert(
            key.to_owned(),
            StoredItem {
                key: key.to_owned(),
                scope: parsed.scope(),
                revision: rev,
                changed_at,
                deleted: value.is_none(),
                value,
            },
        );
        rev
    }

    pub fn conflict_count(&self) -> usize {
        self.conflicts.len()
    }

    fn usage(&self) -> (u32, u64) {
        let mut count = 0u32;
        let mut bytes = 0u64;
        for item in self.items.values() {
            if !item.deleted {
                count += 1;
                bytes += stored_size(&item.key, item.value.as_deref());
            }
        }
        for c in &self.conflicts {
            count += 1;
            bytes += stored_size(&c.key, Some(&c.value));
        }
        (count, bytes)
    }

    fn summary(&self) -> SyncSummary {
        let (items_used, bytes_used) = self.usage();
        SyncSummary::new(SyncSummaryParts {
            generation: self.generation,
            revision: self.revision,
            account_ref: self.account_ref.clone(),
            items_used,
            items_limit: self.items_limit,
            bytes_used,
            bytes_limit: self.bytes_limit,
            conflicts: u32::try_from(self.conflicts.len()).unwrap_or(u32::MAX),
        })
    }
}

/// [`CloudTransport`] backed by [`FakeSyncServerState`].
pub struct FakeSyncTransport {
    pub state: Arc<Mutex<FakeSyncServerState>>,
}

impl FakeSyncTransport {
    #[must_use]
    pub fn new(state: Arc<Mutex<FakeSyncServerState>>) -> Self {
        Self { state }
    }
}

impl CloudTransport for FakeSyncTransport {
    fn get(
        &self,
        url: &str,
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        let mut st = self.state.lock().unwrap();
        if st.force_unauthorized {
            return Ok(json_resp(401, &ErrorBody::new(ErrorCode::Unauthorized)));
        }
        if url.ends_with("/v1/sync") {
            return Ok(json_resp(200, &st.summary()));
        }
        if let Some(q) = url.split_once("/v1/sync/changes?").map(|(_, q)| q) {
            st.pull_count += 1;
            let params = parse_query(q);
            let since: i64 = params
                .get("since")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let generation: u32 = params
                .get("generation")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let os = params.get("os").map_or("macos", String::as_str);
            if generation != st.generation {
                return Ok(json_resp(
                    409,
                    &ErrorBody::new(ErrorCode::SyncGenerationChanged),
                ));
            }
            if since > 0 && since < st.pruned_through {
                return Ok(json_resp(
                    409,
                    &ErrorBody::new(ErrorCode::SyncCursorExpired),
                ));
            }
            let target_scope = if os == "windows" {
                Scope::Windows
            } else {
                Scope::Macos
            };
            let mut rows: Vec<ItemState> = st
                .items
                .values()
                .filter(|i| {
                    i.revision > since && (i.scope == Scope::All || i.scope == target_scope)
                })
                .map(|i| {
                    ItemState::new(
                        i.key.clone(),
                        i.revision,
                        i.changed_at,
                        i.deleted,
                        i.value.clone(),
                    )
                })
                .collect();
            rows.sort_by_key(|r| r.revision);
            let has_more = st.pull_page_limit.is_some_and(|lim| rows.len() > lim);
            if let Some(lim) = st.pull_page_limit {
                rows.truncate(lim);
            }
            let page = ChangesPage::new(
                st.generation,
                st.revision,
                st.pruned_through,
                rows,
                has_more,
            );
            return Ok(json_resp(200, &page));
        }
        if url.contains("/v1/sync/conflicts") {
            return Ok(json_resp(200, &st.conflicts));
        }
        Ok(json_resp(404, &ErrorBody::new(ErrorCode::NotFound)))
    }

    fn post_form(
        &self,
        _url: &str,
        _fields: &[(&str, &str)],
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        Err(FirstPartyError::Server("unexpected post_form"))
    }

    fn post_json(
        &self,
        url: &str,
        body: &[u8],
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        let mut st = self.state.lock().unwrap();
        if st.force_unauthorized {
            return Ok(json_resp(401, &ErrorBody::new(ErrorCode::Unauthorized)));
        }
        if !url.ends_with("/v1/sync/changes") {
            return Ok(json_resp(404, &ErrorBody::new(ErrorCode::NotFound)));
        }
        st.push_count += 1;
        if st.force_push_500 {
            return Ok(json_resp(500, &ErrorBody::new(ErrorCode::Internal)));
        }
        if let Some(retry) = st.rate_limit_retry_after.take() {
            let mut resp = json_resp(429, &ErrorBody::new(ErrorCode::SyncRateLimited));
            resp.headers.push(("retry-after".into(), retry.to_string()));
            return Ok(resp);
        }
        let req: PushRequest = serde_json::from_slice(body).unwrap();
        if req.generation != st.generation {
            return Ok(json_resp(
                409,
                &ErrorBody::new(ErrorCode::SyncGenerationChanged),
            ));
        }

        // Simulate transactional push with quota check before committing.
        let mut next_items = st.items.clone();
        let mut next_conflicts = st.conflicts.clone();
        let mut next_rev = st.revision;
        let mut next_cid = st.next_conflict_id;
        let mut results = Vec::with_capacity(req.changes.len());
        let received_at = st.now_s;

        for ch in &req.changes {
            let res = apply_fake_change(
                ch,
                &req,
                received_at,
                &mut next_items,
                &mut next_conflicts,
                &mut next_rev,
                &mut next_cid,
            );
            results.push(res);
        }

        // Enforce quotas on candidate state.
        let mut items_used = 0u32;
        let mut bytes_used = 0u64;
        for item in next_items.values() {
            if !item.deleted {
                items_used += 1;
                bytes_used += stored_size(&item.key, item.value.as_deref());
            }
        }
        for c in &next_conflicts {
            items_used += 1;
            bytes_used += stored_size(&c.key, Some(&c.value));
        }
        if items_used > st.items_limit || bytes_used > st.bytes_limit {
            return Ok(json_resp(413, &ErrorBody::new(ErrorCode::SyncStorageFull)));
        }

        st.items = next_items;
        st.conflicts = next_conflicts;
        st.revision = next_rev;
        st.next_conflict_id = next_cid;

        let reply = PushReply::new(st.generation, st.revision, results);
        Ok(json_resp(200, &reply))
    }

    fn delete(
        &self,
        url: &str,
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        let mut st = self.state.lock().unwrap();
        if st.force_unauthorized {
            return Ok(json_resp(401, &ErrorBody::new(ErrorCode::Unauthorized)));
        }
        if url.ends_with("/v1/sync") {
            st.items.clear();
            st.conflicts.clear();
            st.generation += 1;
            return Ok(json_resp(200, &st.summary()));
        }
        if let Some(id_str) = url.rsplit_once("/v1/sync/conflicts/").map(|(_, id)| id)
            && let Ok(id) = id_str.parse::<i64>()
        {
            st.delete_conflict_count += 1;
            let before = st.conflicts.len();
            st.conflicts.retain(|c| c.id != id);
            if st.conflicts.len() < before {
                return Ok(FirstPartyResponse {
                    status: 204,
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
        }
        Ok(json_resp(404, &ErrorBody::new(ErrorCode::NotFound)))
    }
}

fn json_resp<T: serde::Serialize>(status: u16, body: &T) -> FirstPartyResponse {
    FirstPartyResponse {
        status,
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(body).unwrap(),
    }
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    q.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn apply_fake_change(
    ch: &flash_types::sync::Change,
    req: &PushRequest,
    received_at: i64,
    next_items: &mut BTreeMap<String, StoredItem>,
    next_conflicts: &mut Vec<Conflict>,
    next_rev: &mut i64,
    next_cid: &mut i64,
) -> ChangeResult {
    let parsed = ItemKey::parse(&ch.key).expect("valid key");
    let eff = effective_changed_at(ch.changed_at, req.sent_at, received_at);
    let ch_digest = ch.value.as_deref().map_or([0u8; 32], value_digest);
    let head_opt = next_items.get(&ch.key).map(|h| Head {
        revision: h.revision,
        changed_at: h.changed_at,
        deleted: h.deleted,
        digest: h.value.as_deref().map_or([0u8; 32], value_digest),
    });
    let decision = decide(
        head_opt.as_ref(),
        &ChangeFacts {
            base_revision: ch.base_revision,
            changed_at: eff,
            deleted: ch.deleted,
            digest: ch_digest,
            merge: req.merge,
        },
    );

    match decision.copy {
        ConflictCopy::None => {}
        ConflictCopy::Head => {
            if let Some(old) = next_items.get(&ch.key)
                && let Some(val) = &old.value
            {
                next_conflicts.push(Conflict::new(ConflictParts {
                    id: *next_cid,
                    key: ch.key.clone(),
                    changed_at: old.changed_at,
                    lost_at: received_at,
                    kept_until: received_at + i64::from(CONFLICT_KEEP_DAYS) * 86_400,
                    value: val.clone(),
                }));
                *next_cid += 1;
            }
        }
        ConflictCopy::Change => {
            if let Some(val) = &ch.value {
                next_conflicts.push(Conflict::new(ConflictParts {
                    id: *next_cid,
                    key: ch.key.clone(),
                    changed_at: eff,
                    lost_at: received_at,
                    kept_until: received_at + i64::from(CONFLICT_KEEP_DAYS) * 86_400,
                    value: val.clone(),
                }));
                *next_cid += 1;
            }
        }
    }

    match decision.outcome {
        Outcome::Same => {
            let rev = next_items.get(&ch.key).map_or(0, |h| h.revision);
            ChangeResult::Same { revision: rev }
        }
        Outcome::Applied => {
            *next_rev += 1;
            next_items.insert(
                ch.key.clone(),
                StoredItem {
                    key: ch.key.clone(),
                    scope: parsed.scope(),
                    revision: *next_rev,
                    changed_at: eff,
                    deleted: ch.deleted,
                    value: ch.value.clone(),
                },
            );
            ChangeResult::Applied {
                revision: *next_rev,
            }
        }
        Outcome::Kept => {
            let h = next_items.get(&ch.key).unwrap();
            ChangeResult::Kept {
                revision: h.revision,
                changed_at: h.changed_at,
                deleted: h.deleted,
                value: h.value.clone(),
            }
        }
    }
}
