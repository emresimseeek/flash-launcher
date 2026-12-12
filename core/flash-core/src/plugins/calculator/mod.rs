//! The calculator: our own small parser over the typed text, true division, unit conversions,
//! number bases, percent helpers, and the app's decimal separator or the `[calculator]` settings.
//! A result row leads the list (Pinned), copies on Enter and pastes on Alternate; it teaches
//! ranking nothing, because a result has no stable id.

mod bases;
mod clock_forms;
mod date_forms;
mod eval;
mod format;
pub mod locale;
mod math_fns;
mod parse;
mod percent;
mod places;
mod quantity;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_tests;
mod units;
pub(crate) mod zones;

use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind, SettingKind};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::calc_history::CalcHistoryPlugin;
use crate::rates::{
    CurrencyId, RateSource, RatesReason, RatesService, RatesSnapshot, SourceState,
    fresh::format_rate_date, lookup_fiat,
};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace, Shortcut,
    shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};
use crate::sync::lock;

pub use eval::{DecimalSeparator, Evaluated, evaluate, evaluate_at, evaluate_with_rem, precheck};
use eval::{EvalInput, EvaluatedKind, evaluate_any, write_any_result};
pub(crate) use format::is_number_copy;
pub use locale::{HourCycle, Locale, MAX_TIME_ZONE_BYTES};
pub use zones::{PINNED_TZDB_VERSION, first_zone_offset};

/// Whether `word` is a single-word unit name in the calculator's static unit table.
#[cfg(test)]
pub(crate) fn is_unit_name(word: &str) -> bool {
    units::lookup_unit(word).is_some()
}

const DECIMAL_SEPARATOR_KEY: &str = "decimal_separator";
const REM_PX_KEY: &str = "rem_px";
const HISTORY_KEY: &str = "history";
const ONLINE_RATES_KEY: &str = "online_rates";
const LOCAL_CURRENCY_KEY: &str = "local_currency";

/// Default root font size in pixels for CSS `rem` and `em` conversions (standard browser root).
pub const DEFAULT_REM_PX: u32 = 16;
/// Upper bound on `[calculator] rem_px` to keep CSS unit factors well-behaved.
pub const MAX_REM_PX: u32 = 1000;

/// The calculator's `[calculator]` section.
pub static CALCULATOR_SCHEMA: Schema = Schema {
    section: "calculator",
    settings: &[
        SettingDescriptor {
            key: DECIMAL_SEPARATOR_KEY,
            kind: SettingKind::String,
            default: "\"auto\"",
            doc: "Decimal separator for the calculator: \"auto\" follows the system, or \".\" or \",\".",
            check: Some(check_separator),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: REM_PX_KEY,
            kind: SettingKind::Integer,
            default: "16",
            doc: "Pixels per rem and em in the calculator's CSS conversions.",
            check: Some(check_rem_px),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: HISTORY_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Keep the calculations you copy or paste, to copy them again from Calculator History.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: ONLINE_RATES_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Fetch currency rates and the public IP address online when you use them.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: LOCAL_CURRENCY_KEY,
            kind: SettingKind::String,
            default: "\"auto\"",
            doc: "Local currency for bare amounts: \"auto\" follows the system, or an ISO 4217 code.",
            check: Some(check_local_currency),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

enum SeparatorSetting {
    Auto,
    Fixed(DecimalSeparator),
}

fn separator_of(text: &str) -> Option<SeparatorSetting> {
    match text {
        "auto" => Some(SeparatorSetting::Auto),
        "." => Some(SeparatorSetting::Fixed(DecimalSeparator::Dot)),
        "," => Some(SeparatorSetting::Fixed(DecimalSeparator::Comma)),
        _ => None,
    }
}

fn check_separator(value: &Value) -> Result<(), &'static str> {
    if value.as_str().and_then(separator_of).is_some() {
        Ok(())
    } else {
        Err("must be \"auto\", \".\" or \",\"")
    }
}

fn check_rem_px(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(v) if (1..=i64::from(MAX_REM_PX)).contains(&v) => Ok(()),
        _ => Err("must be an integer from 1 to 1000"),
    }
}

fn check_local_currency(value: &Value) -> Result<(), &'static str> {
    let Some(s) = value.as_str() else {
        return Err("must be \"auto\" or a 3-letter ISO 4217 currency code");
    };
    if s.eq_ignore_ascii_case("auto") || lookup_fiat(s).is_some() {
        Ok(())
    } else {
        Err("must be \"auto\" or a 3-letter ISO 4217 currency code")
    }
}

/// The calculator's one view: separator, `rem_px` scale, clock handle, resolved locale, and
/// optional rates service.
pub struct CalculatorView {
    sep: DecimalSeparator,
    rem_px: u32,
    clock: Arc<CoreClock>,
    locale: locale::ResolvedLocale,
    history_enabled: bool,
    rates: Option<Arc<RatesService>>,
    online_rates: bool,
    local_currency_override: Option<CurrencyId>,
}

impl std::fmt::Debug for CalculatorView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalculatorView")
            .field("sep", &self.sep)
            .field("rem_px", &self.rem_px)
            .field("online_rates", &self.online_rates)
            .finish_non_exhaustive()
    }
}

impl CalculatorView {
    fn effective_local_currency(&self) -> Option<CurrencyId> {
        self.local_currency_override.or(self.locale.currency)
    }

    fn rates_ctx<'a>(&self, snap: &'a RatesSnapshot, now_ms: i64) -> parse::RatesEvalCtx<'a> {
        parse::RatesEvalCtx {
            snap,
            now_s: now_ms.div_euclid(1000),
            local_currency: self.effective_local_currency(),
        }
    }
}

impl PluginView for CalculatorView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // Rejects ordinary words before any tokenising, so typing a name costs a byte scan.
        if !precheck(q.raw, self.sep) {
            return;
        }
        let now_ms = self.clock.now_ms();
        let snap = self
            .rates
            .as_ref()
            .filter(|_| self.online_rates)
            .map(|r| r.snapshot());
        let ctx = snap.as_deref().map(|s| self.rates_ctx(s, now_ms));
        let Some(outcome) = evaluate_any(q.raw, self.sep, self.rem_px, now_ms, &self.locale, ctx)
        else {
            return;
        };
        let slot = match outcome {
            EvaluatedKind::Calc { refresh, .. } => {
                if !refresh.is_empty()
                    && let Some(rates) = &self.rates
                    && self.online_rates
                {
                    rates.want_current(refresh);
                }
                0
            }
            EvaluatedKind::RatesMissing(need) => {
                if let Some(rates) = &self.rates
                    && self.online_rates
                {
                    rates.want_current(need);
                }
                // Avoid flickering a status row before the disk cache has been read once.
                if snap.as_deref().is_none_or(|s| !s.is_loaded) {
                    return;
                }
                1
            }
            EvaluatedKind::Time(_) | EvaluatedKind::Date(_) => 0,
        };
        out.push(Hit {
            tier: Tier::Pinned,
            score: 0,
            title_len: 0,
            key: "",
            plugin: PluginId::CALCULATOR,
            slot,
            key_index: NO_KEY,
            pick: f64::NEG_INFINITY,
            frecency: f64::NEG_INFINITY,
            exactness: 0,
        });
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let now_ms = self.clock.now_ms();
        let snap = self
            .rates
            .as_ref()
            .filter(|_| self.online_rates)
            .map(|r| r.snapshot());
        let ctx = snap.as_deref().map(|s| self.rates_ctx(s, now_ms));
        let trimmed = input.raw.trim();

        if hit.slot == 1 {
            let snap = snap.as_deref()?;
            let EvaluatedKind::RatesMissing(need) =
                evaluate_any(input.raw, self.sep, self.rem_px, now_ms, &self.locale, ctx)?
            else {
                return None;
            };
            let (title_text, opens_settings) =
                crate::rates::factor::status_row_for_need(need, snap);
            scratch.title.push_str(title_text);
            scratch.subtitle.push_str(trimmed);
            if opens_settings {
                scratch.arg.push_str("settings");
            }
            let RowScratch {
                title,
                subtitle,
                arg,
                ..
            } = scratch;
            return Some(Row {
                kind: RecordKind::Calc,
                title,
                subtitle,
                icon_key: "",
                accessory: "",
                stable_id: RATES_STATUS_ID,
                title_is_key: false,
                arg,
            });
        }

        // Evaluated again for the one visible row: deterministic, and the search stays free of
        // formatting work.
        let eval_input = EvalInput {
            sep: self.sep,
            rem_px: self.rem_px,
            now_ms,
            locale: &self.locale,
            rates: ctx,
        };
        let rate_source =
            write_any_result(input.raw, &eval_input, &mut scratch.arg, &mut scratch.title)?;
        scratch.subtitle.push_str(trimmed);
        let unix_secs = now_ms.div_euclid(1000);
        match rate_source {
            RateSource::EcbDirect(date) => {
                scratch.subtitle.push_str(" \u{00b7} ECB reference rate");
                format_rate_date(date, unix_secs, &mut scratch.accessory);
            }
            RateSource::EcbViaEur(date) => {
                scratch
                    .subtitle
                    .push_str(" \u{00b7} ECB reference rate via EUR");
                format_rate_date(date, unix_secs, &mut scratch.accessory);
            }
            RateSource::Frankfurter(date) => {
                scratch.subtitle.push_str(" \u{00b7} Frankfurter");
                format_rate_date(date, unix_secs, &mut scratch.accessory);
            }
            RateSource::CoinGecko(ts) => {
                crate::clock::age_of(now_ms, ts.saturating_mul(1000), &mut scratch.accessory);
            }
            RateSource::Identity => {}
        }
        if self.history_enabled {
            scratch.arg.push('\n');
            scratch.arg.push_str(trimmed);
        }
        let RowScratch {
            title,
            subtitle,
            accessory,
            arg,
            ..
        } = scratch;
        Some(Row {
            kind: RecordKind::Calc,
            title,
            subtitle,
            icon_key: "",
            accessory,
            stable_id: RESULT_ID,
            title_is_key: false,
            arg,
        })
    }
}

/// The id of the one result row; it only lives in the last block, never on disk, because the
/// calculator teaches ranking nothing and so nothing ever stores it.
const RESULT_ID: &str = "result";
/// Stable id of the transient rates status row (`Getting rates…` or failure notice).
const RATES_STATUS_ID: &str = "rates-status";

struct CalculatorState {
    sep: DecimalSeparator,
    rem_px: u32,
    locale: locale::ResolvedLocale,
    online_rates: bool,
    local_currency_override: Option<CurrencyId>,
}

/// Callback invoked when `[calculator] online_rates` changes so commands and public IP stay synced.
pub(crate) type OnlineRatesHook = Arc<dyn Fn(bool) + Send + Sync>;

/// The calculator plugin.
pub struct CalculatorPlugin {
    // The separator the app passed from the OS locale; `"auto"` follows it.
    system: DecimalSeparator,
    clock: Arc<CoreClock>,
    history: Option<Arc<CalcHistoryPlugin>>,
    history_enabled: bool,
    rates: Option<Arc<RatesService>>,
    on_online_rates: Mutex<Option<OnlineRatesHook>>,
    state: Mutex<CalculatorState>,
    // A settings or locale change swaps in a new view; a query holds the one it pinned.
    view: ArcSwap<CalculatorView>,
}

impl CalculatorPlugin {
    /// A calculator reading and writing numbers with `sep` and the system clock.
    #[must_use]
    pub fn new(sep: DecimalSeparator) -> Self {
        Self::with_clock(sep, Arc::new(CoreClock::system()))
    }

    /// A calculator using an explicit clock (shared with `Core`).
    #[must_use]
    pub fn with_clock(sep: DecimalSeparator, clock: Arc<CoreClock>) -> Self {
        Self::with_history(sep, clock, None, false)
    }

    /// A calculator wired with optional history recording and the history opt-in bit.
    #[must_use]
    pub fn with_history(
        sep: DecimalSeparator,
        clock: Arc<CoreClock>,
        history: Option<Arc<CalcHistoryPlugin>>,
        history_enabled: bool,
    ) -> Self {
        Self::with_services(sep, clock, history, history_enabled, None)
    }

    /// A calculator wired with optional history recording and optional online rates service.
    #[must_use]
    pub fn with_services(
        sep: DecimalSeparator,
        clock: Arc<CoreClock>,
        history: Option<Arc<CalcHistoryPlugin>>,
        history_enabled: bool,
        rates: Option<Arc<RatesService>>,
    ) -> Self {
        let locale = locale::ResolvedLocale::default();
        let online_rates = rates.as_ref().is_none_or(|r| r.is_online());
        let view = CalculatorView {
            sep,
            rem_px: DEFAULT_REM_PX,
            clock: Arc::clone(&clock),
            locale: locale.clone(),
            history_enabled,
            rates: rates.clone(),
            online_rates,
            local_currency_override: None,
        };
        Self {
            system: sep,
            clock,
            history,
            history_enabled,
            rates,
            on_online_rates: Mutex::new(None),
            state: Mutex::new(CalculatorState {
                sep,
                rem_px: DEFAULT_REM_PX,
                locale,
                online_rates,
                local_currency_override: None,
            }),
            view: ArcSwap::from_pointee(view),
        }
    }

    /// Registers a hook called whenever `[calculator] online_rates` changes.
    pub(crate) fn set_online_rates_hook(&self, hook: OnlineRatesHook) {
        *lock(&self.on_online_rates) = Some(hook);
    }

    /// Evaluates `expr` for `ctx.util.calc` using the live locale, decimal separator, clock, and
    /// cached currency rates, returning `(formatted_result, copy_value)` when recognized.
    #[must_use]
    pub(crate) fn evaluate_for_plugin(&self, expr: &str) -> Option<(String, Option<String>)> {
        let view = self.view.load();
        if !precheck(expr, view.sep) {
            return None;
        }
        let now_ms = view.clock.now_ms();
        let snap = view
            .rates
            .as_ref()
            .filter(|_| view.online_rates)
            .map(|r| r.snapshot());
        let rates_ctx = snap.as_deref().map(|s| view.rates_ctx(s, now_ms));
        let eval_input = EvalInput {
            sep: view.sep,
            rem_px: view.rem_px,
            now_ms,
            locale: &view.locale,
            rates: rates_ctx,
        };
        let mut copy_val = String::new();
        let mut display = String::new();
        write_any_result(expr, &eval_input, &mut copy_val, &mut display)?;
        let raw_value = (!copy_val.is_empty()).then_some(copy_val);
        Some((display, raw_value))
    }

    fn rebuild_view(&self, st: &CalculatorState) {
        self.view.store(Arc::new(CalculatorView {
            sep: st.sep,
            rem_px: st.rem_px,
            clock: Arc::clone(&self.clock),
            locale: st.locale.clone(),
            history_enabled: self.history_enabled,
            rates: self.rates.clone(),
            online_rates: st.online_rates,
            local_currency_override: st.local_currency_override,
        }));
    }

    /// Applies the effective `[calculator]` values: the start-up delivery and every change.
    pub(crate) fn apply_settings(&self, values: &Table) {
        let sep = match values
            .get(DECIMAL_SEPARATOR_KEY)
            .and_then(Value::as_str)
            .and_then(separator_of)
        {
            Some(SeparatorSetting::Fixed(sep)) => sep,
            Some(SeparatorSetting::Auto) | None => self.system,
        };
        let rem_px = values
            .get(REM_PX_KEY)
            .and_then(Value::as_integer)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| (1..=MAX_REM_PX).contains(&v))
            .unwrap_or(DEFAULT_REM_PX);
        let history_on = values
            .get(HISTORY_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let online_rates = values
            .get(ONLINE_RATES_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let local_currency_override = values
            .get(LOCAL_CURRENCY_KEY)
            .and_then(Value::as_str)
            .and_then(|s| {
                if s.eq_ignore_ascii_case("auto") {
                    None
                } else {
                    lookup_fiat(s).map(CurrencyId::Fiat)
                }
            });
        if let Some(history) = &self.history {
            history.set_recording(history_on);
        }
        if let Some(rates) = &self.rates {
            rates.set_online_rates(online_rates);
        }
        if let Some(hook) = lock(&self.on_online_rates).clone() {
            hook(online_rates);
        }
        let mut st = lock(&self.state);
        st.sep = sep;
        st.rem_px = rem_px;
        st.online_rates = online_rates;
        st.local_currency_override = local_currency_override;
        self.rebuild_view(&st);
    }

    /// Updates the local time zone, hour cycle, and regional currency. Returns `(changed, unknown_zone)`.
    pub(crate) fn set_locale(&self, locale: &Locale) -> (bool, bool) {
        let (resolved, unknown_zone) = locale::ResolvedLocale::resolve(locale);
        let mut st = lock(&self.state);
        if st.locale == resolved {
            return (false, unknown_zone);
        }
        st.locale = resolved;
        self.rebuild_view(&st);
        (true, unknown_zone)
    }

    /// Returns the currently resolved IANA time zone (if known) and whether 12-hour format is set.
    #[must_use]
    pub(crate) fn current_locale_tz(&self) -> (Option<jiff::tz::TimeZone>, bool) {
        let view = self.view.load();
        let tz = match &view.locale.zone {
            Some(zones::Zone::Iana(z)) => Some(z.clone()),
            Some(zones::Zone::Fixed(secs)) => jiff::tz::Offset::from_seconds(*secs)
                .ok()
                .map(jiff::tz::TimeZone::fixed),
            None => None,
        };
        (tz, view.locale.hour_cycle.is_twelve())
    }
}

pub(crate) const ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Answer",
        "Copy Answer",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Paste",
        "Paste",
    )),
];

const SHOW_HISTORY: RowAction =
    RowAction::other(RowActionKind::ShowCalcHistory, None, "Show History");
const OPEN_SETTINGS: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Open Settings", "Open Settings");

impl Plugin for CalculatorPlugin {
    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == RATES_STATUS_ID {
            if let Some(rates) = &self.rates {
                let snap = rates.snapshot();
                let opens_settings = matches!(
                    snap.coingecko_state,
                    SourceState::Failed {
                        reason: RatesReason::KeyRejected,
                        ..
                    }
                ) || (!snap.coingecko_key_stored
                    && matches!(
                        snap.coingecko_state,
                        SourceState::Failed {
                            reason: RatesReason::Limited | RatesReason::Blocked,
                            ..
                        }
                    ));
                if opens_settings {
                    out.push(OPEN_SETTINGS);
                }
            }
            return;
        }
        out.extend(ACTIONS);
        if self.history_enabled {
            out.push(SHOW_HISTORY);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
    }

    fn id(&self) -> u16 {
        PluginId::CALCULATOR
    }

    fn name(&self) -> &'static str {
        "calculator"
    }

    fn source_title(&self) -> Option<&'static str> {
        Some("Calculator")
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full() as Arc<dyn PluginView>
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&CALCULATOR_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::SettingsChanged { section, values }
                if *section == CALCULATOR_SCHEMA.section =>
            {
                self.apply_settings(values);
                // A shown result may now read with the other separator or rem_px scale.
                Ok(Reply::Changed)
            }
            _ => Ok(Reply::None),
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if stable_id == RATES_STATUS_ID {
            if pick == Pick::Primary && arg == "settings" {
                return Ok(Action::FlashCommand("settings".to_owned()));
            }
            return Ok(Action::None);
        }
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let (answer, expr) = if self.history_enabled {
            arg.split_once('\n').unwrap_or((arg, ""))
        } else {
            (arg, "")
        };
        if answer.is_empty() {
            return Err(Error::NotFound { what: "result" });
        }
        if self.history_enabled
            && !expr.is_empty()
            && let Some(history) = &self.history
        {
            history.record(expr, answer);
        }
        // Enter copies; Alternate pastes bare numbers with PasteCalcResult and formatted values
        // (units, bases, percents) with PasteText.
        Ok(if pick == Pick::Alternate {
            if format::is_number_copy(answer) {
                Action::PasteCalcResult(answer.to_owned())
            } else {
                Action::PasteText(answer.to_owned())
            }
        } else {
            Action::CopyText(answer.to_owned())
        })
    }

    fn learns(&self) -> bool {
        false
    }
}
