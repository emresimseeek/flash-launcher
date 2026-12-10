//! Per-plugin lane store dispatch (`storage`, `cache`, `files`), attachment range reads, and
//! multipart upload body assembly.

use std::sync::{Arc, Mutex};

use flash_plugin_protocol::base64;
use flash_plugin_protocol::capability::{
    CacheKeyParams, CacheSetParams, CapId, CapMethod, CapResponse, FilesListParams,
    FilesListResult, FilesPathParams, FilesReadResult, FilesWriteParams, FilesWriteResult,
    KeysResult, StorageKeyParams, StorageSetParams, ValueResult,
};
use flash_plugin_protocol::limits::{CAP_REPLY_BODY_BYTES, CAP_REPLY_LINE_BYTES};
use flash_plugin_protocol::message::error_code;
use serde_json::{Value, json};

use crate::CapError;
use crate::budget::WriteBudget;
use crate::cache::CacheStore;
use crate::files::FilesStore;
use crate::storage::StorageStore;
use crate::system::{HandleTable, is_handle_ref};

pub(crate) struct LaneStores {
    pub(crate) storage: StorageStore,
    pub(crate) cache: CacheStore,
    pub(crate) files: FilesStore,
    pub(crate) budget: WriteBudget,
}

pub(crate) fn execute_lane_op(
    stores: &Mutex<LaneStores>,
    handles: &Arc<HandleTable>,
    id: CapId,
    method: CapMethod,
    params_json: Option<&str>,
) -> CapResponse {
    let res = match stores.lock() {
        Ok(mut guard) => dispatch_store_op(&mut guard, handles, method, params_json),
        Err(_) => Err(CapError::internal("store lock poisoned")),
    };
    match res {
        Ok(value) => CapResponse::ok(id, value),
        Err(e) => CapResponse::err(id, e.code, e.message),
    }
}

pub(crate) fn read_handle_range(
    handles: &HandleTable,
    ref_id: &str,
    offset: Option<u64>,
    length: Option<u64>,
    max_bytes: u64,
    strict_end: bool,
) -> Result<Vec<u8>, CapError> {
    let handle = handles
        .get_file(ref_id)
        .ok_or_else(|| CapError::not_found("file handle not found"))?;
    let meta = handle
        .metadata()
        .map_err(|_| CapError::internal("file handle stat failed"))?;
    crate::files::read_file_range_at(&handle, meta.len(), offset, length, max_bytes, strict_end)
}

fn require_params(raw: Option<&str>) -> Result<&str, CapError> {
    raw.ok_or_else(|| CapError::invalid_params("missing params"))
}

fn dispatch_store_op(
    stores: &mut LaneStores,
    handles: &HandleTable,
    method: CapMethod,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    match method {
        CapMethod::StorageGet => {
            let p: StorageKeyParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            let value = stores.storage.get(&p.key)?;
            Ok(serde_json::to_value(ValueResult { value }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::StorageSet => {
            let p: StorageSetParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            stores.storage.set(&p.key, &p.value, &mut stores.budget)?;
            Ok(json!({}))
        }
        CapMethod::StorageDelete => {
            let p: StorageKeyParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            stores.storage.delete(&p.key, &mut stores.budget)?;
            Ok(json!({}))
        }
        CapMethod::StorageKeys => {
            let keys = stores.storage.keys();
            Ok(serde_json::to_value(KeysResult { keys }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::CacheGet => {
            let p: CacheKeyParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            let value = stores.cache.get(&p.key)?;
            Ok(serde_json::to_value(ValueResult { value }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::CacheSet => {
            let p: CacheSetParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            stores.cache.set(&p.key, &p.value, &mut stores.budget)?;
            Ok(json!({}))
        }
        CapMethod::CacheDelete => {
            let p: CacheKeyParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            stores.cache.delete(&p.key, &mut stores.budget)?;
            Ok(json!({}))
        }
        CapMethod::CacheClear => {
            stores.cache.clear();
            Ok(json!({}))
        }
        CapMethod::FilesRead => {
            let p: FilesPathParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            let bytes = if is_handle_ref(&p.path) {
                read_handle_range(
                    handles,
                    &p.path,
                    p.offset,
                    p.length,
                    CAP_REPLY_BODY_BYTES as u64,
                    false,
                )?
            } else {
                stores.files.read_range(&p.path, p.offset, p.length)?
            };
            let body = base64::encode(&bytes);
            Ok(serde_json::to_value(FilesReadResult { body }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::FilesWrite => {
            let p: FilesWriteParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            let bytes = base64::decode(&p.body)
                .map_err(|_| CapError::invalid_params("invalid base64 body"))?;
            let size = stores
                .files
                .write(&p.path, &bytes, p.append, &mut stores.budget)?;
            Ok(serde_json::to_value(FilesWriteResult { size }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::FilesDelete => {
            let p: FilesPathParams = serde_json::from_str(require_params(params_json)?)
                .map_err(|_| CapError::invalid_params("invalid params"))?;
            stores.files.delete(&p.path)?;
            Ok(json!({}))
        }
        CapMethod::FilesList => {
            let p: FilesListParams = match params_json {
                Some(raw) => serde_json::from_str(raw)
                    .map_err(|_| CapError::invalid_params("invalid params"))?,
                None => FilesListParams::default(),
            };
            let entries = stores.files.list(p.dir.as_deref())?;
            Ok(serde_json::to_value(FilesListResult { entries }).unwrap_or_else(|_| json!({})))
        }
        CapMethod::NetFetch | CapMethod::NetTransfer => {
            Err(CapError::internal("network capability routed to lane"))
        }
        CapMethod::AuthToken => Err(CapError::internal("auth.token routed to lane")),
        _ => Err(CapError::internal("system capability routed to lane")),
    }
}

pub(crate) fn ensure_reply_line_cap(response: CapResponse) -> CapResponse {
    if let Ok(encoded) = serde_json::to_vec(&response)
        && encoded.len() + 1 > CAP_REPLY_LINE_BYTES
    {
        return CapResponse::err(
            response.id,
            error_code::QUOTA,
            "capability reply line exceeds cap",
        );
    }
    response
}
