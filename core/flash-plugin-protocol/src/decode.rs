//! How Flash reads one line a plugin wrote.
//!
//! A response carries no tag of its own (`{"result":{}}` answers `start` and an action alike), so
//! the line is first read into one envelope, and the caller decodes a response's `result` as the
//! result of the kind of request its id names in the caller's in-flight table.

use std::borrow::Cow;

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::capability::{CapCancelParams, CapId, CapMethod};
use crate::limits::{ERROR_MESSAGE_BYTES, REPLY_MESSAGE_BYTES, SUGGESTIONS};
use crate::menu::{CheckedMenuBar, MenuId, decode_menu_bar_for};
use crate::message::{
    ActionId, ErrorObject, LoadingParams, LogLevel, LogParams, RequestId, StartResult, SubmitId,
    SubmitResult, SuggestId, SuggestItem, SuggestResult, UpdateParams, WireId,
};
use crate::pages::{valid_address, valid_recipient_name};
use crate::rich_ui::{HudParams, ToastParams, check_hud, check_hud_text, check_toast};
use crate::row::{
    ActionResult, FollowUp, QueryResult, Rows, check_follow_up_for, check_rows_for, cut, is_object,
};

/// Why a line is a protocol error, which crashes the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Broken {
    /// JSON, but not a valid envelope; the text says which rule it broke.
    Envelope(String),
    /// A request from the plugin; v1 has none.
    Request,
    /// A notification whose method v1 does not define.
    UnknownMethod,
    /// A response in flight whose result has the wrong top-level shape for its kind.
    ResultShape(String),
}

/// What one line holds, when it is not a protocol error.
#[derive(Debug, PartialEq)]
pub enum Line<'a> {
    /// Not JSON at all: skipped and counted, still counted against the line rate.
    NotJson,
    /// A plugin message.
    Message(Incoming<'a>),
}

/// A plugin message, read from its envelope.
#[derive(Debug)]
pub enum Incoming<'a> {
    /// `loading` for an in-flight query (`u64`) or menu-bar (`"m<n>"`) request.
    Loading(RequestId),
    /// A `log` line, its message whole.
    Log(LogLevel, String),
    /// Preliminary rows for an in-flight query (`update`).
    Update(u64, &'a RawValue),
    /// Cancel an in-flight capability request (`cancel { id: "c<n>" }`).
    CancelCap(CapId),
    /// Show or update a live launcher toast (`toast`).
    Toast(ToastParams),
    /// Show a brief floating HUD (`hud`).
    Hud(HudParams),
    /// A capability request from the plugin (`id: "c<n>"`, known capability method).
    CapRequest {
        /// Request id chosen by the plugin.
        id: CapId,
        /// Capability method.
        method: CapMethod,
        /// Raw params object (may be absent for empty-params methods, validated by the handler).
        params: Option<&'a RawValue>,
    },
    /// A response.
    Response(ResponseId, Reply<'a>),
}

/// Which request a response's id names, when it names one Flash could have sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResponseId {
    /// `"start"`.
    Start,
    /// A query number.
    Query(u64),
    /// `"a<n>"`.
    Action(ActionId),
    /// `"f<n>"`.
    Submit(SubmitId),
    /// `"g<n>"`.
    Suggest(SuggestId),
    /// `"m<n>"`.
    Menu(MenuId),
    /// A string id of no shape Flash sends: never in flight.
    Other,
}

/// A response's body, before its result is decoded by the kind its id names.
#[derive(Debug)]
pub enum Reply<'a> {
    /// `result`, still raw.
    Result(&'a RawValue),
    /// `error`, its message cut at 4 KiB.
    Error(ErrorObject),
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow, default)]
    jsonrpc: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    id: Option<WireId<'a>>,
    #[serde(borrow, default)]
    method: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    params: Option<&'a RawValue>,
    #[serde(borrow, default)]
    result: Option<&'a RawValue>,
    #[serde(borrow, default)]
    error: Option<&'a RawValue>,
}

fn broken(why: impl Into<String>) -> Broken {
    Broken::Envelope(why.into())
}

/// Reads one line (its LF and any CR before it already removed).
pub fn decode_line(line: &str) -> Result<Line<'_>, Broken> {
    // Parse the envelope directly for JSON objects so large replies are scanned once instead of
    // twice; fall back to raw JSON validation on failure or non-object inputs so non-JSON lines
    // stay distinct from broken envelopes.
    let envelope: Envelope<'_> = if line.trim_start().starts_with('{') {
        match serde_json::from_str(line) {
            Ok(env) => env,
            Err(err) => {
                let Ok(whole) = serde_json::from_str::<&RawValue>(line) else {
                    return Ok(Line::NotJson);
                };
                if !is_object(whole) {
                    return Err(broken("not an object"));
                }
                return Err(broken(err.to_string()));
            }
        }
    } else {
        let Ok(whole) = serde_json::from_str::<&RawValue>(line) else {
            return Ok(Line::NotJson);
        };
        if !is_object(whole) {
            return Err(broken("not an object"));
        }
        serde_json::from_str(whole.get()).map_err(|e| broken(e.to_string()))?
    };
    if envelope.jsonrpc.as_deref() != Some("2.0") {
        return Err(broken("jsonrpc is not \"2.0\""));
    }
    match (envelope.method, envelope.id) {
        (Some(method), Some(id)) => {
            let Some(cap_method) = CapMethod::parse(&method) else {
                return Err(Broken::Request);
            };
            let cap_id = match &id {
                WireId::Text(text) => CapId::parse(text),
                WireId::Number(_) => None,
            }
            .ok_or_else(|| broken("capability request id must be \"c<n>\""))?;
            Ok(Line::Message(Incoming::CapRequest {
                id: cap_id,
                method: cap_method,
                params: envelope.params,
            }))
        }
        (Some(method), None) => notification(&method, envelope.params).map(Line::Message),
        (None, Some(id)) => {
            let reply = match (envelope.result, envelope.error) {
                (Some(result), None) => Reply::Result(result),
                (None, Some(error)) => {
                    let mut error: ErrorObject =
                        serde_json::from_str(error.get()).map_err(|e| broken(e.to_string()))?;
                    cut(&mut error.message, ERROR_MESSAGE_BYTES);
                    Reply::Error(error)
                }
                _ => return Err(broken("a response needs exactly one of result and error")),
            };
            Ok(Line::Message(Incoming::Response(response_id(&id), reply)))
        }
        (None, None) => Err(broken("neither a method nor an id")),
    }
}

fn response_id(id: &WireId<'_>) -> ResponseId {
    match id {
        WireId::Number(n) => ResponseId::Query(*n),
        WireId::Text(text) if text == "start" => ResponseId::Start,
        WireId::Text(text) => ActionId::parse(text)
            .map(ResponseId::Action)
            .or_else(|| SubmitId::parse(text).map(ResponseId::Submit))
            .or_else(|| SuggestId::parse(text).map(ResponseId::Suggest))
            .or_else(|| MenuId::parse(text).map(ResponseId::Menu))
            .unwrap_or(ResponseId::Other),
    }
}

fn notification<'a>(method: &str, params: Option<&'a RawValue>) -> Result<Incoming<'a>, Broken> {
    let params = params.ok_or_else(|| broken("a notification without params"))?;
    match method {
        "loading" => {
            let p: LoadingParams =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            Ok(Incoming::Loading(p.id))
        }
        "log" => {
            // Kept whole: the host drops a log line over its cap instead of cutting it.
            let p: LogParams =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            Ok(Incoming::Log(p.level, p.message))
        }
        "update" => {
            #[derive(Deserialize)]
            struct UpdateId {
                id: u64,
            }
            let head: UpdateId =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            Ok(Incoming::Update(head.id, params))
        }
        "cancel" => {
            let p: CapCancelParams =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            Ok(Incoming::CancelCap(p.id))
        }
        "toast" => {
            let p: ToastParams =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            let clean = check_toast(p).ok_or_else(|| broken("toast title is empty".to_owned()))?;
            Ok(Incoming::Toast(clean))
        }
        "hud" => {
            let p: HudParams =
                serde_json::from_str(params.get()).map_err(|e| broken(e.to_string()))?;
            let clean = check_hud(p).ok_or_else(|| broken("hud title is empty".to_owned()))?;
            Ok(Incoming::Hud(clean))
        }
        _ => Err(Broken::UnknownMethod),
    }
}

/// Decodes a `start` reply: any object, reading optional `handlesSettingsChanged`.
pub fn start_result(raw: &RawValue) -> Result<StartResult, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    let handles_settings_changed = map
        .get("handlesSettingsChanged")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Ok(StartResult {
        handles_settings_changed,
    })
}

/// Decodes a `menuBar` reply into a checked menu under local or box rules.
pub fn menu_bar_result_for(raw: &RawValue, is_box: bool) -> Result<CheckedMenuBar, Broken> {
    decode_menu_bar_for(raw, is_box)
}

/// Decodes a query reply into checked rows for a local plugin.
pub fn query_result(raw: &RawValue) -> Result<Rows, Broken> {
    query_result_for(raw, false)
}

/// Decodes a query reply into checked rows under local or box rules.
pub fn query_result_for(raw: &RawValue, is_box: bool) -> Result<Rows, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let result: QueryResult =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    Ok(check_rows_for(result, is_box))
}

/// Decodes an `update` notification's params into checked rows under local or box rules.
pub fn update_rows_for(raw: &RawValue, is_box: bool) -> Result<Rows, Broken> {
    if !is_object(raw) {
        return Err(Broken::Envelope("update params not an object".to_owned()));
    }
    let params: UpdateParams =
        serde_json::from_str(raw.get()).map_err(|e| Broken::Envelope(e.to_string()))?;
    Ok(check_rows_for(
        QueryResult {
            rows: params.rows,
            layout: params.layout,
            filter: params.filter,
            empty_view: params.empty_view,
            pagination: params.pagination,
            hero: params.hero,
            window: params.window,
            filters: params.filters,
            backdrop: params.backdrop,
            progress: params.progress,
            multiline: params.multiline,
        },
        is_box,
    ))
}

/// An action reply after its checks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ActionOutcome {
    /// A valid `then`, `Err` with the reason for an invalid one, `None` when absent.
    pub then: Option<Result<FollowUp, String>>,
    /// Whether the plugin asked for its rows again.
    pub refresh: bool,
    /// Optional single-line status message shown after `then`.
    pub message: Option<String>,
    /// Optional brief floating HUD text shown after `then`.
    pub hud: Option<String>,
}

/// A form submit reply after its checks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubmitOutcome {
    /// A valid `then`, `Err` with the reason for an invalid one, `None` when absent.
    pub then: Option<Result<FollowUp, String>>,
    /// Optional single-line status message shown after `then`.
    pub message: Option<String>,
    /// Optional brief floating HUD text shown after `then`.
    pub hud: Option<String>,
    /// Per-field validation errors (field id -> single-line message, cut to 256 bytes).
    pub errors: BTreeMap<String, String>,
}

fn clean_single_line(text: &str, max_bytes: usize) -> Option<String> {
    let mut cleaned: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() != cleaned.len() {
        cleaned = trimmed.to_owned();
    }
    cut(&mut cleaned, max_bytes);
    Some(cleaned)
}

/// Decodes an action reply for a local plugin.
pub fn action_result(raw: &RawValue) -> Result<ActionOutcome, Broken> {
    action_result_for(raw, false)
}

/// Decodes an action reply under local or box rules.
pub fn action_result_for(raw: &RawValue, is_box: bool) -> Result<ActionOutcome, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let result: ActionResult =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    let then = result.then.map(|then| {
        then.0.and_then(|follow_up| {
            check_follow_up_for(&follow_up, is_box)
                .map(|()| follow_up)
                .map_err(|field| format!("bad {field}"))
        })
    });
    Ok(ActionOutcome {
        then,
        refresh: result.refresh.unwrap_or(false),
        message: result
            .message
            .as_deref()
            .and_then(|m| clean_single_line(m, REPLY_MESSAGE_BYTES)),
        hud: check_hud_text(result.hud),
    })
}

/// Decodes a `submit` reply under local or box rules.
pub fn submit_result_for(raw: &RawValue, is_box: bool) -> Result<SubmitOutcome, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let result: SubmitResult =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    let then = result.then.map(|then| {
        then.0.and_then(|follow_up| {
            check_follow_up_for(&follow_up, is_box)
                .map(|()| follow_up)
                .map_err(|field| format!("bad {field}"))
        })
    });
    let mut errors = BTreeMap::new();
    for (field, msg) in result.errors {
        if let Some(clean) = clean_single_line(&msg, 256) {
            errors.insert(field, clean);
        }
    }
    Ok(SubmitOutcome {
        then,
        message: result
            .message
            .as_deref()
            .and_then(|m| clean_single_line(m, REPLY_MESSAGE_BYTES)),
        hud: check_hud_text(result.hud),
        errors,
    })
}

/// Decodes a `suggest` reply, keeping at most `SUGGESTIONS` items with valid addresses.
pub fn suggest_result(raw: &RawValue) -> Result<Vec<SuggestItem>, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let result: SuggestResult =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    let mut items = Vec::with_capacity(result.items.len().min(SUGGESTIONS));
    for mut item in result.items {
        if items.len() >= SUGGESTIONS {
            break;
        }
        if item.title.is_empty() || !valid_address(&item.value.address) {
            continue;
        }
        if let Some(name) = &item.value.name
            && !valid_recipient_name(name)
        {
            continue;
        }
        cut(&mut item.title, 256);
        items.push(item);
    }
    Ok(items)
}

impl PartialEq for Incoming<'_> {
    fn eq(&self, other: &Incoming<'_>) -> bool {
        match (self, other) {
            (Incoming::Loading(a), Incoming::Loading(b)) => a == b,
            (Incoming::Log(la, ma), Incoming::Log(lb, mb)) => la == lb && ma == mb,
            (Incoming::Update(ia, pa), Incoming::Update(ib, pb)) => {
                ia == ib && pa.get() == pb.get()
            }
            (Incoming::CancelCap(a), Incoming::CancelCap(b)) => a == b,
            (
                Incoming::CapRequest {
                    id: ia,
                    method: ma,
                    params: pa,
                },
                Incoming::CapRequest {
                    id: ib,
                    method: mb,
                    params: pb,
                },
            ) => ia == ib && ma == mb && pa.map(RawValue::get) == pb.map(RawValue::get),
            (Incoming::Response(ia, ra), Incoming::Response(ib, rb)) => ia == ib && ra == rb,
            _ => false,
        }
    }
}

impl PartialEq for Reply<'_> {
    fn eq(&self, other: &Reply<'_>) -> bool {
        match (self, other) {
            (Reply::Result(a), Reply::Result(b)) => a.get() == b.get(),
            (Reply::Error(a), Reply::Error(b)) => a == b,
            _ => false,
        }
    }
}
