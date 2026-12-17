//! Creating and freeing the core handle.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;

use flash_core::{Core, CoreConfig, DecimalSeparator, Error, Event, EventSink, HourCycle, Locale};

use crate::account::read_host_services;
use crate::boundary::{boundary, boundary_void, boundary_with_reset, str_arg};
use crate::error::{free_error, new_error};
use crate::log::set_developer_mode;
use crate::results::into_raw_block;
use crate::string::borrowed_str;
use crate::types::{
    FLASH_CONFIG_BOX_HELPER_END, FLASH_CONFIG_FLAG_APP_ACTIONS, FLASH_CONFIG_FLAG_APP_COMMANDS,
    FLASH_CONFIG_FLAG_APPLE_SHORTCUTS, FLASH_CONFIG_FLAG_ARGUMENTS,
    FLASH_CONFIG_FLAG_AUDIO_DEVICES, FLASH_CONFIG_FLAG_BITWARDEN, FLASH_CONFIG_FLAG_BLUETOOTH,
    FLASH_CONFIG_FLAG_BROWSER_TABS, FLASH_CONFIG_FLAG_BROWSERS, FLASH_CONFIG_FLAG_CALC_HISTORY,
    FLASH_CONFIG_FLAG_CALENDAR, FLASH_CONFIG_FLAG_CAPTURE, FLASH_CONFIG_FLAG_CLIP_ACTIONS,
    FLASH_CONFIG_FLAG_CLIP_TOOLS, FLASH_CONFIG_FLAG_COLOR_PICKER, FLASH_CONFIG_FLAG_CONTACTS,
    FLASH_CONFIG_FLAG_CREATE_PLUGIN, FLASH_CONFIG_FLAG_DARK_MODE_COMMAND,
    FLASH_CONFIG_FLAG_DEV_TOOLS, FLASH_CONFIG_FLAG_FALLBACKS, FLASH_CONFIG_FLAG_FILE_ACTIONS,
    FLASH_CONFIG_FLAG_FILE_SELECTION, FLASH_CONFIG_FLAG_FRONT_TAB,
    FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND, FLASH_CONFIG_FLAG_INTEGRATIONS,
    FLASH_CONFIG_FLAG_IP_ADDRESSES, FLASH_CONFIG_FLAG_LINK_ENTRIES, FLASH_CONFIG_FLAG_LOOKUPS,
    FLASH_CONFIG_FLAG_MEDIA_COMMANDS, FLASH_CONFIG_FLAG_MENU_ITEMS, FLASH_CONFIG_FLAG_MONITOR,
    FLASH_CONFIG_FLAG_NOW_PLAYING, FLASH_CONFIG_FLAG_ONEPASSWORD, FLASH_CONFIG_FLAG_OPEN_WINDOWS,
    FLASH_CONFIG_FLAG_PACKAGES, FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR, FLASH_CONFIG_FLAG_PLUGIN_OAUTH,
    FLASH_CONFIG_FLAG_PLUGIN_SECRETS, FLASH_CONFIG_FLAG_PLUGIN_VIEWS, FLASH_CONFIG_FLAG_PROCESSES,
    FLASH_CONFIG_FLAG_QR_CODES, FLASH_CONFIG_FLAG_QR_DECODE, FLASH_CONFIG_FLAG_RATES,
    FLASH_CONFIG_FLAG_ROW_CONTROLS, FLASH_CONFIG_FLAG_SCREENSHOTS,
    FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES, FLASH_CONFIG_FLAG_SELECTED_TEXT,
    FLASH_CONFIG_FLAG_SETTINGS_PANES, FLASH_CONFIG_FLAG_SHELL,
    FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES, FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
    FLASH_CONFIG_FLAG_SPEED_TEST, FLASH_CONFIG_FLAG_STORE, FLASH_CONFIG_FLAG_SYNC,
    FLASH_CONFIG_FLAG_TERMINALS, FLASH_CONFIG_FLAG_TERTIARY_KEY, FLASH_CONFIG_FLAG_TEXT_IN_IMAGES,
    FLASH_CONFIG_FLAG_TEXT_RECORDS, FLASH_CONFIG_FLAG_TIMERS, FLASH_CONFIG_FLAG_WEB_PANEL,
    FLASH_CONFIG_FLAG_WIFI, FLASH_CONFIG_FLAG_WINDOW_LAYOUTS, FLASH_CONFIG_FLAG_WINDOWS,
    FLASH_CONFIG_FLAG2_AGENTS, FLASH_CONFIG_FLAG2_APP_NOTE_CREATE, FLASH_CONFIG_FLAG2_APP_NOTES,
    FLASH_CONFIG_FLAG2_EMOJI, FLASH_CONFIG_FLAG2_HOST_TOOLS, FLASH_CONFIG_FLAG2_NOTES,
    FLASH_CONFIG_FLAG2_PACK16_A, FLASH_CONFIG_FLAG2_PACK16_B, FLASH_CONFIG_FLAG2_PACK16_C,
    FLASH_CONFIG_FLAG2_PACK16_D, FLASH_CONFIG_FLAG2_PACK16_E, FLASH_CONFIG_FLAG2_PACK16_F,
    FLASH_CONFIG_FLAG2_PACK16_G, FLASH_CONFIG_FLAG2_PACK30_A, FLASH_CONFIG_FLAG2_PACK30_B,
    FLASH_CONFIG_FLAG2_PACK30_C, FLASH_CONFIG_FLAG2_PACK30_D, FLASH_CONFIG_FLAG2_PACK36_A,
    FLASH_CONFIG_FLAG2_PACK36_B, FLASH_CONFIG_FLAG2_PACK36_C, FLASH_CONFIG_FLAG2_PACK36_D,
    FLASH_CONFIG_FLAG2_PACK36_E, FLASH_CONFIG_FLAG2_PACK36_F, FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS,
    FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS, FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI,
    FLASH_CONFIG_FLAG2_PLUGIN_VISUALS, FLASH_CONFIG_FLAG2_REMINDERS, FLASH_CONFIG_FLAG2_SMALL_WINS,
    FLASH_CONFIG_FLAGS_END, FLASH_CONFIG_FLAGS_KNOWN, FLASH_CONFIG_FLAGS2_END,
    FLASH_CONFIG_FLAGS2_KNOWN, FLASH_CONFIG_HOST_SERVICES_END, FLASH_CONFIG_RANDOM_KEY_END,
    FLASH_CONFIG_SEPARATOR_END, FLASH_CONFIG_V1_SIZE, FLASH_LOCALE_V1_SIZE, FLASH_LOCALE_V2_SIZE,
    FlashAccountChange, FlashCalendarChange, FlashConfig, FlashCore, FlashError, FlashEventKind,
    FlashImageTextRequest, FlashIndexStatus, FlashLocale, FlashProgramDone, FlashSecretReady,
    FlashShortcutsDangling, FlashStatus, FlashStr, FlashVaultState,
};

type RawCallback = unsafe extern "C" fn(ctx: *mut c_void, kind: u32, payload: *const c_void);

struct CallbackCtx(*mut c_void);

// SAFETY: the app promises in the FlashConfig contract that `ctx` is usable from any thread;
// the core never dereferences it, it only passes it back.
unsafe impl Send for CallbackCtx {}
// SAFETY: as above; the pointer is only copied, never written through by the core.
unsafe impl Sync for CallbackCtx {}

impl CallbackCtx {
    // A method call makes closures capture the whole wrapper, not the raw (non-Send) field.
    fn get(&self) -> *mut c_void {
        self.0
    }
}

fn emit_secret_ready(
    mut ready: flash_core::SecretReady,
    emit: impl Fn(FlashEventKind, *const c_void),
) {
    let secret_bytes = ready.secret.as_bytes();
    let secret = if secret_bytes.is_empty() {
        FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        }
    } else {
        FlashStr {
            ptr: secret_bytes.as_ptr(),
            len: secret_bytes.len(),
        }
    };
    let payload = FlashSecretReady {
        struct_size: u32::try_from(std::mem::size_of::<FlashSecretReady>()).unwrap_or(56),
        outcome: ready.outcome as u32,
        run_id: ready.run_id,
        secret,
        message: borrowed_str(&ready.message),
        kind: ready.kind as u32,
        clear_after_ms: ready.clear_after_ms,
    };
    emit(
        FlashEventKind::SecretReady,
        (&raw const payload).cast::<c_void>(),
    );
    ready.secret.clear();
}

fn emit_vault_state(state: &flash_core::VaultState, emit: impl Fn(FlashEventKind, *const c_void)) {
    let payload = FlashVaultState {
        struct_size: u32::try_from(std::mem::size_of::<FlashVaultState>()).unwrap_or(40),
        status: state.status as u32,
        run_id: state.run_id,
        message: borrowed_str(&state.message),
        lock_after_ms: state.lock_after_ms,
    };
    emit(
        FlashEventKind::VaultState,
        (&raw const payload).cast::<c_void>(),
    );
}

fn emit_page_state(plugin: &str, page_no: u32, emit: impl Fn(FlashEventKind, *const c_void)) {
    let payload = crate::types::FlashPageEvent {
        struct_size: u32::try_from(std::mem::size_of::<crate::types::FlashPageEvent>())
            .unwrap_or(24),
        page_no,
        plugin: borrowed_str(plugin),
    };
    emit(
        FlashEventKind::PageState,
        (&raw const payload).cast::<c_void>(),
    );
}

fn emit_plugin_image(plugin: &str, image_ref: &str, emit: impl Fn(FlashEventKind, *const c_void)) {
    let payload = crate::types::FlashImageEvent {
        struct_size: u32::try_from(std::mem::size_of::<crate::types::FlashImageEvent>())
            .unwrap_or(40),
        plugin: borrowed_str(plugin),
        image_ref: borrowed_str(image_ref),
    };
    emit(
        FlashEventKind::PluginImage,
        (&raw const payload).cast::<c_void>(),
    );
}

fn emit_str(kind: FlashEventKind, text: &str, emit: impl Fn(FlashEventKind, *const c_void)) {
    // Borrowed for the call only; outlives it on this stack frame.
    let s = borrowed_str(text);
    emit(kind, (&raw const s).cast::<c_void>());
}

fn emit_account_changed(notices: u32, emit: impl FnOnce(FlashEventKind, *const c_void)) {
    // Borrowed for the call only; outlives it on this stack frame.
    let payload = FlashAccountChange {
        struct_size: u32::try_from(size_of::<FlashAccountChange>()).unwrap_or(8),
        notices,
    };
    emit(
        FlashEventKind::AccountChanged,
        (&raw const payload).cast::<c_void>(),
    );
}

fn emit_calendar_changed(notices: u32, emit: impl FnOnce(FlashEventKind, *const c_void)) {
    // Borrowed for the call only; outlives it on this stack frame.
    let payload = FlashCalendarChange {
        struct_size: u32::try_from(size_of::<FlashCalendarChange>()).unwrap_or(8),
        notices,
    };
    emit(
        FlashEventKind::CalendarChanged,
        (&raw const payload).cast::<c_void>(),
    );
}

fn emit_plugin_host_call(
    req: &flash_core::abi::PluginHostCallRequest,
    emit: impl FnOnce(FlashEventKind, *const c_void),
) {
    // Borrowed for the call only; `req.plugin_id` and `req.payload` stay alive for this frame.
    let raw = crate::types::FlashPluginHostCallEvent {
        struct_size: u32::try_from(size_of::<crate::types::FlashPluginHostCallEvent>())
            .unwrap_or(48),
        op_kind: req.op as u32,
        req_id: req.req_id,
        plugin_id: FlashStr {
            ptr: req.plugin_id.as_ptr(),
            len: req.plugin_id.len(),
        },
        payload: FlashStr {
            ptr: req.payload.as_ptr(),
            len: req.payload.len(),
        },
    };
    emit(
        FlashEventKind::PluginHostCall,
        (&raw const raw).cast::<c_void>(),
    );
}

fn emit_plugin_toast(
    toast: &flash_core::PluginToastPayload,
    emit: impl FnOnce(FlashEventKind, *const c_void),
) {
    let raw = crate::types::FlashPluginToastEvent {
        struct_size: u32::try_from(size_of::<crate::types::FlashPluginToastEvent>()).unwrap_or(96),
        style: toast.style,
        is_hud: u32::from(toast.is_hud),
        reserved: 0,
        plugin: borrowed_str(&toast.plugin),
        id: borrowed_str(&toast.id),
        title: borrowed_str(&toast.title),
        message: borrowed_str(&toast.message),
        icon: borrowed_str(&toast.icon),
    };
    emit(
        FlashEventKind::PluginToast,
        (&raw const raw).cast::<c_void>(),
    );
}

fn emit_image_text_wanted(
    req: &flash_core::ImageTextRequest,
    emit: impl FnOnce(FlashEventKind, *const c_void),
) {
    // Borrowed for the call only; `req.path` stays alive for this frame.
    let raw = FlashImageTextRequest {
        struct_size: u32::try_from(size_of::<FlashImageTextRequest>()).unwrap_or(40),
        purpose: req.purpose as u32,
        request_id: req.request_id,
        path: FlashStr {
            ptr: req.path.as_ptr(),
            len: req.path.len(),
        },
        level: req.level as u32,
        reserved: 0,
    };
    emit(
        FlashEventKind::ImageTextWanted,
        (&raw const raw).cast::<c_void>(),
    );
}

fn event_sink(callback: RawCallback, ctx: CallbackCtx) -> EventSink {
    Arc::new(move |event: Event| {
        let emit = |kind: FlashEventKind, payload: *const c_void| {
            // SAFETY: the app registered `callback` for exactly this signature; each arm below
            // guarantees `payload` matches `kind`'s ownership and lifetime contract.
            unsafe { callback(ctx.get(), kind as u32, payload) };
        };
        match event {
            Event::ResultsStale => {
                // No payload.
                emit(FlashEventKind::ResultsStale, std::ptr::null());
            }
            Event::SettingsChanged(section) => {
                emit_str(FlashEventKind::SettingsChanged, section, emit);
            }
            Event::IndexProgress(status) => {
                // Borrowed for the call only; outlives it on this stack frame.
                let status = FlashIndexStatus::from(status);
                emit(
                    FlashEventKind::IndexProgress,
                    (&raw const status).cast::<c_void>(),
                );
            }
            Event::ShortcutsDanglingChanged(pair) => {
                // Borrowed for the call only; outlives it on this stack frame.
                let counts = FlashShortcutsDangling::from(pair);
                emit(
                    FlashEventKind::ShortcutsDanglingChanged,
                    (&raw const counts).cast::<c_void>(),
                );
            }
            Event::PluginAction {
                plugin,
                action,
                origin,
            } => {
                // Borrowed for the call only; the event and its texts outlive it.
                crate::plugins::fire_plugin_action(&plugin, action, origin, |event| {
                    emit(FlashEventKind::PluginAction, event.cast::<c_void>());
                });
            }
            Event::PluginsChanged => {
                // No payload.
                emit(FlashEventKind::PluginsChanged, std::ptr::null());
            }
            Event::ProgramDone(done) => {
                // Borrowed for the call only; `done.message` stays alive on this stack frame.
                let payload = FlashProgramDone::from_done(&done);
                emit(
                    FlashEventKind::ProgramDone,
                    (&raw const payload).cast::<c_void>(),
                );
            }
            Event::SecretReady(ready) => emit_secret_ready(ready, emit),
            Event::VaultState(state) => emit_vault_state(&state, emit),
            Event::AccountChanged(change) => emit_account_changed(change.notices, emit),
            Event::PluginSecretsWanted(plugin) => {
                emit_str(FlashEventKind::PluginSecretsWanted, &plugin, emit);
            }
            Event::StoreChanged => {
                emit(FlashEventKind::StoreChanged, std::ptr::null());
            }
            Event::StoreNotice(ev) => crate::store::emit_store_notice(&ev, emit),
            Event::PageState { plugin, page_no } => emit_page_state(&plugin, page_no, emit),
            Event::PluginImage { plugin, image_ref } => {
                emit_plugin_image(&plugin, &image_ref, emit);
            }
            Event::PluginMenuChanged(plugin) => {
                emit_str(FlashEventKind::PluginMenuChanged, &plugin, emit);
            }
            Event::OAuthChanged(plugin) => {
                emit_str(FlashEventKind::OauthChanged, &plugin, emit);
            }
            Event::ImageTextWanted(req) => emit_image_text_wanted(&req, emit),
            Event::CalendarChanged { notices } => emit_calendar_changed(notices, emit),
            Event::NotesChanged => emit(FlashEventKind::NotesChanged, std::ptr::null()),
            Event::FocusChanged => emit(FlashEventKind::FocusChanged, std::ptr::null()),
            Event::DictationChanged => emit(FlashEventKind::DictationChanged, std::ptr::null()),
            Event::AiChanged => emit(FlashEventKind::AiChanged, std::ptr::null()),
            Event::McpChanged => emit(FlashEventKind::McpChanged, std::ptr::null()),
            Event::BrowserBridgeChanged => {
                emit(FlashEventKind::BrowserBridgeChanged, std::ptr::null());
            }
            Event::StudioChanged => {
                emit(FlashEventKind::StudioChanged, std::ptr::null());
            }
            Event::AgentsChanged => {
                emit(FlashEventKind::AgentsChanged, std::ptr::null());
            }
            Event::PluginHostCall(req) => emit_plugin_host_call(&req, emit),
            Event::PluginToast(toast) => emit_plugin_toast(&toast, emit),
            Event::Error(err) => {
                // Borrowed for the call only and freed right after it returns.
                let error = new_error(&err);
                emit(FlashEventKind::Error, error.cast::<c_void>().cast_const());
                // SAFETY: created just above by `new_error` and never handed out for keeps.
                unsafe { free_error(error) };
            }
            Event::Results(bytes) => {
                let block = match into_raw_block(bytes) {
                    Ok(block) => block,
                    Err(err) => {
                        tracing::error!(target: "flash::core", error = %err, "result event dropped");
                        return;
                    }
                };
                // Ownership of `block` moves to the app, which frees it with `flash_results_free`.
                emit(FlashEventKind::Results, block.cast::<c_void>().cast_const());
            }
            Event::SyncChanged => emit(FlashEventKind::SyncChanged, std::ptr::null()),
        }
    })
}

/// Parses a caller-supplied `FlashConfig` prefix up to `config->struct_size`.
///
/// # Safety
/// `config` must be non-NULL and point to at least `config->struct_size` readable bytes, and
/// `data_dir` / `box_helper` must be readable for their `len` bytes during this call.
unsafe fn read_core_config(config: *const FlashConfig) -> Result<CoreConfig, Error> {
    // SAFETY: non-NULL; reading the leading u32 unaligned is valid for any config version.
    let struct_size =
        unsafe { std::ptr::addr_of!((*config).struct_size).read_unaligned() } as usize;
    if struct_size < FLASH_CONFIG_V1_SIZE {
        return Err(Error::InvalidArgument {
            what: "config.struct_size",
        });
    }
    // Field by field rather than `config.read()`: an older app's struct is only 40 bytes, and
    // reading the whole current struct would run past it.
    // SAFETY: struct_size covers the whole v1 prefix, which the caller guarantees is readable.
    let (dir, callback, ctx) = unsafe {
        (
            std::ptr::addr_of!((*config).data_dir).read_unaligned(),
            std::ptr::addr_of!((*config).callback).read_unaligned(),
            std::ptr::addr_of!((*config).ctx).read_unaligned(),
        )
    };
    let separator = if struct_size >= FLASH_CONFIG_SEPARATOR_END {
        // SAFETY: struct_size covers the field, which the caller guarantees is readable.
        unsafe { std::ptr::addr_of!((*config).decimal_separator).read_unaligned() }
    } else {
        0
    };
    let decimal_separator = match separator {
        0 | 0x2E => DecimalSeparator::Dot,
        0x2C => DecimalSeparator::Comma,
        _ => {
            return Err(Error::InvalidArgument {
                what: "config.decimal_separator",
            });
        }
    };
    let flags = if struct_size >= FLASH_CONFIG_FLAGS_END {
        // SAFETY: struct_size covers the field, which the caller guarantees is readable.
        unsafe { std::ptr::addr_of!((*config).flags).read_unaligned() }
    } else {
        0
    };
    if flags & !FLASH_CONFIG_FLAGS_KNOWN != 0 {
        return Err(Error::InvalidArgument {
            what: "config.flags",
        });
    }
    let box_helper = if struct_size >= FLASH_CONFIG_BOX_HELPER_END {
        // SAFETY: struct_size covers the field, which the caller guarantees is readable.
        let raw = unsafe { std::ptr::addr_of!((*config).box_helper).read_unaligned() };
        if raw.len == 0 {
            None
        } else {
            // SAFETY: caller guarantees `box_helper` is readable for `len` bytes during this call.
            let s = unsafe { str_arg(raw.ptr, raw.len, "config.box_helper") }?;
            let p = PathBuf::from(s);
            if !p.is_absolute() {
                return Err(Error::InvalidArgument {
                    what: "config.box_helper",
                });
            }
            Some(p)
        }
    } else {
        None
    };
    let random_key = if struct_size >= FLASH_CONFIG_RANDOM_KEY_END {
        // SAFETY: struct_size covers `random_key`, which the caller guarantees is readable.
        Some(unsafe { std::ptr::addr_of!((*config).random_key).read_unaligned() })
    } else {
        None
    };
    let host_services = if struct_size >= FLASH_CONFIG_HOST_SERVICES_END {
        // SAFETY: struct_size covers `host_services`, which the caller guarantees is readable.
        let ptr = unsafe { std::ptr::addr_of!((*config).host_services).read_unaligned() };
        // SAFETY: caller guarantees `ptr`, if non-NULL, points to a readable `FlashHostServices`.
        unsafe { read_host_services(ptr) }?
    } else {
        None
    };
    let flags2 = if struct_size >= FLASH_CONFIG_FLAGS2_END {
        // SAFETY: struct_size covers `flags2`, which the caller guarantees is readable.
        unsafe { std::ptr::addr_of!((*config).flags2).read_unaligned() }
    } else {
        0
    };
    if flags2 & !FLASH_CONFIG_FLAGS2_KNOWN != 0 {
        return Err(Error::InvalidArgument {
            what: "config.flags2",
        });
    }
    // SAFETY: the caller guarantees `data_dir` is readable for `len` bytes during this call.
    let data_dir = unsafe { str_arg(dir.ptr, dir.len, "config.data_dir") }?;
    let events = callback.map(|callback| event_sink(callback, CallbackCtx(ctx)));
    let mut cfg = CoreConfig {
        data_dir: PathBuf::from(data_dir),
        events,
        clock: None,
        developer_mode: Some(Arc::new(set_developer_mode)),
        decimal_separator,
        file_search_threads: None,
        home_dir: None,
        random_key,
        box_helper,
        host_services,
        ..CoreConfig::default()
    };
    apply_config_flags(&mut cfg, flags, flags2);
    Ok(cfg)
}

fn apply_config_flags(cfg: &mut CoreConfig, flags: u64, flags2: u64) {
    cfg.fallbacks = flags & FLASH_CONFIG_FLAG_FALLBACKS != 0;
    cfg.seed_web_searches = flags & FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES != 0;
    cfg.app_actions = flags & FLASH_CONFIG_FLAG_APP_ACTIONS != 0;
    cfg.file_actions = flags & FLASH_CONFIG_FLAG_FILE_ACTIONS != 0;
    cfg.clip_actions = flags & FLASH_CONFIG_FLAG_CLIP_ACTIONS != 0;
    cfg.media_commands = flags & FLASH_CONFIG_FLAG_MEDIA_COMMANDS != 0;
    cfg.app_commands = flags & FLASH_CONFIG_FLAG_APP_COMMANDS != 0;
    cfg.hidden_files_command = flags & FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND != 0;
    cfg.settings_panes = flags & FLASH_CONFIG_FLAG_SETTINGS_PANES != 0;
    cfg.apple_shortcuts = flags & FLASH_CONFIG_FLAG_APPLE_SHORTCUTS != 0;
    cfg.processes = flags & FLASH_CONFIG_FLAG_PROCESSES != 0;
    cfg.audio_devices = flags & FLASH_CONFIG_FLAG_AUDIO_DEVICES != 0;
    cfg.timers = flags & FLASH_CONFIG_FLAG_TIMERS != 0;
    cfg.selected_text = flags & FLASH_CONFIG_FLAG_SELECTED_TEXT != 0;
    cfg.windows = flags & FLASH_CONFIG_FLAG_WINDOWS != 0;
    cfg.window_layouts = flags & FLASH_CONFIG_FLAG_WINDOW_LAYOUTS != 0;
    cfg.row_controls = flags & FLASH_CONFIG_FLAG_ROW_CONTROLS != 0;
    cfg.dev_tools = flags & FLASH_CONFIG_FLAG_DEV_TOOLS != 0;
    cfg.color_picker = flags & FLASH_CONFIG_FLAG_COLOR_PICKER != 0;
    cfg.open_windows = flags & FLASH_CONFIG_FLAG_OPEN_WINDOWS != 0;
    cfg.tertiary_key = flags & FLASH_CONFIG_FLAG_TERTIARY_KEY != 0;
    cfg.link_entries = flags & FLASH_CONFIG_FLAG_LINK_ENTRIES != 0;
    cfg.snippet_templates = flags & FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES != 0;
    cfg.menu_items = flags & FLASH_CONFIG_FLAG_MENU_ITEMS != 0;
    cfg.lookups = flags & FLASH_CONFIG_FLAG_LOOKUPS != 0;
    cfg.calc_history = flags & FLASH_CONFIG_FLAG_CALC_HISTORY != 0;
    cfg.integrations = flags & FLASH_CONFIG_FLAG_INTEGRATIONS != 0;
    cfg.shell = flags & FLASH_CONFIG_FLAG_SHELL != 0;
    cfg.terminals = flags & FLASH_CONFIG_FLAG_TERMINALS != 0;
    cfg.packages = flags & FLASH_CONFIG_FLAG_PACKAGES != 0;
    cfg.onepassword = flags & FLASH_CONFIG_FLAG_ONEPASSWORD != 0;
    cfg.bitwarden = flags & FLASH_CONFIG_FLAG_BITWARDEN != 0;
    cfg.text_records = flags & FLASH_CONFIG_FLAG_TEXT_RECORDS != 0;
    cfg.snippet_expansion_modes = flags & FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES != 0;
    cfg.arguments = flags & FLASH_CONFIG_FLAG_ARGUMENTS != 0;
    cfg.clip_tools = flags & FLASH_CONFIG_FLAG_CLIP_TOOLS != 0;
    cfg.qr_decode = flags & FLASH_CONFIG_FLAG_QR_DECODE != 0;
    cfg.qr_codes = flags & FLASH_CONFIG_FLAG_QR_CODES != 0;
    cfg.monitor = flags & FLASH_CONFIG_FLAG_MONITOR != 0;
    cfg.ip_addresses = flags & FLASH_CONFIG_FLAG_IP_ADDRESSES != 0;
    cfg.speed_test = flags & FLASH_CONFIG_FLAG_SPEED_TEST != 0;
    cfg.bluetooth = flags & FLASH_CONFIG_FLAG_BLUETOOTH != 0;
    cfg.wifi = flags & FLASH_CONFIG_FLAG_WIFI != 0;
    cfg.dark_mode_command = flags & FLASH_CONFIG_FLAG_DARK_MODE_COMMAND != 0;
    cfg.plugin_secrets = flags & FLASH_CONFIG_FLAG_PLUGIN_SECRETS != 0;
    cfg.sync = flags & FLASH_CONFIG_FLAG_SYNC != 0;
    cfg.store = flags & FLASH_CONFIG_FLAG_STORE != 0;
    cfg.plugin_views = flags & FLASH_CONFIG_FLAG_PLUGIN_VIEWS != 0;
    cfg.file_selection = flags & FLASH_CONFIG_FLAG_FILE_SELECTION != 0;
    cfg.rates = flags & FLASH_CONFIG_FLAG_RATES != 0;
    cfg.plugin_menu_bar = flags & FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR != 0;
    cfg.create_plugin = flags & FLASH_CONFIG_FLAG_CREATE_PLUGIN != 0;
    cfg.front_tab = flags & FLASH_CONFIG_FLAG_FRONT_TAB != 0;
    cfg.now_playing = flags & FLASH_CONFIG_FLAG_NOW_PLAYING != 0;
    cfg.browsers = flags & FLASH_CONFIG_FLAG_BROWSERS != 0;
    cfg.browser_tabs = flags & FLASH_CONFIG_FLAG_BROWSER_TABS != 0;
    cfg.web_panel = flags & FLASH_CONFIG_FLAG_WEB_PANEL != 0;
    cfg.plugin_oauth = flags & FLASH_CONFIG_FLAG_PLUGIN_OAUTH != 0;
    cfg.screenshots = flags & FLASH_CONFIG_FLAG_SCREENSHOTS != 0;
    cfg.capture = flags & FLASH_CONFIG_FLAG_CAPTURE != 0;
    cfg.text_in_images = flags & FLASH_CONFIG_FLAG_TEXT_IN_IMAGES != 0;
    cfg.contacts = flags & FLASH_CONFIG_FLAG_CONTACTS != 0;
    cfg.calendar = flags & FLASH_CONFIG_FLAG_CALENDAR != 0;
    cfg.reminders = flags2 & FLASH_CONFIG_FLAG2_REMINDERS != 0;
    cfg.app_notes = flags2 & FLASH_CONFIG_FLAG2_APP_NOTES != 0;
    cfg.app_note_create = flags2 & FLASH_CONFIG_FLAG2_APP_NOTE_CREATE != 0;
    cfg.emoji = flags2 & FLASH_CONFIG_FLAG2_EMOJI != 0;
    cfg.small_wins = flags2 & FLASH_CONFIG_FLAG2_SMALL_WINS != 0;
    cfg.notes = flags2 & FLASH_CONFIG_FLAG2_NOTES != 0;
    cfg.pack16_a = flags2 & FLASH_CONFIG_FLAG2_PACK16_A != 0;
    cfg.plugin_core_caps = flags2 & FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS != 0;
    cfg.plugin_commands = flags2 & FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS != 0;
    cfg.plugin_rich_ui = flags2 & FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI != 0;
    cfg.plugin_visuals = flags2 & FLASH_CONFIG_FLAG2_PLUGIN_VISUALS != 0;
    cfg.pack16_b = flags2 & FLASH_CONFIG_FLAG2_PACK16_B != 0;
    cfg.pack16_c = flags2 & FLASH_CONFIG_FLAG2_PACK16_C != 0;
    cfg.pack16_d = flags2 & FLASH_CONFIG_FLAG2_PACK16_D != 0;
    cfg.pack16_e = flags2 & FLASH_CONFIG_FLAG2_PACK16_E != 0;
    cfg.pack16_f = flags2 & FLASH_CONFIG_FLAG2_PACK16_F != 0;
    cfg.pack16_g = flags2 & FLASH_CONFIG_FLAG2_PACK16_G != 0;
    cfg.pack36_a = flags2 & FLASH_CONFIG_FLAG2_PACK36_A != 0;
    cfg.pack36_b = flags2 & FLASH_CONFIG_FLAG2_PACK36_B != 0;
    cfg.pack36_c = flags2 & FLASH_CONFIG_FLAG2_PACK36_C != 0;
    cfg.pack30_a = flags2 & FLASH_CONFIG_FLAG2_PACK30_A != 0;
    cfg.pack36_d = flags2 & FLASH_CONFIG_FLAG2_PACK36_D != 0;
    cfg.pack36_e = flags2 & FLASH_CONFIG_FLAG2_PACK36_E != 0;
    cfg.pack30_b = flags2 & FLASH_CONFIG_FLAG2_PACK30_B != 0;
    cfg.pack36_f = flags2 & FLASH_CONFIG_FLAG2_PACK36_F != 0;
    cfg.pack30_c = flags2 & FLASH_CONFIG_FLAG2_PACK30_C != 0;
    cfg.pack30_d = flags2 & FLASH_CONFIG_FLAG2_PACK30_D != 0;
    cfg.host_tools = flags2 & FLASH_CONFIG_FLAG2_HOST_TOOLS != 0;
    cfg.agents = flags2 & FLASH_CONFIG_FLAG2_AGENTS != 0;
}

/// Creates a core handle and writes it to `*out_core`.
///
/// `config` is read during the call only. `config->struct_size` below 40 (the first version) is
/// `FLASH_STATUS_INVALID_ARGUMENT`; a 40-byte config from an older app keeps working and uses a
/// `.` decimal separator; a larger size is accepted and only the known prefix is read. A
/// `decimal_separator` other than 0, `'.'` or `','` is `FLASH_STATUS_INVALID_ARGUMENT`; the field
/// is read only when `struct_size` is at least 44. `flags` is read only when `struct_size` is at
/// least 56; a bit other than `FLASH_CONFIG_FLAG_FALLBACKS`,
/// `FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES`, `FLASH_CONFIG_FLAG_APP_ACTIONS`,
/// `FLASH_CONFIG_FLAG_FILE_ACTIONS`, `FLASH_CONFIG_FLAG_CLIP_ACTIONS`,
/// `FLASH_CONFIG_FLAG_MEDIA_COMMANDS`, `FLASH_CONFIG_FLAG_APP_COMMANDS`,
/// `FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND`, `FLASH_CONFIG_FLAG_DARK_MODE_COMMAND`,
/// `FLASH_CONFIG_FLAG_SELECTED_TEXT`, `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`, and the other defined
/// `FLASH_CONFIG_FLAG_*` bits is `FLASH_STATUS_INVALID_ARGUMENT`, so a typo never silently does
/// nothing. `flags2` is read only when `struct_size` is at least 120, and unknown bits in `flags2`
/// likewise return `FLASH_STATUS_INVALID_ARGUMENT`. Without `FLASH_CONFIG_FLAG_FALLBACKS` no block
/// holds a fallback row or a `FLASH_ACTION_KIND_SEARCH_LIST` action. `data_dir` must be non-empty
/// UTF-8; the folder
/// is created if missing (failure: `FLASH_STATUS_IO`). `*out_core` is NULL on any failure. A NULL
/// callback drops events. A NULL `config` or `out_core` is `FLASH_STATUS_INVALID_ARGUMENT`. The
/// handle is owned by the app and released with `flash_core_free`. Thread-safe.
///
/// The callback runs only on core threads, never inline on the calling thread and never while a
/// core lock is held; it may call back into the core but must never free the core it is called by.
///
/// Start-up opens (or creates) `config.toml` in `data_dir` and `flash.db` in its `db` folder. A
/// database written by a newer flash fails with `FLASH_STATUS_DATABASE_TOO_NEW` and is not
/// touched; a damaged one is moved aside (only the newest damaged copy is kept) and reported later
/// through a `FLASH_EVENT_KIND_ERROR` event. A row that cannot be read (text that is not
/// UTF-8) is skipped, left on disk and reported once through a `FLASH_EVENT_KIND_ERROR` event of
/// kind `FLASH_STATUS_DATABASE_CORRUPT` whose details carry only per-table counts.
/// The core applies `core.developer_mode` to the process-wide log level; with two cores in
/// one process the last applied value wins.
///
/// Open at most one core per `data_dir`. A second core on the same folder is not detected and is
/// not supported: both would write `config.toml`, `flash.db` and the file index.
///
/// # Safety
/// `config` must be NULL or point to at least `config->struct_size` readable bytes, its
/// `data_dir` must be readable for `len` bytes, `ctx` must be usable from any thread, and
/// `out_core` / `out_err` must each be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_core_new(
    config: *const FlashConfig,
    out_core: *mut *mut FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_core.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writing one pointer.
            unsafe { out_core.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        if config.is_null() {
            return Err(Error::InvalidArgument { what: "config" });
        }
        if out_core.is_null() {
            return Err(Error::InvalidArgument { what: "out_core" });
        }
        // SAFETY: `config` is non-NULL and satisfies this function's safety contract.
        let core = Core::new(unsafe { read_core_config(config) }?)?;
        let handle = Box::into_raw(Box::new(FlashCore { inner: core }));
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_core.write(handle) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Frees a core handle. NULL is a no-op.
///
/// Stops the config watcher, joins the search thread, stops the indexer thread (a running scan quits;
/// queued file changes still apply), then lets the writer commit what is queued; the indexer and the
/// writer share one 2 s cap from the start of the call (work still queued after it is dropped and only
/// its count is logged),
/// so no callback runs after this returns. A callback that
/// re-enters the core while this call waits for it may still call in; any background work it
/// tries to start is refused with `FLASH_STATUS_CANCELLED`. Must not race any other call on the
/// same handle from app threads and must not be called from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a handle from `flash_core_new` that has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_core_free(core: *mut FlashCore) {
    if core.is_null() {
        return;
    }
    boundary_void("flash_core_free", || {
        // Shut down through a shared reference first: callbacks may still re-enter through their
        // own `&Core` until they are joined, so the Box is only reclaimed once they are all gone.
        // SAFETY: per the contract this is a live handle from `flash_core_new`.
        unsafe { &(*core).inner }.shutdown();
        // SAFETY: the live Box from `flash_core_new`, freed exactly once; no core thread is left.
        drop(unsafe { Box::from_raw(core) });
    });
}

/// Updates the local IANA time zone and clock hour cycle used by date and time calculations.
///
/// Thread-safe, allowed inside the event callback, and stores nothing on disk. Returns
/// `FLASH_STATUS_INVALID_ARGUMENT` when `core` or `locale` is NULL, `locale->struct_size` is
/// below `FLASH_LOCALE_V1_SIZE`, `locale->hour_cycle` is not a `FLASH_HOUR_CYCLE_*` value, or
/// `locale->time_zone` is not valid UTF-8 or longer than 64 bytes. A well-formed zone id not in
/// the bundled database is accepted and treated as unknown (with one count-only warning, never
/// logging the id). Returns `FLASH_STATUS_CANCELLED` once `flash_core_free` has started. Marks
/// results stale when either value changes.
///
/// # Safety
/// `core` must be NULL or a live handle; `locale` must be NULL or point to at least
/// `locale->struct_size` readable bytes whose `time_zone` slice is readable during this call;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_locale_set(
    core: *const FlashCore,
    locale: *const FlashLocale,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if locale.is_null() {
            return Err(Error::InvalidArgument { what: "locale" });
        }
        // SAFETY: non-NULL; the leading u32 alone is readable for any struct version.
        let struct_size = unsafe { std::ptr::addr_of!((*locale).struct_size).read_unaligned() };
        if struct_size < FLASH_LOCALE_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "locale.struct_size",
            });
        }
        // SAFETY: struct_size covers at least the V1 fields (struct_size, hour_cycle, time_zone).
        let hour_cycle_raw = unsafe { std::ptr::addr_of!((*locale).hour_cycle).read_unaligned() };
        // SAFETY: struct_size covers the V1 `time_zone` field.
        let time_zone_raw = unsafe { std::ptr::addr_of!((*locale).time_zone).read_unaligned() };
        let hour_cycle = HourCycle::from_raw(hour_cycle_raw).ok_or(Error::InvalidArgument {
            what: "locale.hour_cycle",
        })?;
        // SAFETY: the caller guarantees `time_zone` is readable for `len` bytes during this call.
        let tz_str = unsafe { str_arg(time_zone_raw.ptr, time_zone_raw.len, "locale.time_zone") }?;
        let time_zone = (!tz_str.is_empty()).then(|| tz_str.to_owned());
        let currency = if struct_size >= FLASH_LOCALE_V2_SIZE {
            // SAFETY: struct_size covers the V2 `currency` field.
            let ccy_raw = unsafe { std::ptr::addr_of!((*locale).currency).read_unaligned() };
            // SAFETY: the caller guarantees `currency` is readable for `len` bytes during this call.
            let ccy_str = unsafe { str_arg(ccy_raw.ptr, ccy_raw.len, "locale.currency") }?;
            (!ccy_str.is_empty()).then(|| ccy_str.to_owned())
        } else {
            None
        };
        core.set_locale(&Locale {
            time_zone,
            hour_cycle,
            currency,
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Resolves a handle argument to a reference.
///
/// # Safety
/// `core` must be NULL or a live handle that outlives `'a`.
pub(crate) unsafe fn core_ref<'a>(core: *const FlashCore) -> Result<&'a Core, Error> {
    if core.is_null() {
        return Err(Error::InvalidArgument { what: "core" });
    }
    // SAFETY: non-NULL, and the caller guarantees a live handle.
    Ok(unsafe { &(*core).inner })
}
