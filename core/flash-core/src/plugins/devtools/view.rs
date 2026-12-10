//! Search view for the `devtools` plugin: typed `#hex` colours, keyword-with-argument generators,
//! and title-matched generator rows.

use std::fmt::Write;
use std::sync::Arc;

use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{PluginId, RecordKind};
use crate::devtools::color::{format_hex, format_hsl, format_rgb, format_swatch_key, parse_hex};
use crate::devtools::dice::{
    KeywordQuery, RANDOM_DEFAULT_MAX, flip_coin, parse_keyword_query, roll_dice,
};
use crate::devtools::random::{RandomStream, draw_i64_range};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};

pub(super) const SLOT_TITLE_RANDOM: u32 = 0;
pub(super) const SLOT_TITLE_COIN: u32 = 1;
pub(super) const SLOT_TITLE_DICE: u32 = 2;
pub(super) const SLOT_TITLE_PASSWORD: u32 = 3;
pub(super) const SLOT_COLOR_HEX: u32 = 4;
pub(super) const SLOT_COLOR_RGB: u32 = 5;
pub(super) const SLOT_COLOR_HSL: u32 = 6;
pub(super) const SLOT_KW_RANDOM: u32 = 7;
pub(super) const SLOT_KW_DICE: u32 = 8;
pub(super) const SLOT_KW_PASSWORD: u32 = 9;

/// Titles for the four title-matched generator rows (no alt names, so apps like Passwords and
/// Coinbase keep their Prefix tier above `WordStart` matches on bare keywords).
const TITLES: [&str; 4] = [
    "Random Number",
    "Flip a Coin",
    "Roll Dice",
    "Generate Password",
];

/// Immutable snapshot of the `devtools` plugin's view.
pub struct DevToolsView {
    keys: KeySet,
    random: Option<Arc<RandomStream>>,
    password_length: usize,
    password_symbols: bool,
}

impl DevToolsView {
    /// Builds a view from the shared random stream and current `[devtools]` settings.
    #[must_use]
    pub fn new(
        random: Option<Arc<RandomStream>>,
        password_length: usize,
        password_symbols: bool,
    ) -> Self {
        let mut builder = KeySet::builder();
        for title in TITLES {
            builder.push_item(title, &[]);
        }
        Self {
            keys: builder.build(),
            random,
            password_length,
            password_symbols,
        }
    }

    fn build_color_row<'a>(
        slot: u32,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let color = parse_hex(input.raw)?;
        let (subtitle, stable_id) = match slot {
            SLOT_COLOR_HEX => {
                format_hex(color, &mut scratch.title);
                ("Hex", "color.hex")
            }
            SLOT_COLOR_RGB => {
                format_rgb(color, &mut scratch.title);
                ("RGB", "color.rgb")
            }
            SLOT_COLOR_HSL => {
                format_hsl(color, &mut scratch.title);
                ("HSL", "color.hsl")
            }
            _ => return None,
        };
        format_swatch_key(color, &mut scratch.icon_key);
        scratch.arg.push_str(&scratch.title);
        let RowScratch {
            title,
            icon_key,
            arg,
            ..
        } = scratch;
        Some(Row {
            kind: RecordKind::Color,
            title,
            subtitle,
            icon_key,
            accessory: "",
            stable_id,
            title_is_key: false,
            arg,
        })
    }

    fn build_random_row<'a>(
        stream: &RandomStream,
        min: i64,
        max: i64,
        query_no: u64,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let _ = write!(scratch.stable_id, "{min}..={max}");
        let mut reader = stream.row_reader(query_no, "random", &scratch.stable_id);
        scratch.stable_id.clear();
        let value = draw_i64_range(&mut reader, min, max);
        let _ = write!(scratch.title, "{value}");
        let _ = write!(scratch.subtitle, "Random number from {min} to {max}");
        scratch.arg.push_str(&scratch.title);
        let RowScratch {
            title,
            subtitle,
            arg,
            ..
        } = scratch;
        Row {
            kind: RecordKind::Generator,
            title,
            subtitle,
            icon_key: "devtools.random",
            accessory: "",
            stable_id: "random",
            title_is_key: false,
            arg,
        }
    }

    fn build_coin_row<'a>(
        stream: &RandomStream,
        query_no: u64,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let mut reader = stream.row_reader(query_no, "coin", "");
        let face = flip_coin(&mut reader);
        scratch.arg.push_str(face);
        Row {
            kind: RecordKind::Generator,
            title: face,
            subtitle: "Flip a Coin",
            icon_key: "devtools.coin",
            accessory: "",
            stable_id: "coin",
            title_is_key: false,
            arg: &scratch.arg,
        }
    }

    fn build_dice_row<'a>(
        stream: &RandomStream,
        count: u32,
        sides: u32,
        query_no: u64,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let _ = write!(scratch.stable_id, "{count}d{sides}");
        let mut reader = stream.row_reader(query_no, "dice", &scratch.stable_id);
        scratch.stable_id.clear();
        let total = roll_dice(&mut reader, count, sides, &mut scratch.subtitle);
        let _ = write!(scratch.title, "{total}");
        scratch.arg.push_str(&scratch.title);
        let RowScratch {
            title,
            subtitle,
            arg,
            ..
        } = scratch;
        Row {
            kind: RecordKind::Generator,
            title,
            subtitle,
            icon_key: "devtools.dice",
            accessory: "",
            stable_id: "dice",
            title_is_key: false,
            arg,
        }
    }

    fn build_password_row<'a>(
        &self,
        len: usize,
        title_is_key: bool,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let classes = if self.password_symbols {
            "letters, digits, symbols"
        } else {
            "letters and digits"
        };
        let _ = write!(scratch.subtitle, "{len} characters: {classes}");
        let _ = write!(scratch.arg, "{len}");
        let RowScratch { subtitle, arg, .. } = scratch;
        Row {
            kind: RecordKind::Generator,
            title: "Generate Password",
            subtitle,
            icon_key: "devtools.password",
            accessory: "",
            stable_id: "password",
            title_is_key,
            arg,
        }
    }
}

fn push_synthetic(out: &mut Sink<'_>, slot: u32, tier: Tier, score: u16) {
    out.push(Hit {
        tier,
        score,
        title_len: 0,
        key: "",
        plugin: PluginId::DEVTOOLS,
        slot,
        key_index: NO_KEY,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    });
}

impl PluginView for DevToolsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.random.is_none() {
            return;
        }
        let first_non_space = q.raw.bytes().find(|b| !b.is_ascii_whitespace());
        if first_non_space == Some(b'#') && parse_hex(q.raw).is_some() {
            push_synthetic(out, SLOT_COLOR_HEX, Tier::Pinned, 3);
            push_synthetic(out, SLOT_COLOR_RGB, Tier::Pinned, 2);
            push_synthetic(out, SLOT_COLOR_HSL, Tier::Pinned, 1);
            return;
        }
        if let Some(kw) = parse_keyword_query(q.raw) {
            let slot = match kw {
                KeywordQuery::Random { .. } => SLOT_KW_RANDOM,
                KeywordQuery::Dice { .. } => SLOT_KW_DICE,
                KeywordQuery::Password { .. } => SLOT_KW_PASSWORD,
            };
            push_synthetic(out, slot, Tier::Exact, 0);
            return;
        }
        search_keys(&self.keys, PluginId::DEVTOOLS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let stream = self.random.as_deref()?;
        match hit.slot {
            SLOT_COLOR_HEX | SLOT_COLOR_RGB | SLOT_COLOR_HSL => {
                Self::build_color_row(hit.slot, input, scratch)
            }
            SLOT_TITLE_RANDOM => Some(Self::build_random_row(
                stream,
                1,
                RANDOM_DEFAULT_MAX,
                input.query_no,
                scratch,
            )),
            SLOT_KW_RANDOM => match parse_keyword_query(input.raw)? {
                KeywordQuery::Random { min, max } => Some(Self::build_random_row(
                    stream,
                    min,
                    max,
                    input.query_no,
                    scratch,
                )),
                _ => None,
            },
            SLOT_TITLE_COIN => Some(Self::build_coin_row(stream, input.query_no, scratch)),
            SLOT_TITLE_DICE => Some(Self::build_dice_row(stream, 1, 6, input.query_no, scratch)),
            SLOT_KW_DICE => match parse_keyword_query(input.raw)? {
                KeywordQuery::Dice { count, sides } => Some(Self::build_dice_row(
                    stream,
                    count,
                    sides,
                    input.query_no,
                    scratch,
                )),
                _ => None,
            },
            SLOT_TITLE_PASSWORD => {
                Some(self.build_password_row(self.password_length, true, scratch))
            }
            SLOT_KW_PASSWORD => match parse_keyword_query(input.raw)? {
                KeywordQuery::Password { len } => {
                    Some(self.build_password_row(len, false, scratch))
                }
                _ => None,
            },
            _ => None,
        }
    }
}
