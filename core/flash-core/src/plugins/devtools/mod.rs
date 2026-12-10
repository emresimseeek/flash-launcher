//! The `devtools` plugin: typed `#hex` colour rows, random numbers, coin flips, dice rolls,
//! and on-Enter password generation.

mod view;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use arc_swap::ArcSwap;
use flash_search::FoldedQuery;

use crate::abi::{Pick, PluginId, Scope, SettingKind};
use crate::action::Action;
use crate::devtools::password::{
    PASSWORD_DEFAULT_LEN, PASSWORD_MAX_LEN, PASSWORD_MIN_LEN, generate_password,
};
use crate::devtools::random::RandomStream;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value};

pub use view::DevToolsView;

const PASSWORD_LENGTH_KEY: &str = "password_length";
const PASSWORD_SYMBOLS_KEY: &str = "password_symbols";

/// The `[devtools]` settings section, always described regardless of feature flags.
pub static DEVTOOLS_SCHEMA: Schema = Schema {
    section: "devtools",
    settings: &[
        SettingDescriptor {
            key: PASSWORD_LENGTH_KEY,
            kind: SettingKind::Integer,
            default: "20",
            doc: "Length of generated passwords (8-128).",
            check: Some(check_password_length),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: PASSWORD_SYMBOLS_KEY,
            kind: SettingKind::Bool,
            default: "true",
            doc: "Generated passwords include the symbols !#$%&*+-=?@^_.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_password_length(value: &Value) -> Result<(), &'static str> {
    let min = i64::try_from(PASSWORD_MIN_LEN).unwrap_or(8);
    let max = i64::try_from(PASSWORD_MAX_LEN).unwrap_or(128);
    if value.as_integer().is_some_and(|n| (min..=max).contains(&n)) {
        Ok(())
    } else {
        Err("must be an integer from 8 to 128")
    }
}

const COLOR_ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Color",
        "Copy Color",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Paste Color",
        "Paste Color",
    )),
];

const GENERATOR_ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Result",
        "Copy Result",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Paste Result",
        "Paste Result",
    )),
];

const PASSWORD_ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Password",
        "Copy Password",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Paste Password",
        "Paste Password",
    )),
];

/// The `devtools` plugin.
pub struct DevToolsPlugin {
    random: Option<Arc<RandomStream>>,
    password_length: AtomicUsize,
    password_symbols: AtomicBool,
    view: ArcSwap<DevToolsView>,
}

impl DevToolsPlugin {
    /// Creates the plugin; `None` disables every row while keeping `[devtools]` settings live.
    #[must_use]
    pub fn new(random: Option<Arc<RandomStream>>) -> Self {
        let view = DevToolsView::new(random.clone(), PASSWORD_DEFAULT_LEN, true);
        Self {
            random,
            password_length: AtomicUsize::new(PASSWORD_DEFAULT_LEN),
            password_symbols: AtomicBool::new(true),
            view: ArcSwap::from_pointee(view),
        }
    }

    /// Applies the effective `[devtools]` values at start-up and on `SettingsChanged`.
    pub(crate) fn apply_settings(&self, values: &Table) {
        let len = values
            .get(PASSWORD_LENGTH_KEY)
            .and_then(Value::as_integer)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN).contains(n))
            .unwrap_or(PASSWORD_DEFAULT_LEN);
        let symbols = values
            .get(PASSWORD_SYMBOLS_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(true);
        self.password_length.store(len, Ordering::Relaxed);
        self.password_symbols.store(symbols, Ordering::Relaxed);
        self.view.store(Arc::new(DevToolsView::new(
            self.random.clone(),
            len,
            symbols,
        )));
    }
}

impl Plugin for DevToolsPlugin {
    fn id(&self) -> u16 {
        PluginId::DEVTOOLS
    }

    fn name(&self) -> &'static str {
        "devtools"
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        scope == Scope::Root && self.random.is_some() && !folded.text().is_empty()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full() as Arc<dyn PluginView>
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&DEVTOOLS_SCHEMA)
    }

    fn source_title(&self) -> Option<&'static str> {
        None
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::SettingsChanged { section, values }
                if *section == DEVTOOLS_SCHEMA.section =>
            {
                self.apply_settings(values);
                Ok(Reply::Changed)
            }
            _ => Ok(Reply::None),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table = match stable_id {
            "color.hex" | "color.rgb" | "color.hsl" => COLOR_ACTIONS,
            "password" => PASSWORD_ACTIONS,
            _ => GENERATOR_ACTIONS,
        };
        out.extend(table);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(COLOR_ACTIONS, out);
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let Some(stream) = &self.random else {
            return Err(Error::NotFound { what: "devtools" });
        };
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        match stable_id {
            "color.hex" | "color.rgb" | "color.hsl" | "random" | "coin" | "dice" => {
                if arg.is_empty() {
                    return Err(Error::NotFound { what: "devtools" });
                }
                if pick == Pick::Alternate {
                    Ok(Action::PasteResult(arg.to_owned()))
                } else {
                    Ok(Action::CopyText(arg.to_owned()))
                }
            }
            "password" => {
                let len = if arg.is_empty() {
                    self.password_length.load(Ordering::Relaxed)
                } else {
                    arg.parse::<usize>()
                        .ok()
                        .filter(|n| (PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN).contains(n))
                        .ok_or(Error::NotFound { what: "password" })?
                };
                let symbols = self.password_symbols.load(Ordering::Relaxed);
                let mut reader = stream.made_reader();
                let mut password = String::with_capacity(len);
                let result = generate_password(&mut reader, len, symbols, &mut password);
                // Re-key after every password draw so later memory reads cannot recompute it.
                stream.ratchet();
                result.map_err(|_| Error::Internal {
                    message: "password generation exhausted".to_owned(),
                })?;
                if pick == Pick::Alternate {
                    Ok(Action::PasteResult(password))
                } else {
                    Ok(Action::CopyConcealed(password))
                }
            }
            _ => Err(Error::NotFound { what: "devtools" }),
        }
    }
}
