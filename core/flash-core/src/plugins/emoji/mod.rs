//! Built-in static Unicode CLDR emoji plugin (`PluginId::EMOJI`, `Scope::Emoji`).
//!
//! Zero heap allocation at startup, idle, and search: the catalog is compiled into static data,
//! skin-tone settings are tracked atomically, and frequently picked emojis rank first via frecency.

pub mod data;
#[cfg(test)]
mod tests;
pub mod view;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use arc_swap::ArcSwap;

use self::data::EMOJIS;
use self::view::{EmojiView, apply_skin_tone};
use crate::abi::{Pick, PluginId, Scope, SettingKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, SHORTCUT_MOD_SHIFT,
    Shortcut, ShortcutKey, shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Value};

const SKIN_TONE_KEY: &str = "skin_tone";

/// `[emoji]` section schema in `config.toml`.
pub const EMOJI_SCHEMA: Schema = Schema {
    section: "emoji",
    settings: &[SettingDescriptor {
        key: SKIN_TONE_KEY,
        kind: SettingKind::String,
        default: "\"default\"",
        doc: "Skin tone for people and hand emojis: \"default\", \"light\", \"medium_light\", \"medium\", \"medium_dark\" or \"dark\".",
        check: Some(check_skin_tone),
        sync: SyncRule::PLAIN,
    }],
    check: None,
};

fn check_skin_tone(value: &Value) -> Result<(), &'static str> {
    let valid = matches!(
        value.as_str(),
        Some("default" | "light" | "medium_light" | "medium" | "medium_dark" | "dark")
    );
    if valid {
        Ok(())
    } else {
        Err(
            "must be \"default\", \"light\", \"medium_light\", \"medium\", \"medium_dark\" or \"dark\"",
        )
    }
}

/// Category filter parsed from `SearchRequest.tag` in `Scope::Emoji`.
#[repr(usize)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EmojiCategory {
    /// Every Unicode category.
    #[default]
    All = 0,
    /// `"Smileys & Emotion"`.
    Smileys = 1,
    /// `"People & Body"`.
    People = 2,
    /// `"Animals & Nature"`.
    Nature = 3,
    /// `"Food & Drink"`.
    Food = 4,
    /// `"Travel & Places"`.
    Travel = 5,
    /// `"Activities"`.
    Activities = 6,
    /// `"Objects"`.
    Objects = 7,
    /// `"Symbols"`.
    Symbols = 8,
    /// `"Flags"`.
    Flags = 9,
}

impl EmojiCategory {
    const ALL_CATEGORIES: [Self; 10] = [
        Self::All,
        Self::Smileys,
        Self::People,
        Self::Nature,
        Self::Food,
        Self::Travel,
        Self::Activities,
        Self::Objects,
        Self::Symbols,
        Self::Flags,
    ];

    /// Parses a pill label, slug, or folded category name into `EmojiCategory`.
    #[must_use]
    pub fn parse_tag(tag: &str) -> Self {
        match tag {
            "smileys" | "smileys & emotion" => Self::Smileys,
            "people" | "people & body" => Self::People,
            "nature" | "animals" | "animals & nature" => Self::Nature,
            "food" | "food & drink" => Self::Food,
            "travel" | "travel & places" => Self::Travel,
            "activities" => Self::Activities,
            "objects" => Self::Objects,
            "symbols" => Self::Symbols,
            "flags" => Self::Flags,
            _ => Self::All,
        }
    }

    /// Canonical Unicode CLDR category string, or `None` for `All`.
    #[must_use]
    pub const fn category_name(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Smileys => Some("Smileys & Emotion"),
            Self::People => Some("People & Body"),
            Self::Nature => Some("Animals & Nature"),
            Self::Food => Some("Food & Drink"),
            Self::Travel => Some("Travel & Places"),
            Self::Activities => Some("Activities"),
            Self::Objects => Some("Objects"),
            Self::Symbols => Some("Symbols"),
            Self::Flags => Some("Flags"),
        }
    }
}

/// Active Fitzpatrick skin tone modifier for `[emoji] skin_tone`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SkinTone {
    /// Yellow/neutral default without modifier.
    #[default]
    Default = 0,
    /// Light (`U+1F3FB`).
    Light = 1,
    /// Medium-light (`U+1F3FC`).
    MediumLight = 2,
    /// Medium (`U+1F3FD`).
    Medium = 3,
    /// Medium-dark (`U+1F3FE`).
    MediumDark = 4,
    /// Dark (`U+1F3FF`).
    Dark = 5,
}

impl SkinTone {
    /// Parses a `[emoji] skin_tone` string, falling back to `Default`.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "medium_light" => Self::MediumLight,
            "medium" => Self::Medium,
            "medium_dark" => Self::MediumDark,
            "dark" => Self::Dark,
            _ => Self::Default,
        }
    }

    const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Light,
            2 => Self::MediumLight,
            3 => Self::Medium,
            4 => Self::MediumDark,
            5 => Self::Dark,
            _ => Self::Default,
        }
    }

    /// Returns the Unicode Fitzpatrick modifier scalar for this tone, or `None` for default.
    #[must_use]
    pub const fn modifier_char(self) -> Option<char> {
        match self {
            Self::Default => None,
            Self::Light => Some('\u{1F3FB}'),
            Self::MediumLight => Some('\u{1F3FC}'),
            Self::Medium => Some('\u{1F3FD}'),
            Self::MediumDark => Some('\u{1F3FE}'),
            Self::Dark => Some('\u{1F3FF}'),
        }
    }
}

pub(crate) const ACTIONS: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Paste Emoji",
        "Paste Emoji",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Emoji",
        "Copy Emoji",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Action3,
        Shortcut::primary(ShortcutKey::Letter(b'C'), SHORTCUT_MOD_SHIFT),
        "Copy Name",
        "",
    )),
];

fn build_views(tone: SkinTone) -> [Arc<EmojiView>; EmojiCategory::ALL_CATEGORIES.len()] {
    EmojiCategory::ALL_CATEGORIES.map(|category| Arc::new(EmojiView::with_category(tone, category)))
}

/// Built-in static Unicode emoji search plugin (`PluginId::EMOJI`, `Scope::Emoji`).
pub struct EmojiPlugin {
    enabled: bool,
    skin_tone: AtomicU8,
    views: ArcSwap<[Arc<EmojiView>; EmojiCategory::ALL_CATEGORIES.len()]>,
}

impl EmojiPlugin {
    /// Creates the emoji plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            skin_tone: AtomicU8::new(SkinTone::Default as u8),
            views: ArcSwap::from_pointee(build_views(SkinTone::Default)),
        }
    }

    /// Applies initial `[emoji]` settings read at core startup.
    pub fn apply_settings(&self, values: &crate::settings::Table) {
        let tone = values
            .get(SKIN_TONE_KEY)
            .and_then(Value::as_str)
            .map_or_default(SkinTone::parse);
        self.set_tone(tone);
    }

    fn set_tone(&self, tone: SkinTone) -> bool {
        let next = tone as u8;
        let prev = self.skin_tone.swap(next, Ordering::AcqRel);
        if prev == next {
            return false;
        }
        self.views.store(Arc::new(build_views(tone)));
        true
    }

    fn current_tone(&self) -> SkinTone {
        SkinTone::from_u8(self.skin_tone.load(Ordering::Acquire))
    }
}

impl Plugin for EmojiPlugin {
    fn id(&self) -> u16 {
        PluginId::EMOJI
    }

    fn name(&self) -> &'static str {
        "emoji"
    }

    fn scope(&self) -> Scope {
        Scope::Emoji
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.enabled && scope == Scope::Emoji
    }

    fn row_cap(&self, _scope: Scope) -> Option<usize> {
        None
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let view: Arc<EmojiView> = Arc::clone(&self.views.load()[EmojiCategory::All as usize]);
        view
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        let category = if scope == Scope::Emoji {
            EmojiCategory::parse_tag(tag)
        } else {
            EmojiCategory::All
        };
        let view: Arc<EmojiView> = Arc::clone(&self.views.load()[category as usize]);
        view
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&EMOJI_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == EMOJI_SCHEMA.section
        {
            let tone = values
                .get(SKIN_TONE_KEY)
                .and_then(Value::as_str)
                .map_or_default(SkinTone::parse);
            if self.set_tone(tone) {
                return Ok(Reply::Changed);
            }
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&ACTIONS, out);
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let entry = EMOJIS
            .iter()
            .find(|e| e.id == stable_id)
            .ok_or(Error::NotFound { what: "emoji" })?;
        let mut glyph = String::with_capacity(entry.glyph.len() + 4);
        apply_skin_tone(
            entry.glyph,
            entry.supports_skin_tone,
            self.current_tone(),
            &mut glyph,
        );
        match pick {
            Pick::Primary => Ok(Action::PasteText(glyph)),
            Pick::Alternate => Ok(Action::CopyText(glyph)),
            Pick::Action3 => Ok(Action::CopyText(entry.name_en.to_owned())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}
