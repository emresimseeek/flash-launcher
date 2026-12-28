//! Maps the real layer-shell panel without taking keyboard focus so `grim` can photograph
//! made-up states on a secondary monitor (`--preview <scene> --monitor <connector>`).

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use flash_core::plugins::clipboard::{ClipItem, ClipKind};
use gtk4::glib;
use gtk4::prelude::*;

use crate::input::ActiveScope;
use crate::panel::PanelApp;

/// Seeds synthetic clips and files inside `data_dir` (never touches the user's real data or clipboard)
/// and sets up the requested scene inside the mapped panel.
pub fn configure_scene(
    state: &Rc<RefCell<PanelApp>>,
    scene: &str,
    data_dir: &Path,
) -> Result<(), String> {
    let abs_data = fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let sample_dir = abs_data.join("sample-files");
    fs::create_dir_all(&sample_dir).map_err(|e| format!("create sample dir: {e}"))?;
    let note_path = sample_dir.join("quarterly-notes.md");
    fs::write(
        &note_path,
        "# Q4 Planning Notes\n\n- Finalize release checklist\n- Audit Wayland clipboard markers\n- Measure cold start latency\n- Review design token contrast\n",
    )
    .map_err(|e| format!("write sample note: {e}"))?;
    let img_path = sample_dir.join("palette-card.png");
    let png = make_sample_png(320, 200);
    fs::write(&img_path, &png).map_err(|e| format!("write sample png: {e}"))?;
    let cfg_path = sample_dir.join("service-config.toml");
    fs::write(
        &cfg_path,
        "[server]\nhost = \"127.0.0.1\"\nport = 8080\ntimeout_ms = 2500\n",
    )
    .map_err(|e| format!("write sample config: {e}"))?;

    let st = state.borrow();
    match scene {
        "clipboard-text" | "clip-editor" | "clip-rename" | "qr-code" => {
            if let Err(err) = st.core.clipboard_changed(&ClipItem {
                kind: ClipKind::Text,
                text: "https://example.org/docs/wayland-data-control\n",
                html: &[],
                rtf: &[],
                png: &[],
                paths: &[],
                source_app: "firefox",
            }) {
                crate::panel::report_core_error("clipboard_changed", &err);
            }
            if let Err(err) = st.core.clipboard_changed(&ClipItem {
                kind: ClipKind::Text,
                text: "fn clamp_window(width: i32, max_w: i32) -> i32 {\n    width.max(320).min(max_w)\n}\n",
                html: &[],
                rtf: &[],
                png: &[],
                paths: &[],
                source_app: "zed",
            }) {
                crate::panel::report_core_error("clipboard_changed", &err);
            }
        }
        "clipboard-image" => {
            if let Err(err) = st.core.clipboard_changed(&ClipItem {
                kind: ClipKind::Image,
                text: "",
                html: &[],
                rtf: &[],
                png: &png,
                paths: &[],
                source_app: "org.gnome.Snapshot",
            }) {
                crate::panel::report_core_error("clipboard_changed", &err);
            }
        }
        "clipboard-files" => {
            let p1 = note_path.to_string_lossy().into_owned();
            let p2 = cfg_path.to_string_lossy().into_owned();
            let refs = [p1.as_str(), p2.as_str()];
            if let Err(err) = st.core.clipboard_changed(&ClipItem {
                kind: ClipKind::Files,
                text: "",
                html: &[],
                rtf: &[],
                png: &[],
                paths: &refs,
                source_app: "nautilus",
            }) {
                crate::panel::report_core_error("clipboard_changed", &err);
            }
        }
        "files" => {
            let root_json = serde_json::to_string(&vec![sample_dir.to_string_lossy().into_owned()])
                .unwrap_or_else(|_| "[]".to_owned());
            st.core
                .setting_set("files.roots", &root_json)
                .map_err(|e| format!("setting files.roots failed: {e}"))?;
            st.core
                .index_scan()
                .map_err(|e| format!("index_scan failed: {e}"))?;
        }
        _ => {}
    }
    drop(st);

    // Wait briefly so async clipboard/file index writes land before entering the scene.
    let scene_owned = scene.to_owned();
    let note_path_owned = note_path.to_string_lossy().into_owned();
    let delay_ms = if scene == "files" { 600 } else { 200 };
    let _ = state;
    glib::timeout_add_local_once(Duration::from_millis(delay_ms), move || {
        crate::panel::with_app_state(move |st| match scene_owned.as_str() {
            "actions" => {
                st.open_actions();
            }
            "clipboard-text" | "clipboard-image" | "clipboard-files" => {
                st.enter_scope(ActiveScope::Clipboard, "");
            }
            "clip-editor" => {
                st.enter_scope(ActiveScope::Clipboard, "");
                st.clip_overlays
                    .open_editor("https://example.org/docs/wayland-data-control\n\nfn clamp_window(width: i32, max_w: i32) -> i32 {\n    width.max(320).min(max_w)\n}");
            }
            "clip-rename" => {
                st.enter_scope(ActiveScope::Clipboard, "");
                st.clip_overlays
                    .open_rename("0".repeat(64), "Wayland Data Control Docs");
            }
            "qr-code" => {
                st.footer_capsule.set_visible(false);
                let _ = st
                    .views
                    .qr
                    .show("https://example.org/docs/wayland-data-control");
            }
            "info-view" => {
                st.info_overlay.open_info(&note_path_owned);
            }
            "files" => {
                st.enter_scope(ActiveScope::Files, "notes");
            }
            "calculator" => {
                st.set_query_text("128 * 3.5 + 42");
                st.submit_search();
            }
            "emoji" => {
                st.enter_scope(ActiveScope::Emoji, "");
            }
            "qr" => {
                st.footer_capsule.set_visible(false);
                let _ = st.views.qr.show("https://example.org/flash-launcher");
            }
            "shell-output" => {
                st.scroll.set_visible(false);
                st.message_label.set_visible(false);
                st.footer_capsule.set_visible(false);
                st.views.shell_output.show_static(
                    "uname -a && ls -la",
                    "Exit 0 \u{00b7} 14 ms",
                    true,
                    "Linux archbox 6.14.2-arch1-1 x86_64 GNU/Linux\n\ntotal 24\ndrwxr-xr-x 2 demo demo 4096 Dec 28 08:30 .\n-rw-r--r-- 1 demo demo  182 Dec 28 08:30 notes.md\n-rw-r--r-- 1 demo demo   96 Dec 28 08:30 config.toml\n",
                );
            }
            "form" => {
                use flash_pages::form::{
                    CompiledField, CompiledForm, CompiledOption, FIELD_FLAG_DEFAULT_ON,
                    FIELD_FLAG_REQUIRED, FieldKind,
                };
                st.scroll.set_visible(false);
                st.message_label.set_visible(false);
                st.footer_capsule.set_visible(false);
                let form = CompiledForm {
                    title: "Create Quick Action".to_owned(),
                    submit_title: "Save Action".to_owned(),
                    approx_bytes: 0,
                    fields: vec![
                        CompiledField {
                            field_no: 0,
                            kind: FieldKind::Description,
                            id: "intro".to_owned(),
                            title: "Configure a reusable launcher shortcut with optional environment settings.".to_owned(),
                            flags: 0,
                            limit: 0,
                            max_bytes: 0,
                            default_value: String::new(),
                            hint: String::new(),
                            options: Vec::new(),
                        },
                        CompiledField {
                            field_no: 1,
                            kind: FieldKind::Text,
                            id: "name".to_owned(),
                            title: "Name".to_owned(),
                            flags: FIELD_FLAG_REQUIRED,
                            limit: 0,
                            max_bytes: 0,
                            default_value: "Deploy Staging".to_owned(),
                            hint: "Action title\n".to_owned(),
                            options: Vec::new(),
                        },
                        CompiledField {
                            field_no: 2,
                            kind: FieldKind::Choice,
                            id: "env".to_owned(),
                            title: "Target".to_owned(),
                            flags: 0,
                            limit: 0,
                            max_bytes: 0,
                            default_value: "staging".to_owned(),
                            hint: String::new(),
                            options: vec![
                                CompiledOption { value: "staging".to_owned(), title: "Staging".to_owned(), default_selected: true },
                                CompiledOption { value: "preview".to_owned(), title: "Preview".to_owned(), default_selected: false },
                            ],
                        },
                        CompiledField {
                            field_no: 3,
                            kind: FieldKind::Toggle,
                            id: "notify".to_owned(),
                            title: "Notify".to_owned(),
                            flags: FIELD_FLAG_DEFAULT_ON,
                            limit: 0,
                            max_bytes: 0,
                            default_value: "true".to_owned(),
                            hint: "Send a desktop notification when finished\n".to_owned(),
                            options: Vec::new(),
                        },
                        CompiledField {
                            field_no: 4,
                            kind: FieldKind::TextArea,
                            id: "script".to_owned(),
                            title: "Command".to_owned(),
                            flags: 0,
                            limit: 0,
                            max_bytes: 0,
                            default_value: "cargo build --release\necho Done".to_owned(),
                            hint: String::new(),
                            options: Vec::new(),
                        },
                    ],
                };
                st.views.form.show_form(&form);
            }
            "page" => {
                use flash_pages::model::{DocBlock, DocBuilder, DocRun};
                st.scroll.set_visible(false);
                st.message_label.set_visible(false);
                st.footer_capsule.set_visible(false);
                let mut b = DocBuilder::new();
                b.push_title("Service Status");
                b.push_meta("Region", "eu-central-1", None);
                b.push_meta("Version", "0.4.0", None);
                let h_no = b.next_block_no();
                b.push_run(DocRun {
                    block: DocBlock::Heading,
                    level: 2,
                    block_no: h_no,
                    style: 0,
                    number: 0,
                    text: "Overview".to_owned(),
                    target: String::new(),
                });
                let p_no = b.next_block_no();
                b.push_run(DocRun {
                    block: DocBlock::Paragraph,
                    level: 0,
                    block_no: p_no,
                    style: 0,
                    number: 0,
                    text: "All local workers are healthy and responding within the configured latency budget.".to_owned(),
                    target: String::new(),
                });
                let q_no = b.next_block_no();
                b.push_run(DocRun {
                    block: DocBlock::Quote,
                    level: 1,
                    block_no: q_no,
                    style: 0,
                    number: 0,
                    text: "Zero background network calls run when online features are disabled."
                        .to_owned(),
                    target: String::new(),
                });
                let c_no = b.next_block_no();
                b.push_run(DocRun {
                    block: DocBlock::Code,
                    level: 0,
                    block_no: c_no,
                    style: 0,
                    number: 0,
                    text: "systemctl --user status flash-agent.service".to_owned(),
                    target: String::new(),
                });
                let doc = b.finish();
                st.views.page.show_document(&doc);
            }
            "widgets" => {
                let _ = st.core.setting_set("widgets.enabled", "true");
                let _ = st
                    .core
                    .setting_set("widgets.order", "[\"system_monitor\", \"now_playing\"]");
                st.widget_strip.set_visible(true, true);
                let snap = crate::system::MonitorBentoSnapshot {
                    cpu_percent: Some(27.0),
                    cpu_cores: 16,
                    memory_used_bytes: 18_200_000_000,
                    memory_total_bytes: 34_359_738_368,
                    net_rx_bytes_per_sec: Some(2_400_000.0),
                    net_tx_bytes_per_sec: Some(420_000.0),
                    has_battery: false,
                    battery_percent: 0,
                    battery_on_power: false,
                    battery_charging: false,
                    has_disk: true,
                    disk_available_bytes: 612_000_000_000,
                    disk_total_bytes: 1_000_000_000_000,
                    disk_name: "/".to_owned(),
                    temperature: Some(crate::system::TemperatureReading {
                        label: "k10temp".to_owned(),
                        celsius: 48.0,
                    }),
                };
                st.widget_strip.update_system(&snap);
                st.widget_strip.update_media(
                    "Midnight Signal",
                    "Harbor Station \u{00B7} Analog Weather",
                    true,
                );
                st.refresh_home();
            }
            "monitor" => {
                use flash_core::abi_monitor::MONITOR_FLAG_HAS_DISK;
                use flash_core::plugins::monitor::MonitorSample;
                let s1 = MonitorSample {
                    flags: MONITOR_FLAG_HAS_DISK,
                    taken_at_ns: 1_000_000_000,
                    cpu_busy_ticks: 1000,
                    cpu_total_ticks: 10_000,
                    memory_total_bytes: 34_359_738_368,
                    memory_used_bytes: 18_200_000_000,
                    disk_total_bytes: 1_000_000_000_000,
                    disk_available_bytes: 612_000_000_000,
                    net_received_bytes: 1_000_000,
                    net_sent_bytes: 500_000,
                    cpu_count: 16,
                    battery_percent: 0,
                    battery_minutes: -1,
                    disk_name: "/".to_owned(),
                };
                let mut s2 = s1.clone();
                s2.taken_at_ns = 2_000_000_000;
                s2.cpu_busy_ticks = 1270;
                s2.cpu_total_ticks = 11_000;
                s2.net_received_bytes = 3_400_000;
                s2.net_sent_bytes = 920_000;
                let _ = st.core.set_monitor_sample(s1);
                let _ = st.core.set_monitor_sample(s2);
                st.scope = ActiveScope::Monitor;
                st.entry
                    .set_placeholder_text(Some(ActiveScope::Monitor.placeholder()));
                st.hint_box.set_visible(false);
                st.monitor_bento.seed_demo();
                st.monitor_bento.set_visible(true);
                st.submit_search();
            }
            "processes" => {
                use flash_core::plugins::processes::ProcessRecord;
                let _ = st.core.set_processes(vec![
                    ProcessRecord {
                        pid: 4120,
                        start_us: 100_000,
                        footprint_bytes: 320 * 1024 * 1024,
                        name: "dev-server".to_owned(),
                        icon_key: String::new(),
                        ports: vec![3000, 5173],
                    },
                    ProcessRecord {
                        pid: 5230,
                        start_us: 200_000,
                        footprint_bytes: 148 * 1024 * 1024,
                        name: "api-worker".to_owned(),
                        icon_key: String::new(),
                        ports: vec![8080],
                    },
                    ProcessRecord {
                        pid: 6180,
                        start_us: 300_000,
                        footprint_bytes: 940 * 1024 * 1024,
                        name: "code-editor".to_owned(),
                        icon_key: String::new(),
                        ports: vec![],
                    },
                    ProcessRecord {
                        pid: 7042,
                        start_us: 400_000,
                        footprint_bytes: 410 * 1024 * 1024,
                        name: "web-browser".to_owned(),
                        icon_key: String::new(),
                        ports: vec![],
                    },
                ]);
                st.scope = ActiveScope::Processes;
                st.entry
                    .set_placeholder_text(Some(ActiveScope::Processes.placeholder()));
                st.hint_box.set_visible(false);
                st.submit_search();
            }
            "media" => {
                st.scope = ActiveScope::NowPlaying;
                st.entry
                    .set_placeholder_text(Some(ActiveScope::NowPlaying.placeholder()));
                st.hint_box.set_visible(false);
                st.scroll.set_visible(false);
                st.message_label.set_visible(false);
                st.footer_capsule.set_visible(false);
                st.media_view.seed_demo();
                st.media_view.set_visible(true);
            }
            "mixer" => {
                st.window.set_visible(false);
                st.open_audio_mixer(true);
            }
            "mic-mute" => {
                st.window.set_visible(false);
                let app = st.app.clone();
                let mon = st.monitor_override.clone();
                st.mic_mute_overlay =
                    crate::audio::MicMuteOverlay::show(&app, mon.as_deref(), "MIC MUTED").ok();
            }
            "bluetooth" => {
                use flash_core::abi_monitor::{
                    BLUETOOTH_DEVICE_FLAG_CONNECTED, RadioAccess, RadioPower, RadioStatus,
                };
                use flash_core::plugins::bluetooth::BluetoothDeviceRecord;
                let _ = st.core.set_bluetooth_devices(
                    RadioStatus {
                        power: RadioPower::On,
                        access: RadioAccess::Allowed,
                    },
                    &[
                        BluetoothDeviceRecord {
                            address: "AA:BB:CC:11:22:01".to_owned(),
                            name: "Studio Headphones".to_owned(),
                            last_used_s: 300,
                            class_major: 0x04,
                            class_minor: 0x06,
                            flags: BLUETOOTH_DEVICE_FLAG_CONNECTED,
                        },
                        BluetoothDeviceRecord {
                            address: "AA:BB:CC:11:22:02".to_owned(),
                            name: "Travel Mouse".to_owned(),
                            last_used_s: 200,
                            class_major: 0x05,
                            class_minor: 0x20,
                            flags: BLUETOOTH_DEVICE_FLAG_CONNECTED,
                        },
                        BluetoothDeviceRecord {
                            address: "AA:BB:CC:11:22:03".to_owned(),
                            name: "Compact Keyboard".to_owned(),
                            last_used_s: 100,
                            class_major: 0x05,
                            class_minor: 0x10,
                            flags: 0,
                        },
                    ],
                );
                st.scope = ActiveScope::Bluetooth;
                st.entry
                    .set_placeholder_text(Some(ActiveScope::Bluetooth.placeholder()));
                st.hint_box.set_visible(false);
                st.submit_search();
            }
            "wifi" => {
                use flash_core::abi_monitor::{
                    RadioAccess, RadioPower, RadioStatus, WIFI_BAND_2GHZ, WIFI_BAND_5GHZ,
                    WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_KNOWN, WIFI_NETWORK_FLAG_SECURED,
                };
                use flash_core::plugins::wifi::WifiNetworkRecord;
                let _ = st.core.set_wifi_networks(
                    RadioStatus {
                        power: RadioPower::On,
                        access: RadioAccess::Allowed,
                    },
                    &[
                        WifiNetworkRecord {
                            ssid: "Studio-5G".to_owned(),
                            rssi_dbm: -52,
                            bands: WIFI_BAND_5GHZ,
                            flags: WIFI_NETWORK_FLAG_CURRENT
                                | WIFI_NETWORK_FLAG_KNOWN
                                | WIFI_NETWORK_FLAG_SECURED,
                            transmit_rate_mbps: 866,
                        },
                        WifiNetworkRecord {
                            ssid: "Workshop-Mesh".to_owned(),
                            rssi_dbm: -64,
                            bands: WIFI_BAND_2GHZ | WIFI_BAND_5GHZ,
                            flags: WIFI_NETWORK_FLAG_KNOWN | WIFI_NETWORK_FLAG_SECURED,
                            transmit_rate_mbps: 0,
                        },
                        WifiNetworkRecord {
                            ssid: "Guest-Lobby".to_owned(),
                            rssi_dbm: -74,
                            bands: WIFI_BAND_2GHZ,
                            flags: 0,
                            transmit_rate_mbps: 0,
                        },
                    ],
                );
                st.scope = ActiveScope::Wifi;
                st.entry
                    .set_placeholder_text(Some(ActiveScope::Wifi.placeholder()));
                st.hint_box.set_visible(false);
                st.submit_search();
            }
            "bluetooth-hud" => {
                st.window.set_visible(false);
                st.open_bluetooth_hud(true);
            }
            _ => {}
        });
    });
    Ok(())
}

/// Generates a minimal valid RGBA PNG with a smooth gradient for synthetic previews.
fn make_sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for y in 0..height {
        raw.push(0); // filter type None
        for x in 0..width {
            let r = (36 + (x * 160) / width.max(1)) as u8;
            let g = (75 + (y * 120) / height.max(1)) as u8;
            let b = (140 + ((x + y) * 70) / (width + height).max(1)) as u8;
            raw.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let idat = zlib_store(&raw);
    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &idat);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(chunk_type);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = data.chunks(65_535).peekable();
    while let Some(chunk) = chunks.next() {
        let last = u8::from(chunks.peek().is_none());
        let len = chunk.len() as u16;
        out.push(last);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Returns the target directory used for synthetic live-check pictures.
#[allow(dead_code)]
pub fn default_preview_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("previews")
}
