//! Public IP plugin: answers exact root queries (`my ip`, `public ip`, etc.) live after the
//! rates worker's 300 ms debounce settle. Addresses live in RAM only and are cleared on idle exit.

use std::fmt::Write as _;
use std::sync::Arc;

use flash_search::{Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind};
use crate::action::Action;
use crate::clock::{CoreClock, age_of};
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::rates::{RatesNeed, RatesReason, RatesService, SourceState, fresh::is_public_ip_fresh};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};

const SLOT_V4: u32 = 0;
const SLOT_V6: u32 = 1;
const SLOT_STATUS: u32 = 2;

const ID_V4: &str = "v4";
const ID_V6: &str = "v6";
const ID_STATUS: &str = "status";

const COPY_ADDRESS: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Copy Address", "Copy Address");
const PASTE_ADDRESS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Paste Address",
    "Paste Address",
);

const ADDRESS_ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(COPY_ADDRESS),
    ActionSpec::Fixed(PASTE_ADDRESS),
];

/// Exact folded & trimmed root phrases that trigger live public IP rows.
const PHRASES: &[&str] = &[
    "my ip",
    "public ip",
    "external ip",
    "what is my ip",
    "whats my ip",
    "my ip address",
    "public ip address",
];

/// Returns `true` when `raw` (trimmed and ASCII-folded) equals one of the public IP trigger
/// phrases. Allocates nothing.
#[must_use]
pub fn is_public_ip_phrase(raw: &str) -> bool {
    let trimmed = raw.trim();
    let len = trimmed.len();
    if !(5..=17).contains(&len) {
        return false;
    }
    // Fast lead-byte reject so ordinary queries cost one byte check.
    let first = trimmed.as_bytes()[0].to_ascii_lowercase();
    if !matches!(first, b'm' | b'p' | b'e' | b'w') {
        return false;
    }
    PHRASES.iter().any(|&p| trimmed.eq_ignore_ascii_case(p))
}

/// Public IP root plugin.
pub struct PublicIpPlugin {
    clock: Arc<CoreClock>,
    rates: Option<Arc<RatesService>>,
    view: Arc<PublicIpView>,
}

struct PublicIpView {
    clock: Arc<CoreClock>,
    rates: Option<Arc<RatesService>>,
}

impl PublicIpPlugin {
    /// Creates the plugin. When `rates` is `None`, it produces no rows and makes no requests.
    #[must_use]
    pub fn new(clock: Arc<CoreClock>, rates: Option<Arc<RatesService>>) -> Self {
        let view = Arc::new(PublicIpView {
            clock: Arc::clone(&clock),
            rates: rates.clone(),
        });
        Self { clock, rates, view }
    }
}

impl PluginView for PublicIpView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if !is_public_ip_phrase(q.raw) {
            return;
        }
        let Some(rates) = &self.rates else {
            return;
        };
        if !rates.is_online() {
            return;
        }
        let now_s = self.clock.now_ms().div_euclid(1000);
        let snap = rates.snapshot();
        let needs_fetch = snap
            .public_ip
            .is_none_or(|ip| !is_public_ip_fresh(ip.checked_at, now_s));
        if needs_fetch {
            rates.want_current(RatesNeed {
                public_ip: true,
                ..RatesNeed::default()
            });
        }

        if snap.public_ip.is_some() {
            push_pinned(out, SLOT_V4);
            push_pinned(out, SLOT_V6);
        } else {
            push_pinned(out, SLOT_STATUS);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let rates = self.rates.as_ref()?;
        if !rates.is_online() {
            return None;
        }
        let now_ms = self.clock.now_ms();
        let snap = rates.snapshot();

        match hit.slot {
            SLOT_V4 => {
                let ip = snap.public_ip?;
                if let Some(v4) = ip.ipv4 {
                    let _ = write!(scratch.title, "{v4}");
                    scratch.arg.push_str(&scratch.title);
                } else {
                    scratch.title.push_str("No public IPv4 address");
                }
                scratch.subtitle.push_str("Public IPv4");
                age_of(
                    now_ms,
                    ip.checked_at.saturating_mul(1000),
                    &mut scratch.accessory,
                );
                let RowScratch {
                    title,
                    subtitle,
                    accessory,
                    arg,
                    ..
                } = scratch;
                Some(Row {
                    kind: RecordKind::IpAddress,
                    title,
                    subtitle,
                    icon_key: "ip.public",
                    accessory,
                    stable_id: ID_V4,
                    title_is_key: false,
                    arg,
                })
            }
            SLOT_V6 => {
                let ip = snap.public_ip?;
                if let Some(v6) = ip.ipv6 {
                    let _ = write!(scratch.title, "{v6}");
                    scratch.arg.push_str(&scratch.title);
                } else {
                    scratch.title.push_str("No public IPv6 address");
                }
                scratch.subtitle.push_str("Public IPv6");
                age_of(
                    now_ms,
                    ip.checked_at.saturating_mul(1000),
                    &mut scratch.accessory,
                );
                let RowScratch {
                    title,
                    subtitle,
                    accessory,
                    arg,
                    ..
                } = scratch;
                Some(Row {
                    kind: RecordKind::IpAddress,
                    title,
                    subtitle,
                    icon_key: "ip.public",
                    accessory,
                    stable_id: ID_V6,
                    title_is_key: false,
                    arg,
                })
            }
            SLOT_STATUS => {
                let title_text = match snap.public_ip_state {
                    SourceState::Failed { reason, .. } => status_words(reason),
                    SourceState::Idle | SourceState::Fetching => {
                        "Checking your public IP address\u{2026}"
                    }
                };
                scratch.title.push_str(title_text);
                scratch.subtitle.push_str("Public IP");
                let RowScratch {
                    title,
                    subtitle,
                    arg,
                    ..
                } = scratch;
                Some(Row {
                    kind: RecordKind::IpAddress,
                    title,
                    subtitle,
                    icon_key: "ip.public",
                    accessory: "",
                    stable_id: ID_STATUS,
                    title_is_key: false,
                    arg,
                })
            }
            _ => None,
        }
    }
}

fn push_pinned(out: &mut Sink<'_>, slot: u32) {
    out.push(Hit {
        tier: Tier::Pinned,
        score: 0,
        title_len: 0,
        key: "",
        plugin: PluginId::PUBLIC_IP,
        slot,
        key_index: NO_KEY,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    });
}

fn status_words(reason: RatesReason) -> &'static str {
    match reason {
        RatesReason::Proxy | RatesReason::ProxyAutoUnsupported => {
            "Couldn't check your public IP address. The proxy refused the connection."
        }
        RatesReason::Offline | RatesReason::Tls => {
            "Couldn't check your public IP address. Flash can't reach the service."
        }
        _ => "Couldn't check your public IP address. Try again later.",
    }
}

impl Plugin for PublicIpPlugin {
    fn id(&self) -> u16 {
        PluginId::PUBLIC_IP
    }

    fn name(&self) -> &'static str {
        "public_ip"
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.view) as Arc<dyn PluginView>
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let Some(rates) = &self.rates else {
            return;
        };
        let snap = rates.snapshot();
        let has_addr = match (stable_id, snap.public_ip) {
            (ID_V4, Some(ip)) => ip.ipv4.is_some(),
            (ID_V6, Some(ip)) => ip.ipv6.is_some(),
            _ => false,
        };
        if has_addr {
            out.extend(ADDRESS_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ADDRESS_ACTIONS, out);
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let _ = (&self.clock, stable_id);
        if arg.is_empty() {
            return Ok(Action::None);
        }
        match pick {
            Pick::Primary => Ok(Action::CopyText(arg.to_owned())),
            Pick::Alternate => Ok(Action::PasteText(arg.to_owned())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn learns(&self) -> bool {
        false
    }
}
