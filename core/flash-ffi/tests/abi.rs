//! Frozen ABI numbers and core-to-FFI conversions. Struct sizes, alignments and field offsets
//! live in compile-time asserts beside each type and in `abi/check.c`.

use flash_core::ErrorKind;
use flash_core::abi::{
    ActionKind, DecisionKind, EventKind, ExpandMode, KeyKind, Pick, PluginId, RecordKind, Scope,
    SettingKind,
};
use flash_core::row_actions::{self as core_actions, RowActionKind, ShortcutKey};
use flash_ffi::{
    FLASH_ABI_VERSION, FLASH_CLIP_FORMAT_HTML, FLASH_CLIP_FORMAT_RTF, FLASH_CONFIG_FLAG_FALLBACKS,
    FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES, FLASH_CONFIG_FLAG_SELECTED_TEXT,
    FLASH_FALLBACK_FLAG_HIDDEN, FLASH_HOME_FLAG_WHATS_NEW, FLASH_HOME_SECTIONS_V1_SIZE,
    FLASH_INDEX_FLAG_DISCARDED, FLASH_INDEX_FLAG_STALE, FLASH_INDEX_FLAG_TRUNCATED,
    FLASH_INDEX_FLAG_UNREACHABLE, FLASH_PLUGIN_APPS, FLASH_PLUGIN_CALCULATOR,
    FLASH_PLUGIN_CLIPBOARD, FLASH_PLUGIN_COMMANDS, FLASH_PLUGIN_EXTERNAL,
    FLASH_PLUGIN_EXTERNAL_ROWS, FLASH_PLUGIN_FALLBACKS, FLASH_PLUGIN_FILES, FLASH_PLUGIN_INVALID,
    FLASH_PLUGIN_QUICKLINKS, FLASH_PLUGIN_SNIPPETS, FLASH_PLUGIN_TEXT, FLASH_PLUGIN_WAVE3_FIRST,
    FLASH_ROW_ACTION_FLAG_DESTRUCTIVE, FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP,
    FLASH_SHORTCUT_MOD_ALT, FLASH_SHORTCUT_MOD_PRIMARY, FLASH_SHORTCUT_MOD_SHIFT,
    FLASH_SNIPPET_FLAG_DISABLED, FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE, FLASH_TEXT_INPUT_FLAG_TURKISH,
    FLASH_TEXT_INPUT_MAX_BYTES, FlashActionKind, FlashClipClear, FlashClipKind, FlashDecisionKind,
    FlashEventKind, FlashExpandMode, FlashFileChangeKind, FlashIndexRootState, FlashIndexState,
    FlashIndexStatus, FlashKeyKind, FlashListKind, FlashLogLevel, FlashLogSource, FlashPick,
    FlashRecordKind, FlashRowActionKind, FlashScope, FlashSettingKind, FlashShortcutKey,
    FlashStatus, FlashTextSource,
};

#[test]
fn abi_version_is_v1() {
    assert_eq!(FLASH_ABI_VERSION, 1);
    assert_eq!(flash_core::lists::LIST_LAYOUT_VERSION, 1);
    assert_eq!(FLASH_HOME_SECTIONS_V1_SIZE, 16);
}

#[test]
fn status_numbers_equal_error_kinds() {
    assert_eq!(FlashStatus::Ok as u32, 0);
    let statuses = [
        FlashStatus::InvalidArgument,
        FlashStatus::NotFound,
        FlashStatus::PermissionDenied,
        FlashStatus::DatabaseBusy,
        FlashStatus::DatabaseCorrupt,
        FlashStatus::Io,
        FlashStatus::ConfigInvalid,
        FlashStatus::Cancelled,
        FlashStatus::Timeout,
        FlashStatus::Internal,
        FlashStatus::DatabaseTooNew,
    ];
    assert_eq!(FlashStatus::DatabaseTooNew as u32, 11);
    for (status, kind) in statuses.into_iter().zip(ErrorKind::ALL) {
        assert_eq!(status as u32, kind as u32, "{kind:?}");
        assert_eq!(FlashStatus::from(kind), status);
    }
}

#[test]
fn event_kinds_equal_core_numbers() {
    let pairs = [
        (FlashEventKind::Results, EventKind::Results, 1),
        (FlashEventKind::ResultsStale, EventKind::ResultsStale, 2),
        (
            FlashEventKind::SettingsChanged,
            EventKind::SettingsChanged,
            3,
        ),
        (FlashEventKind::Error, EventKind::Error, 4),
        (FlashEventKind::IndexProgress, EventKind::IndexProgress, 5),
        (
            FlashEventKind::ShortcutsDanglingChanged,
            EventKind::ShortcutsDanglingChanged,
            6,
        ),
        (FlashEventKind::PluginAction, EventKind::PluginAction, 7),
        (FlashEventKind::PluginsChanged, EventKind::PluginsChanged, 8),
    ];
    for (ffi, core, number) in pairs {
        assert_eq!(ffi as u32, core as u32);
        assert_eq!(ffi as u32, number);
    }
}

#[test]
fn setting_kinds_equal_core_numbers() {
    let settings = [
        (FlashSettingKind::Bool, SettingKind::Bool),
        (FlashSettingKind::Integer, SettingKind::Integer),
        (FlashSettingKind::Float, SettingKind::Float),
        (FlashSettingKind::String, SettingKind::String),
        (FlashSettingKind::StringList, SettingKind::StringList),
        (FlashSettingKind::StringMap, SettingKind::StringMap),
        (FlashSettingKind::StringListMap, SettingKind::StringListMap),
    ];
    for (number, (ffi, core)) in (0_u32..).zip(settings) {
        assert_eq!(ffi as u32, core as u32);
        assert_eq!(ffi as u32, number);
    }
}

#[test]
fn action_kinds_equal_core_numbers() {
    let actions = [
        (FlashActionKind::None, ActionKind::None),
        (FlashActionKind::OpenApp, ActionKind::OpenApp),
        (FlashActionKind::OpenFile, ActionKind::OpenFile),
        (FlashActionKind::OpenUrl, ActionKind::OpenUrl),
        (FlashActionKind::CopyText, ActionKind::CopyText),
        (FlashActionKind::PasteText, ActionKind::PasteText),
        (FlashActionKind::System, ActionKind::System),
        (FlashActionKind::ShowList, ActionKind::ShowList),
        (FlashActionKind::PasteClip, ActionKind::PasteClip),
        (
            FlashActionKind::PasteCalcResult,
            ActionKind::PasteCalcResult,
        ),
        (FlashActionKind::RevealFile, ActionKind::RevealFile),
        (FlashActionKind::FlashCommand, ActionKind::FlashCommand),
        (FlashActionKind::CopyClip, ActionKind::CopyClip),
        (FlashActionKind::SearchList, ActionKind::SearchList),
    ];
    for (number, (ffi, core)) in (0_u32..).zip(actions) {
        assert_eq!(ffi as u32, core as u32);
        assert_eq!(ffi as u32, number);
    }
}

#[test]
fn picks_and_scopes_equal_core_numbers() {
    assert_eq!(FlashPick::Primary as u32, Pick::Primary as u32);
    assert_eq!(FlashPick::Alternate as u32, Pick::Alternate as u32);
    assert_eq!(FlashScope::Root as u32, Scope::Root as u32);
    assert_eq!(FlashScope::Clipboard as u32, Scope::Clipboard as u32);
    assert_eq!(FlashScope::Clipboard as u32, 1);
    assert_eq!(FlashScope::Files as u32, Scope::Files as u32);
    assert_eq!(FlashScope::Files as u32, 2);
}

#[test]
fn record_kinds_equal_core_numbers() {
    let pairs = [
        (FlashRecordKind::App, RecordKind::App),
        (FlashRecordKind::File, RecordKind::File),
        (FlashRecordKind::Command, RecordKind::Command),
        (FlashRecordKind::Clip, RecordKind::Clip),
        (FlashRecordKind::Snippet, RecordKind::Snippet),
        (FlashRecordKind::Calc, RecordKind::Calc),
        (FlashRecordKind::Quicklink, RecordKind::Quicklink),
        (FlashRecordKind::Dir, RecordKind::Dir),
    ];
    for (ffi, core) in pairs {
        assert_eq!(ffi as u16, core as u16);
    }
}

#[test]
fn plugin_ids_equal_core_numbers() {
    assert_eq!(
        [
            FLASH_PLUGIN_INVALID,
            FLASH_PLUGIN_APPS,
            FLASH_PLUGIN_FILES,
            FLASH_PLUGIN_CLIPBOARD,
            FLASH_PLUGIN_SNIPPETS,
            FLASH_PLUGIN_COMMANDS,
            FLASH_PLUGIN_CALCULATOR,
            FLASH_PLUGIN_QUICKLINKS,
            FLASH_PLUGIN_FALLBACKS,
            FLASH_PLUGIN_EXTERNAL,
            FLASH_PLUGIN_EXTERNAL_ROWS,
            FLASH_PLUGIN_WAVE3_FIRST,
        ],
        [
            PluginId::INVALID,
            PluginId::APPS,
            PluginId::FILES,
            PluginId::CLIPBOARD,
            PluginId::SNIPPETS,
            PluginId::COMMANDS,
            PluginId::CALCULATOR,
            PluginId::QUICKLINKS,
            PluginId::FALLBACKS,
            PluginId::EXTERNAL,
            PluginId::EXTERNAL_ROWS,
            PluginId::RESERVED_FIRST,
        ]
    );
    assert_eq!(FLASH_PLUGIN_FALLBACKS, 8);
}

#[test]
fn log_enums_have_pinned_numbers() {
    assert_eq!(
        [
            FlashLogLevel::Error as u32,
            FlashLogLevel::Warn as u32,
            FlashLogLevel::Info as u32,
            FlashLogLevel::Debug as u32,
            FlashLogLevel::Trace as u32,
        ],
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        [
            FlashLogSource::Core as u32,
            FlashLogSource::MacApp as u32,
            FlashLogSource::WindowsApp as u32,
        ],
        [0, 1, 2]
    );
}

#[test]
fn list_kinds_are_append_only_from_one() {
    use flash_core::lists::ListKind;
    let pairs = [
        (FlashListKind::Quicklinks, ListKind::Quicklinks, 1),
        (FlashListKind::Aliases, ListKind::Aliases, 2),
        (FlashListKind::Hotkeys, ListKind::Hotkeys, 3),
        (FlashListKind::Clip, ListKind::Clip, 4),
        (FlashListKind::Snippets, ListKind::Snippets, 5),
        (FlashListKind::Pins, ListKind::Pins, 6),
        (FlashListKind::Commands, ListKind::Commands, 7),
        (FlashListKind::RowActions, ListKind::RowActions, 8),
        (FlashListKind::Shortcuts, ListKind::Shortcuts, 9),
        (FlashListKind::Roots, ListKind::Roots, 10),
        (FlashListKind::Fallbacks, ListKind::Fallbacks, 11),
        (FlashListKind::Plugins, ListKind::Plugins, 12),
    ];
    for (ffi, core, number) in pairs {
        assert_eq!(ffi as u32, core as u32);
        assert_eq!(ffi as u32, number);
    }
}

#[test]
fn clipboard_enums_and_flags_have_pinned_numbers() {
    assert_eq!(
        [
            FlashClipKind::Text as u32,
            FlashClipKind::Image as u32,
            FlashClipKind::Files as u32,
        ],
        [1, 2, 3]
    );
    assert_eq!(
        [
            FlashClipClear::All as u32,
            FlashClipClear::LastUsedBefore as u32,
        ],
        [0, 1]
    );
    assert_eq!((FLASH_CLIP_FORMAT_HTML, FLASH_CLIP_FORMAT_RTF), (1, 2));
}

#[test]
fn file_index_enums_flags_and_status_conversion() {
    assert_eq!(
        [
            FlashFileChangeKind::Created as u32,
            FlashFileChangeKind::Removed as u32,
            FlashFileChangeKind::Renamed as u32,
            FlashFileChangeKind::RescanDir as u32,
            FlashFileChangeKind::RescanAll as u32,
        ],
        [1, 2, 3, 4, 5]
    );
    assert_eq!(
        [
            FlashIndexState::Loading as u32,
            FlashIndexState::Empty as u32,
            FlashIndexState::Scanning as u32,
            FlashIndexState::Ready as u32,
        ],
        [0, 1, 2, 3]
    );
    assert_eq!(
        (
            FLASH_INDEX_FLAG_STALE,
            FLASH_INDEX_FLAG_DISCARDED,
            FLASH_INDEX_FLAG_TRUNCATED,
            FLASH_INDEX_FLAG_UNREACHABLE,
        ),
        (1, 2, 4, 8)
    );
    assert_eq!(
        FLASH_INDEX_FLAG_UNREACHABLE,
        flash_core::INDEX_FLAG_UNREACHABLE
    );
    for state in [
        flash_core::IndexState::Loading,
        flash_core::IndexState::Empty,
        flash_core::IndexState::Scanning,
        flash_core::IndexState::Ready,
    ] {
        let status = FlashIndexStatus::from(flash_core::IndexStatus {
            state,
            cursor: 0,
            entries: 0,
            scanned: 0,
            skipped: 0,
            flags: 0,
        });
        assert_eq!(status.state, state as u32);
    }
}

#[test]
fn index_root_states_equal_core_numbers() {
    use flash_core::IndexRootState as Core;
    let pairs = [
        (FlashIndexRootState::Unread, Core::Unread),
        (FlashIndexRootState::Read, Core::Read),
        (FlashIndexRootState::Unreachable, Core::Unreachable),
        (FlashIndexRootState::Missing, Core::Missing),
        (FlashIndexRootState::Blocked, Core::Blocked),
        (FlashIndexRootState::Expired, Core::Expired),
    ];
    for (i, (ffi, core)) in pairs.into_iter().enumerate() {
        assert_eq!(ffi as u32, u32::try_from(i).unwrap());
        assert_eq!(ffi as u32, core as u32);
    }
}

#[test]
fn key_and_snippet_enums_equal_core_numbers() {
    assert_eq!(FLASH_SNIPPET_FLAG_DISABLED, 1);
    assert_eq!(
        [
            FlashKeyKind::Char as u32,
            FlashKeyKind::Backspace as u32,
            FlashKeyKind::Enter as u32,
            FlashKeyKind::Other as u32,
        ],
        [
            KeyKind::Char as u32,
            KeyKind::Backspace as u32,
            KeyKind::Enter as u32,
            KeyKind::Other as u32,
        ]
    );
    assert_eq!(FlashKeyKind::Char as u32, 1);
    assert_eq!(FlashKeyKind::Other as u32, 4);
    assert_eq!(
        (
            FlashDecisionKind::None as u32,
            FlashDecisionKind::Expand as u32
        ),
        (DecisionKind::None as u32, DecisionKind::Expand as u32)
    );
    assert_eq!(
        (
            FlashExpandMode::None as u32,
            FlashExpandMode::Type as u32,
            FlashExpandMode::Paste as u32,
        ),
        (
            ExpandMode::None as u32,
            ExpandMode::Type as u32,
            ExpandMode::Paste as u32,
        )
    );
    assert_eq!(FlashExpandMode::Paste as u32, 2);
}

#[test]
fn row_action_numbers_equal_core_numbers() {
    let kinds = [
        (FlashRowActionKind::Activate, RowActionKind::Activate),
        (FlashRowActionKind::Pin, RowActionKind::Pin),
        (FlashRowActionKind::Unpin, RowActionKind::Unpin),
        (
            FlashRowActionKind::HideSuggestion,
            RowActionKind::HideSuggestion,
        ),
        (FlashRowActionKind::MoveUp, RowActionKind::MoveUp),
        (FlashRowActionKind::MoveDown, RowActionKind::MoveDown),
        (FlashRowActionKind::AddAlias, RowActionKind::AddAlias),
        (FlashRowActionKind::SetHotkey, RowActionKind::SetHotkey),
        (
            FlashRowActionKind::EditQuicklink,
            RowActionKind::EditQuicklink,
        ),
        (FlashRowActionKind::CopyName, RowActionKind::CopyName),
        (FlashRowActionKind::DeleteClip, RowActionKind::DeleteClip),
        (
            FlashRowActionKind::DismissWhatsNew,
            RowActionKind::DismissWhatsNew,
        ),
        (FlashRowActionKind::QuickLook, RowActionKind::QuickLook),
        (FlashRowActionKind::CopyPath, RowActionKind::CopyPath),
    ];
    for (i, (ffi, core)) in kinds.iter().enumerate() {
        assert_eq!(*ffi as u32, *core as u32);
        assert_eq!(
            *ffi as u32,
            u32::try_from(i).unwrap() + 1,
            "append-only from 1"
        );
    }
    assert_eq!(
        [
            FlashShortcutKey::None as u32,
            FlashShortcutKey::Enter as u32,
            FlashShortcutKey::Backspace as u32,
            FlashShortcutKey::ArrowUp as u32,
            FlashShortcutKey::ArrowDown as u32,
        ],
        [
            core_actions::SHORTCUT_KEY_NONE,
            ShortcutKey::Enter.code(),
            ShortcutKey::Backspace.code(),
            ShortcutKey::ArrowUp.code(),
            ShortcutKey::ArrowDown.code(),
        ]
    );
    assert_eq!(FlashShortcutKey::ArrowDown as u32, 4);
    assert_eq!(ShortcutKey::Letter(b'A').code(), 65);
    assert_eq!(ShortcutKey::Letter(b'Z').code(), 90);
    assert_eq!(
        (
            FLASH_SHORTCUT_MOD_PRIMARY,
            FLASH_SHORTCUT_MOD_SHIFT,
            FLASH_SHORTCUT_MOD_ALT,
        ),
        (
            core_actions::SHORTCUT_MOD_PRIMARY,
            core_actions::SHORTCUT_MOD_SHIFT,
            core_actions::SHORTCUT_MOD_ALT,
        )
    );
    assert_eq!(
        (
            FLASH_SHORTCUT_MOD_PRIMARY,
            FLASH_SHORTCUT_MOD_SHIFT,
            FLASH_SHORTCUT_MOD_ALT,
        ),
        (1, 2, 4)
    );
    assert_eq!(
        FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP,
        core_actions::ROW_ACTION_FLAG_NAMES_FRONT_APP
    );
    assert_eq!(FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP, 1);
    assert_eq!(
        FLASH_ROW_ACTION_FLAG_DESTRUCTIVE,
        core_actions::ROW_ACTION_FLAG_DESTRUCTIVE
    );
    assert_eq!(FLASH_ROW_ACTION_FLAG_DESTRUCTIVE, 2);
}

#[test]
fn config_home_and_fallback_flags_have_pinned_numbers() {
    assert_eq!(FLASH_HOME_FLAG_WHATS_NEW, 1);
    assert_eq!(
        (
            FLASH_CONFIG_FLAG_FALLBACKS,
            FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES,
        ),
        (1, 2)
    );
    assert_eq!(
        FLASH_FALLBACK_FLAG_HIDDEN,
        flash_core::lists::FALLBACK_FLAG_HIDDEN
    );
    assert_eq!(FLASH_CONFIG_FLAG_SELECTED_TEXT, 8192);
    assert_eq!(FLASH_PLUGIN_TEXT, PluginId::TEXT);
    assert_eq!(FlashScope::Text as u32, Scope::Text as u32);
    assert_eq!(
        FlashRecordKind::TextAction as u16,
        RecordKind::TextAction as u16
    );
    assert_eq!(
        (
            FlashTextSource::Selection as u32,
            FlashTextSource::ClipboardHistory as u32
        ),
        (
            flash_core::TextSource::Selection as u32,
            flash_core::TextSource::ClipboardHistory as u32
        )
    );
    assert_eq!(FLASH_TEXT_INPUT_MAX_BYTES, flash_core::TEXT_INPUT_MAX_BYTES);
    assert_eq!(
        (
            FLASH_TEXT_INPUT_FLAG_TURKISH,
            FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE
        ),
        (
            flash_core::TEXT_INPUT_FLAG_TURKISH,
            flash_core::TEXT_INPUT_FLAG_NOT_EDITABLE
        )
    );
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_TERTIARY_KEY, 1_048_576);
    assert_eq!(
        flash_ffi::FLASH_ROW_ACTION_FLAG_TERTIARY,
        flash_core::row_actions::ROW_ACTION_FLAG_TERTIARY
    );
    assert_eq!(
        flash_ffi::FlashListKind::QueryHistory as u32,
        flash_core::lists::ListKind::QueryHistory as u32
    );
    assert_eq!(
        std::mem::size_of::<flash_ffi::FlashQueryRecord>(),
        flash_core::lists::QUERY_RECORD_LEN
    );
    assert_eq!(std::mem::align_of::<flash_ffi::FlashQueryRecord>(), 4);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashQueryRecord, text), 0);
}

#[test]
fn snippet_template_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES, 2_097_152);
    assert_eq!(
        FlashDecisionKind::ExpandTemplate as u32,
        DecisionKind::ExpandTemplate as u32
    );
    assert_eq!(
        (
            FlashActionKind::PasteSnippet as u32,
            FlashActionKind::CopySnippet as u32
        ),
        (
            ActionKind::PasteSnippet as u32,
            ActionKind::CopySnippet as u32
        )
    );
    assert_eq!(
        FlashListKind::SnippetRender as u32,
        flash_core::lists::ListKind::SnippetRender as u32
    );
    assert_eq!(
        flash_ffi::FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED,
        flash_core::plugins::snippets::SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
    );
    assert_eq!(size_of::<flash_ffi::FlashSnippetRenderRequest>(), 48);
    assert_eq!(align_of::<flash_ffi::FlashSnippetRenderRequest>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, struct_size),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, flags),
        4
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, utc_offset_s),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, reserved),
        12
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, date_words),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, argument_values),
        32
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, argument_count),
        40
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRequest, reserved2),
        44
    );
    assert_eq!(size_of::<flash_ffi::FlashSnippetRenderRecord>(), 16);
    assert_eq!(align_of::<flash_ffi::FlashSnippetRenderRecord>(), 4);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRecord, text),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRecord, cursor_at),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashSnippetRenderRecord, mode),
        12
    );
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_LINK_ENTRIES, 8_388_608);
    assert_eq!(
        FlashRowActionKind::CopyLink as u32,
        RowActionKind::CopyLink as u32
    );
    assert_eq!(FlashRowActionKind::CopyLink as u32, 39);
    assert_eq!(
        FlashListKind::Link as u32,
        flash_core::lists::ListKind::Link as u32
    );
    assert_eq!(FlashListKind::Link as u32, 20);
    assert_eq!(flash_ffi::FLASH_LINK_KIND_ITEM, flash_core::LINK_KIND_ITEM);
    assert_eq!(
        flash_ffi::FLASH_LINK_KIND_SEARCH,
        flash_core::LINK_KIND_SEARCH
    );
    assert_eq!(size_of::<flash_ffi::FlashLinkRecord>(), 24);
    assert_eq!(align_of::<flash_ffi::FlashLinkRecord>(), 4);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashLinkRecord, kind), 0);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashLinkRecord, scope), 4);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashLinkRecord, text), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashLinkRecord, item_key),
        16
    );
}

#[test]
fn now_playing_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_NOW_PLAYING, 1_u64 << 53);
    assert_eq!(flash_ffi::FLASH_PLUGIN_NOW_PLAYING, PluginId::NOW_PLAYING);
    assert_eq!(flash_ffi::FLASH_PLUGIN_NOW_PLAYING, 44);
    assert_eq!(FlashRecordKind::Track as u16, RecordKind::Track as u16);
    assert_eq!(FlashRecordKind::Track as u16, 39);
    assert_eq!(FlashScope::NowPlaying as u32, Scope::NowPlaying as u32);
    assert_eq!(FlashScope::NowPlaying as u32, 34);
    assert_eq!(
        FlashActionKind::TogglePlayback as u32,
        ActionKind::TogglePlayback as u32
    );
    assert_eq!(FlashActionKind::TogglePlayback as u32, 58);

    let row_actions = [
        (FlashRowActionKind::NextTrack, RowActionKind::NextTrack, 54),
        (
            FlashRowActionKind::PreviousTrack,
            RowActionKind::PreviousTrack,
            55,
        ),
        (
            FlashRowActionKind::FavoriteTrack,
            RowActionKind::FavoriteTrack,
            56,
        ),
        (
            FlashRowActionKind::ShowTrackInApp,
            RowActionKind::ShowTrackInApp,
            57,
        ),
    ];
    for (ffi, core, number) in row_actions {
        assert_eq!(ffi as u32, core as u32);
        assert_eq!(ffi as u32, number);
    }

    assert_eq!(
        flash_ffi::FLASH_NOW_PLAYING_MAX_TRACKS,
        flash_core::abi::NOW_PLAYING_MAX_TRACKS
    );
    assert_eq!(flash_ffi::FLASH_NOW_PLAYING_MAX_TRACKS, 16);
    assert_eq!(
        flash_ffi::FLASH_TRACK_FLAG_PLAYING,
        flash_core::abi::TRACK_FLAG_PLAYING
    );
    assert_eq!(
        flash_ffi::FLASH_TRACK_FLAG_CAN_FAVORITE,
        flash_core::abi::TRACK_FLAG_CAN_FAVORITE
    );
    assert_eq!(
        flash_ffi::FLASH_TRACK_FLAG_FAVORITED,
        flash_core::abi::TRACK_FLAG_FAVORITED
    );
    assert_eq!(size_of::<flash_ffi::FlashTrackRecord>(), 104);
    assert_eq!(align_of::<flash_ffi::FlashTrackRecord>(), 8);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashTrackRecord, token), 0);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashTrackRecord, title), 16);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashTrackRecord, artist),
        32
    );
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashTrackRecord, album), 48);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashTrackRecord, app_name),
        64
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashTrackRecord, icon_key),
        80
    );
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashTrackRecord, flags), 96);
}

#[test]
fn browsers_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_BROWSERS, 1_u64 << 54);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_BROWSER_HISTORY,
        PluginId::BROWSER_HISTORY
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_BROWSER_HISTORY, 45);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BOOKMARKS, PluginId::BOOKMARKS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BOOKMARKS, 46);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_BROWSERS_TAIL,
        PluginId::BROWSERS_TAIL
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_BROWSERS_TAIL, 47);
    assert_eq!(FlashRecordKind::WebPage as u16, RecordKind::WebPage as u16);
    assert_eq!(FlashRecordKind::WebPage as u16, 40);
    assert_eq!(
        FlashRecordKind::Bookmark as u16,
        RecordKind::Bookmark as u16
    );
    assert_eq!(FlashRecordKind::Bookmark as u16, 41);
    assert_eq!(
        FlashRowActionKind::CopyUrl as u32,
        RowActionKind::CopyUrl as u32
    );
    assert_eq!(FlashRowActionKind::CopyUrl as u32, 58);
    assert_eq!(
        FlashScope::BrowserHistory as u32,
        Scope::BrowserHistory as u32
    );
    assert_eq!(FlashScope::BrowserHistory as u32, 35);
    assert_eq!(FlashScope::Bookmarks as u32, Scope::Bookmarks as u32);
    assert_eq!(FlashScope::Bookmarks as u32, 36);
    assert_eq!(flash_ffi::FlashBookmarkSource::Safari as u32, 1);
    assert_eq!(size_of::<flash_ffi::FlashBookmarkRecord>(), 64);
    assert_eq!(align_of::<flash_ffi::FlashBookmarkRecord>(), 8);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBookmarkRecord, id), 0);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBookmarkRecord, title),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBookmarkRecord, url),
        32
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBookmarkRecord, folder),
        48
    );
}

#[test]
fn browser_tabs_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_BROWSER_TABS, 1_u64 << 57);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BROWSER_TABS, PluginId::BROWSER_TABS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BROWSER_TABS, 49);
    assert_eq!(
        FlashActionKind::BrowserTab as u32,
        ActionKind::BrowserTab as u32
    );
    assert_eq!(FlashActionKind::BrowserTab as u32, 60);
    assert_eq!(FlashScope::BrowserTabs as u32, Scope::BrowserTabs as u32);
    assert_eq!(FlashScope::BrowserTabs as u32, 38);
    assert_eq!(size_of::<flash_ffi::FlashBrowserTab>(), 88);
    assert_eq!(align_of::<flash_ffi::FlashBrowserTab>(), 8);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, app), 0);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, window), 16);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, tab), 32);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, title), 48);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, url), 64);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserTab, flags), 80);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTab, reserved),
        84
    );
    assert_eq!(size_of::<flash_ffi::FlashBrowserState>(), 24);
    assert_eq!(align_of::<flash_ffi::FlashBrowserState>(), 8);
    assert_eq!(std::mem::offset_of!(flash_ffi::FlashBrowserState, app), 0);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserState, state),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserState, flags),
        20
    );
    assert_eq!(size_of::<flash_ffi::FlashBrowserTabsFeed>(), 32);
    assert_eq!(align_of::<flash_ffi::FlashBrowserTabsFeed>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, struct_size),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, tab_count),
        4
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, tabs),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, state_count),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, reserved),
        20
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashBrowserTabsFeed, states),
        24
    );
}

#[test]
fn screenshots_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_SCREENSHOTS, 1_u64 << 58);
    assert_eq!(flash_ffi::FLASH_PLUGIN_SCREENSHOTS, PluginId::SCREENSHOTS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_SCREENSHOTS, 50);
    assert_eq!(
        FlashRecordKind::Screenshot as u16,
        RecordKind::Screenshot as u16
    );
    assert_eq!(FlashRecordKind::Screenshot as u16, 42);
    assert_eq!(FlashScope::Screenshots as u32, Scope::Screenshots as u32);
    assert_eq!(FlashScope::Screenshots as u32, 39);
    assert_eq!(
        FlashActionKind::PasteImage as u32,
        ActionKind::PasteImage as u32
    );
    assert_eq!(FlashActionKind::PasteImage as u32, 61);
    assert_eq!(
        FlashActionKind::LatestScreenshot as u32,
        ActionKind::LatestScreenshot as u32
    );
    assert_eq!(FlashActionKind::LatestScreenshot as u32, 62);
    assert_eq!(size_of::<flash_ffi::FlashScreenshotRecord>(), 32);
    assert_eq!(align_of::<flash_ffi::FlashScreenshotRecord>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashScreenshotRecord, created_ms),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashScreenshotRecord, size_bytes),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashScreenshotRecord, path),
        16
    );
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_CAPTURE, 1_u64 << 59);
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_TEXT_IN_IMAGES, 1_u64 << 60);
    assert_eq!(
        flash_ffi::FlashPick::ImageText as u32,
        flash_core::abi::Pick::ImageText as u32
    );
    assert_eq!(flash_ffi::FlashPick::ImageText as u32, 14);
    assert_eq!(flash_ffi::FLASH_PLUGIN_CAPTURE, PluginId::CAPTURE);
    assert_eq!(flash_ffi::FLASH_PLUGIN_CAPTURE, 51);
    assert_eq!(
        FlashEventKind::ImageTextWanted as u32,
        EventKind::ImageTextWanted as u32
    );
    assert_eq!(FlashEventKind::ImageTextWanted as u32, 21);
    assert_eq!(flash_ffi::FlashImageTextPurpose::ScreenArea as u32, 1);
    assert_eq!(flash_ffi::FlashImageTextPurpose::Clip as u32, 2);
    assert_eq!(flash_ffi::FlashImageTextPurpose::Screenshot as u32, 3);
    assert_eq!(flash_ffi::FlashImageTextLevel::Accurate as u32, 0);
    assert_eq!(flash_ffi::FlashImageTextLevel::Fast as u32, 1);
    assert_eq!(flash_ffi::FlashImageTextStatus::Read as u32, 1);
    assert_eq!(flash_ffi::FlashImageTextStatus::NotRead as u32, 2);
    assert_eq!(size_of::<flash_ffi::FlashImageTextRequest>(), 40);
    assert_eq!(align_of::<flash_ffi::FlashImageTextRequest>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, struct_size),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, purpose),
        4
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, request_id),
        8
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, path),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, level),
        32
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashImageTextRequest, reserved),
        36
    );
}

#[test]
fn contacts_abi_numbers_and_layouts_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG_CONTACTS, 1_u64 << 62);
    assert_eq!(flash_ffi::FLASH_PLUGIN_CONTACTS, PluginId::CONTACTS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_CONTACTS, 53);
    assert_eq!(FlashRecordKind::Contact as u16, RecordKind::Contact as u16);
    assert_eq!(FlashRecordKind::Contact as u16, 44);
    assert_eq!(FlashScope::Contacts as u32, Scope::Contacts as u32);
    assert_eq!(FlashScope::Contacts as u32, 41);
    assert_eq!(flash_ffi::FLASH_CONTACT_VALUE_EMAIL, 1);
    assert_eq!(flash_ffi::FLASH_CONTACT_VALUE_PHONE, 2);
    assert_eq!(flash_ffi::FLASH_CONTACT_MAX_VALUES, 50_000);
    assert_eq!(flash_ffi::FLASH_CONTACT_MAX_TEXT_BYTES, 512);
    assert_eq!(flash_ffi::FLASH_CONTACT_MAX_TOKEN_BYTES, 32);
    assert_eq!(size_of::<flash_ffi::FlashContactRecord>(), 104);
    assert_eq!(align_of::<flash_ffi::FlashContactRecord>(), 8);
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, token),
        0
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, name),
        16
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, organization),
        32
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, nickname),
        48
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, value),
        64
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, label),
        80
    );
    assert_eq!(
        std::mem::offset_of!(flash_ffi::FlashContactRecord, value_kind),
        96
    );
}

#[test]
fn small_wins_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_SMALL_WINS, 16);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BANGS, PluginId::BANGS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BANGS, 59);
    assert_eq!(flash_ffi::FLASH_PLUGIN_RECENT_FILES, PluginId::RECENT_FILES);
    assert_eq!(flash_ffi::FLASH_PLUGIN_RECENT_FILES, 60);
    assert_eq!(FlashRecordKind::Bang as u16, RecordKind::Bang as u16);
    assert_eq!(FlashRecordKind::Bang as u16, 48);
    assert_eq!(FlashScope::Downloads as u32, Scope::Downloads as u32);
    assert_eq!(FlashScope::Downloads as u32, 47);
    assert_eq!(FlashScope::RecentFiles as u32, Scope::RecentFiles as u32);
    assert_eq!(FlashScope::RecentFiles as u32, 48);
    assert_eq!(
        FlashActionKind::CleanKeyboard as u32,
        ActionKind::CleanKeyboard as u32
    );
    assert_eq!(FlashActionKind::CleanKeyboard as u32, 75);
}

#[test]
fn pack16_a_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_A, 64);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_FOLDER_BROWSE,
        PluginId::FOLDER_BROWSE
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_LARGE_FILES, PluginId::LARGE_FILES);
    assert_eq!(flash_ffi::FLASH_PLUGIN_GIT_REPOS, PluginId::GIT_REPOS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_SSH_HOSTS, PluginId::SSH_HOSTS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DEV_TESTER, PluginId::DEV_TESTER);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FOLDER_BROWSE, 63);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DEV_TESTER, 67);
    assert_eq!(FlashRecordKind::GitRepo as u16, RecordKind::GitRepo as u16);
    assert_eq!(FlashRecordKind::SshHost as u16, RecordKind::SshHost as u16);
    assert_eq!(
        FlashRecordKind::DevTester as u16,
        RecordKind::DevTester as u16
    );
    assert_eq!(FlashRecordKind::GitRepo as u16, 51);
    assert_eq!(FlashRecordKind::DevTester as u16, 53);
    assert_eq!(FlashScope::FolderBrowse as u32, Scope::FolderBrowse as u32);
    assert_eq!(FlashScope::LargeFiles as u32, Scope::LargeFiles as u32);
    assert_eq!(FlashScope::GitRepos as u32, Scope::GitRepos as u32);
    assert_eq!(FlashScope::SshHosts as u32, Scope::SshHosts as u32);
    assert_eq!(FlashScope::DevTester as u32, Scope::DevTester as u32);
    assert_eq!(FlashScope::FolderBrowse as u32, 51);
    assert_eq!(FlashScope::DevTester as u32, 55);
}

#[test]
fn plugin_core_caps_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS, 128);
    assert_eq!(
        FlashEventKind::PluginHostCall as u32,
        EventKind::PluginHostCall as u32
    );
    assert_eq!(FlashEventKind::PluginHostCall as u32, 24);
}

#[test]
fn pack16_b_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_B, 1024);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FILE_BUFFER, PluginId::FILE_BUFFER);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BATCH_RENAME, PluginId::BATCH_RENAME);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FILE_BUFFER, 68);
    assert_eq!(flash_ffi::FLASH_PLUGIN_BATCH_RENAME, 69);
    assert_eq!(FlashScope::FileBuffer as u32, Scope::FileBuffer as u32);
    assert_eq!(FlashScope::BatchRename as u32, Scope::BatchRename as u32);
    assert_eq!(FlashScope::FileBuffer as u32, 56);
    assert_eq!(FlashScope::BatchRename as u32, 57);
}

#[test]
fn pack16_c_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_C, 2048);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DOCKER, PluginId::DOCKER);
    assert_eq!(flash_ffi::FLASH_PLUGIN_PASTE_STACK, PluginId::PASTE_STACK);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DOCKER, 70);
    assert_eq!(flash_ffi::FLASH_PLUGIN_PASTE_STACK, 71);
    assert_eq!(FlashScope::Docker as u32, Scope::Docker as u32);
    assert_eq!(FlashScope::PasteStack as u32, Scope::PasteStack as u32);
    assert_eq!(FlashScope::Docker as u32, 58);
    assert_eq!(FlashScope::PasteStack as u32, 59);
}

#[test]
fn pack16_f_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_F, 16_384);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_FLOATING_WEB_DOCS,
        PluginId::FLOATING_WEB_DOCS
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_HYPER_KEY, PluginId::HYPER_KEY);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FLOATING_WEB_DOCS, 75);
    assert_eq!(flash_ffi::FLASH_PLUGIN_HYPER_KEY, 76);
    assert_eq!(
        FlashScope::FloatingWebDocs as u32,
        Scope::FloatingWebDocs as u32
    );
    assert_eq!(FlashScope::HyperKey as u32, Scope::HyperKey as u32);
    assert_eq!(FlashScope::FloatingWebDocs as u32, 63);
    assert_eq!(FlashScope::HyperKey as u32, 64);
}

#[test]
fn pack16_e_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_E, 8192);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_SHORTCUT_CHEATSHEET,
        PluginId::SHORTCUT_CHEATSHEET
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_OTP, PluginId::OTP);
    assert_eq!(flash_ffi::FLASH_PLUGIN_SHORTCUT_CHEATSHEET, 73);
    assert_eq!(flash_ffi::FLASH_PLUGIN_OTP, 74);
    assert_eq!(
        FlashScope::ShortcutCheatsheet as u32,
        Scope::ShortcutCheatsheet as u32
    );
    assert_eq!(FlashScope::Otp as u32, Scope::Otp as u32);
    assert_eq!(FlashScope::ShortcutCheatsheet as u32, 61);
    assert_eq!(FlashScope::Otp as u32, 62);
}

#[test]
fn pack16_g_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK16_G, 32768);
    assert_eq!(flash_ffi::FLASH_PLUGIN_IMAGE_TOOLS, PluginId::IMAGE_TOOLS);
    assert_eq!(flash_ffi::FLASH_PLUGIN_IMAGE_TOOLS, 77);
    assert_eq!(FlashScope::ImageTools as u32, Scope::ImageTools as u32);
    assert_eq!(FlashScope::ImageTools as u32, 65);
}

#[test]
fn pack36_a_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_A, 65_536);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_DISK_CACHE_HUNTER,
        PluginId::DISK_CACHE_HUNTER
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_FILE_HASH, PluginId::FILE_HASH);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DISK_CACHE_HUNTER, 78);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FILE_HASH, 79);
    assert_eq!(
        FlashScope::DiskCacheHunter as u32,
        Scope::DiskCacheHunter as u32
    );
    assert_eq!(FlashScope::FileHash as u32, Scope::FileHash as u32);
    assert_eq!(FlashScope::DiskCacheHunter as u32, 66);
    assert_eq!(FlashScope::FileHash as u32, 67);
}

#[test]
fn pack36_b_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_B, 131_072);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FOLDER_RULES, PluginId::FOLDER_RULES);
    assert_eq!(flash_ffi::FLASH_PLUGIN_LAN_DROP, PluginId::LAN_DROP);
    assert_eq!(flash_ffi::FLASH_PLUGIN_FOLDER_RULES, 80);
    assert_eq!(flash_ffi::FLASH_PLUGIN_LAN_DROP, 81);
    assert_eq!(FlashScope::FolderRules as u32, Scope::FolderRules as u32);
    assert_eq!(FlashScope::LanDrop as u32, Scope::LanDrop as u32);
    assert_eq!(FlashScope::FolderRules as u32, 68);
    assert_eq!(FlashScope::LanDrop as u32, 69);
}

#[test]
fn pack36_c_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_C, 262_144);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_HOSTS_PROFILES,
        PluginId::HOSTS_PROFILES
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_ENV_MANAGER, PluginId::ENV_MANAGER);
    assert_eq!(flash_ffi::FLASH_PLUGIN_HOSTS_PROFILES, 82);
    assert_eq!(flash_ffi::FLASH_PLUGIN_ENV_MANAGER, 83);
    assert_eq!(
        FlashScope::HostsProfiles as u32,
        Scope::HostsProfiles as u32
    );
    assert_eq!(FlashScope::EnvManager as u32, Scope::EnvManager as u32);
    assert_eq!(FlashScope::HostsProfiles as u32, 70);
    assert_eq!(FlashScope::EnvManager as u32, 71);
}

#[test]
fn pack30_a_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK30_A, 524_288);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_DUPLICATE_FINDER,
        PluginId::DUPLICATE_FINDER
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_DESKTOP_TIDY, PluginId::DESKTOP_TIDY);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DUPLICATE_FINDER, 84);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DESKTOP_TIDY, 85);
    assert_eq!(
        FlashScope::DuplicateFinder as u32,
        Scope::DuplicateFinder as u32
    );
    assert_eq!(FlashScope::DesktopTidy as u32, Scope::DesktopTidy as u32);
    assert_eq!(FlashScope::DuplicateFinder as u32, 72);
    assert_eq!(FlashScope::DesktopTidy as u32, 73);
}

#[test]
fn pack36_d_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_D, 1_048_576);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_STARTUP_SERVICES,
        PluginId::STARTUP_SERVICES
    );
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_ARCHIVE_INSPECTOR,
        PluginId::ARCHIVE_INSPECTOR
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_STARTUP_SERVICES, 86);
    assert_eq!(flash_ffi::FLASH_PLUGIN_ARCHIVE_INSPECTOR, 87);
    assert_eq!(
        FlashScope::StartupServices as u32,
        Scope::StartupServices as u32
    );
    assert_eq!(
        FlashScope::ArchiveInspector as u32,
        Scope::ArchiveInspector as u32
    );
    assert_eq!(FlashScope::StartupServices as u32, 74);
    assert_eq!(FlashScope::ArchiveInspector as u32, 75);
}

#[test]
fn pack36_e_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_E, 2_097_152);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_APP_LEFTOVERS,
        PluginId::APP_LEFTOVERS
    );
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_CERT_INSPECTOR,
        PluginId::CERT_INSPECTOR
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_APP_LEFTOVERS, 88);
    assert_eq!(flash_ffi::FLASH_PLUGIN_CERT_INSPECTOR, 89);
    assert_eq!(FlashScope::AppLeftovers as u32, Scope::AppLeftovers as u32);
    assert_eq!(
        FlashScope::CertInspector as u32,
        Scope::CertInspector as u32
    );
    assert_eq!(FlashScope::AppLeftovers as u32, 76);
    assert_eq!(FlashScope::CertInspector as u32, 77);
}

#[test]
fn pack30_b_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK30_B, 4_194_304);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_FOLDER_TEMPLATES,
        PluginId::FOLDER_TEMPLATES
    );
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_PASSWORD_AUDIT,
        PluginId::PASSWORD_AUDIT
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_FOLDER_TEMPLATES, 90);
    assert_eq!(flash_ffi::FLASH_PLUGIN_PASSWORD_AUDIT, 91);
    assert_eq!(
        FlashScope::FolderTemplates as u32,
        Scope::FolderTemplates as u32
    );
    assert_eq!(
        FlashScope::PasswordAudit as u32,
        Scope::PasswordAudit as u32
    );
    assert_eq!(FlashScope::FolderTemplates as u32, 78);
    assert_eq!(FlashScope::PasswordAudit as u32, 79);
}

#[test]
fn pack36_f_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK36_F, 8_388_608);
    assert_eq!(flash_ffi::FLASH_PLUGIN_DIR_COMPARE, PluginId::DIR_COMPARE);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_GITIGNORE_GEN,
        PluginId::GITIGNORE_GEN
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_DIR_COMPARE, 92);
    assert_eq!(flash_ffi::FLASH_PLUGIN_GITIGNORE_GEN, 93);
    assert_eq!(FlashScope::DirCompare as u32, Scope::DirCompare as u32);
    assert_eq!(FlashScope::GitignoreGen as u32, Scope::GitignoreGen as u32);
    assert_eq!(FlashScope::DirCompare as u32, 80);
    assert_eq!(FlashScope::GitignoreGen as u32, 81);
}

#[test]
fn pack30_c_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK30_C, 16_777_216);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_MARKDOWN_TOOLS,
        PluginId::MARKDOWN_TOOLS
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_SUBNET_CALC, PluginId::SUBNET_CALC);
    assert_eq!(flash_ffi::FLASH_PLUGIN_MARKDOWN_TOOLS, 94);
    assert_eq!(flash_ffi::FLASH_PLUGIN_SUBNET_CALC, 95);
    assert_eq!(
        FlashScope::MarkdownTools as u32,
        Scope::MarkdownTools as u32
    );
    assert_eq!(FlashScope::SubnetCalc as u32, Scope::SubnetCalc as u32);
    assert_eq!(FlashScope::MarkdownTools as u32, 82);
    assert_eq!(FlashScope::SubnetCalc as u32, 83);
}

#[test]
fn pack30_d_abi_numbers_are_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_PACK30_D, 33_554_432);
    assert_eq!(flash_ffi::FLASH_PLUGIN_ENV_DIFF, PluginId::ENV_DIFF);
    assert_eq!(
        flash_ffi::FLASH_PLUGIN_HTTP_INSPECTOR,
        PluginId::HTTP_INSPECTOR
    );
    assert_eq!(flash_ffi::FLASH_PLUGIN_ENV_DIFF, 96);
    assert_eq!(flash_ffi::FLASH_PLUGIN_HTTP_INSPECTOR, 97);
    assert_eq!(FlashScope::EnvDiff as u32, Scope::EnvDiff as u32);
    assert_eq!(
        FlashScope::HttpInspector as u32,
        Scope::HttpInspector as u32
    );
    assert_eq!(FlashScope::EnvDiff as u32, 84);
    assert_eq!(FlashScope::HttpInspector as u32, 85);
}

#[test]
fn host_tools_abi_flag_is_pinned() {
    assert_eq!(flash_ffi::FLASH_CONFIG_FLAG2_HOST_TOOLS, 67_108_864);
}
