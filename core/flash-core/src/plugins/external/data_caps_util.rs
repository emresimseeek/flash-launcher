//! Reminders, contacts, projects, Git repos, and utility-engine (`qr`, `rates`, `calc`,
//! `translate`, `define`) handlers for M4 `permissions.data` capabilities.

use std::fmt::Write as _;

use flash_plugin_capabilities::CapError;
use flash_plugin_protocol::data_caps::{
    ContactsSearchParams, ContactsSearchResult, GitReposListParams, GitReposListResult,
    ProjectsListParams, ProjectsListResult, RemindersCreateParams, RemindersCreateResult,
    RemindersListParams, RemindersListResult, UtilCalcParams, UtilCalcResult, UtilDefineParams,
    UtilDefineResult, UtilQrParams, UtilQrResult, UtilRatesParams, UtilRatesResult,
    UtilTranslateParams, UtilTranslateResult,
};
use serde_json::Value;

use super::core_caps::{parse_optional_params, parse_required_params};
use super::data_caps::{DataCapsRefs, MAX_QUERY_BYTES, map_core_err, section_enabled, to_json_val};
use super::host_rpc::{HOST_RPC_DEFAULT_TIMEOUT, PluginHostOp, PluginHostRpc};
use crate::qr;
use crate::rates::{RateLookup, RateSource, lookup_currency, lookup_rate};

const MAX_TRANSLATE_BYTES: usize = 2_048;
const MAX_DEFINE_BYTES: usize = 128;
const MAX_LANG_BYTES: usize = 32;
const MAX_REMINDER_TITLE_BYTES: usize = 1_024;
const MAX_REMINDER_LIST_BYTES: usize = 512;
const MAX_REMINDER_NOTES_BYTES: usize = 4_096;

pub(super) fn handle_reminders_list(
    refs: &DataCapsRefs,
    rpc: &PluginHostRpc,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    if !section_enabled(&refs.settings, "reminders") {
        return Err(CapError::denied("reminders integration is disabled"));
    }
    let params: RemindersListParams = parse_optional_params(params_json)?;
    let payload =
        serde_json::to_string(&params).map_err(|_| CapError::internal("encode failed"))?;
    let reply = rpc.call(
        plugin_id,
        PluginHostOp::RemindersList,
        payload,
        HOST_RPC_DEFAULT_TIMEOUT,
    )?;
    let parsed: RemindersListResult =
        serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
    to_json_val(&parsed)
}

pub(super) fn handle_reminders_create(
    refs: &DataCapsRefs,
    rpc: &PluginHostRpc,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    if !section_enabled(&refs.settings, "reminders") {
        return Err(CapError::denied("reminders integration is disabled"));
    }
    let params: RemindersCreateParams = parse_required_params(params_json)?;
    let title = params.title.trim();
    if title.is_empty() || title.len() > MAX_REMINDER_TITLE_BYTES {
        return Err(CapError::invalid_params("invalid reminder title"));
    }
    if params.list.len() > MAX_REMINDER_LIST_BYTES || params.notes.len() > MAX_REMINDER_NOTES_BYTES
    {
        return Err(CapError::invalid_params("reminder field too long"));
    }
    refs.write_budget.check_and_record(plugin_id)?;
    let payload =
        serde_json::to_string(&params).map_err(|_| CapError::internal("encode failed"))?;
    let reply = rpc.call(
        plugin_id,
        PluginHostOp::RemindersCreate,
        payload,
        HOST_RPC_DEFAULT_TIMEOUT,
    )?;
    let parsed: RemindersCreateResult =
        serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
    to_json_val(&parsed)
}

pub(super) fn handle_contacts_search(
    refs: &DataCapsRefs,
    rpc: &PluginHostRpc,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    if !section_enabled(&refs.settings, "contacts") {
        return Err(CapError::denied("contacts integration is disabled"));
    }
    let mut params: ContactsSearchParams = parse_optional_params(params_json)?;
    if params.query.len() > MAX_QUERY_BYTES {
        return Err(CapError::invalid_params("query exceeds 256 bytes"));
    }
    params.limit = Some(params.limit.unwrap_or(20).clamp(1, 50));
    let payload =
        serde_json::to_string(&params).map_err(|_| CapError::internal("encode failed"))?;
    let reply = rpc.call(
        plugin_id,
        PluginHostOp::ContactsSearch,
        payload,
        HOST_RPC_DEFAULT_TIMEOUT,
    )?;
    let parsed: ContactsSearchResult =
        serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
    to_json_val(&parsed)
}

pub(super) fn handle_projects_list(
    refs: &DataCapsRefs,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: ProjectsListParams = parse_optional_params(params_json)?;
    if params.query.len() > MAX_QUERY_BYTES {
        return Err(CapError::invalid_params("query exceeds 256 bytes"));
    }
    let limit = usize::try_from(params.limit.unwrap_or(50).clamp(1, 100)).unwrap_or(50);
    let projects = refs
        .projects
        .as_deref()
        .map_or_default(|p| p.snapshot_for_plugin(&params.query, limit));
    to_json_val(&ProjectsListResult { projects })
}

pub(super) fn handle_git_repos_list(
    refs: &DataCapsRefs,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: GitReposListParams = parse_optional_params(params_json)?;
    if params.query.len() > MAX_QUERY_BYTES {
        return Err(CapError::invalid_params("query exceeds 256 bytes"));
    }
    let limit = usize::try_from(params.limit.unwrap_or(50).clamp(1, 100)).unwrap_or(50);
    let repos = refs
        .git_repos
        .as_deref()
        .map_or_default(|p| p.snapshot_for_plugin(&params.query, limit));
    to_json_val(&GitReposListResult { repos })
}

fn render_qr_svg(size: u32, modules: &str) -> String {
    let quiet = 4_usize;
    let vb = size.saturating_add(8);
    let bytes = modules.as_bytes();
    let n = usize::try_from(size).unwrap_or(0);
    let mut path = String::with_capacity(bytes.len() / 2);
    for y in 0..n {
        let row = &bytes[y * n..(y + 1) * n];
        let mut x = 0;
        while x < n {
            if row[x] == b'1' {
                let start = x;
                while x < n && row[x] == b'1' {
                    x += 1;
                }
                let run = x - start;
                let _ = write!(path, "M{},{}h{}v1h-{}z", start + quiet, y + quiet, run, run);
            } else {
                x += 1;
            }
        }
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vb} {vb}" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="#fff"/><path d="{path}" fill="#000"/></svg>"##
    )
}

pub(super) fn handle_util_qr(params_json: Option<&str>) -> Result<Value, CapError> {
    let params: UtilQrParams = parse_required_params(params_json)?;
    if params.text.is_empty() {
        return Err(CapError::invalid_params("qr text cannot be empty"));
    }
    let encoded = qr::encode(&params.text).map_err(|e| map_core_err(&e))?;
    let svg = render_qr_svg(encoded.size, &encoded.modules);
    to_json_val(&UtilQrResult {
        size: encoded.size,
        version: encoded.version,
        modules: encoded.modules,
        svg,
    })
}

pub(super) fn handle_util_rates(
    refs: &DataCapsRefs,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: UtilRatesParams = parse_required_params(params_json)?;
    let from_raw = params.from.trim();
    let to_raw = params.to.trim();
    if from_raw.is_empty() || to_raw.is_empty() || from_raw.len() > 16 || to_raw.len() > 16 {
        return Err(CapError::invalid_params("invalid currency code"));
    }
    let from_id = lookup_currency(from_raw)
        .ok_or_else(|| CapError::invalid_params("unknown source currency"))?;
    let to_id = lookup_currency(to_raw)
        .ok_or_else(|| CapError::invalid_params("unknown target currency"))?;
    let from = from_raw.to_ascii_uppercase();
    let to = to_raw.to_ascii_uppercase();
    if from_id == to_id {
        return to_json_val(&UtilRatesResult {
            from,
            to,
            rate: Some(1.0),
            source: "identity".to_owned(),
        });
    }
    let Some(rates) = &refs.rates else {
        return to_json_val(&UtilRatesResult {
            from,
            to,
            rate: None,
            source: "unavailable".to_owned(),
        });
    };
    let snap = rates.snapshot();
    let now_s = refs.clock.now_ms().div_euclid(1_000);
    let (rate, source) = match lookup_rate(from_id, to_id, &snap, now_s) {
        RateLookup::Ready {
            factor,
            source,
            refresh,
        } => {
            if !refresh.is_empty() && rates.is_online() {
                rates.want_current(refresh);
            }
            let src = match source {
                RateSource::Identity => "identity",
                RateSource::EcbDirect(_) | RateSource::EcbViaEur(_) => "ecb",
                RateSource::Frankfurter(_) => "frankfurter",
                RateSource::CoinGecko(_) => "coingecko",
            };
            (Some(factor), src)
        }
        RateLookup::Missing(need) => {
            if !need.is_empty() && rates.is_online() {
                rates.want_current(need);
            }
            (None, "unavailable")
        }
        RateLookup::Unsupported => (None, "unavailable"),
    };
    to_json_val(&UtilRatesResult {
        from,
        to,
        rate,
        source: source.to_owned(),
    })
}

pub(super) fn handle_util_calc(
    refs: &DataCapsRefs,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: UtilCalcParams = parse_required_params(params_json)?;
    if params.expr.len() > MAX_QUERY_BYTES {
        return Err(CapError::invalid_params("expression exceeds 256 bytes"));
    }
    let evaluated = refs
        .calculator
        .as_deref()
        .and_then(|c| c.evaluate_for_plugin(&params.expr));
    let (shown, copy) = match evaluated {
        Some((s, c)) => (Some(s), c),
        None => (None, None),
    };
    to_json_val(&UtilCalcResult { shown, copy })
}

pub(super) fn handle_util_translate(
    rpc: &PluginHostRpc,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: UtilTranslateParams = parse_required_params(params_json)?;
    if params.text.trim().is_empty() || params.text.len() > MAX_TRANSLATE_BYTES {
        return Err(CapError::invalid_params("invalid translation text"));
    }
    if params.to.trim().is_empty() || params.to.len() > MAX_LANG_BYTES {
        return Err(CapError::invalid_params("invalid target language"));
    }
    if params
        .from
        .as_deref()
        .is_some_and(|f| f.len() > MAX_LANG_BYTES)
    {
        return Err(CapError::invalid_params("invalid source language"));
    }
    let payload =
        serde_json::to_string(&params).map_err(|_| CapError::internal("encode failed"))?;
    let reply = rpc.call(
        plugin_id,
        PluginHostOp::Translate,
        payload,
        HOST_RPC_DEFAULT_TIMEOUT,
    )?;
    let parsed: UtilTranslateResult =
        serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
    to_json_val(&parsed)
}

pub(super) fn handle_util_define(
    rpc: &PluginHostRpc,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: UtilDefineParams = parse_required_params(params_json)?;
    let word = params.word.trim();
    if word.is_empty() || word.len() > MAX_DEFINE_BYTES {
        return Err(CapError::invalid_params("invalid word"));
    }
    let payload =
        serde_json::to_string(&params).map_err(|_| CapError::internal("encode failed"))?;
    let reply = rpc.call(
        plugin_id,
        PluginHostOp::DefineWord,
        payload,
        HOST_RPC_DEFAULT_TIMEOUT,
    )?;
    let parsed: UtilDefineResult =
        serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
    to_json_val(&parsed)
}
