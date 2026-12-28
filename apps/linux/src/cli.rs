//! Command-line parsing for the launcher, its helper windows and the picture modes.

use std::env;
use std::path::PathBuf;

use crate::{calendar, default_data_dir, floating, notes, settings, theme};

#[derive(Debug)]
pub(crate) struct CliArgs {
    pub(crate) data_dir: PathBuf,
    pub(crate) monitor: Option<String>,
    /// Starts without showing the panel, for the start at login.
    pub(crate) background: bool,
    pub(crate) command: CliCommand,
}

#[derive(Debug, Clone)]
pub struct ScreenshotOptions {
    pub output: PathBuf,
    pub backdrop: Option<PathBuf>,
    pub query: Option<String>,
    pub dark: bool,
    pub monitor: Option<String>,
    pub sim_work_width: Option<i32>,
    pub sim_work_height: Option<i32>,
    pub canvas_width: Option<i32>,
    pub canvas_height: Option<i32>,
}

#[derive(Debug)]
pub(crate) enum CliCommand {
    Run,
    Toggle,
    Hotkey(String),
    HotkeyRelease(String),
    Settings,
    Notes(Option<String>),
    Calendar(Option<String>),
    Quit,
    SettingsHost {
        monitor: String,
        page: settings::SettingsPage,
        dark: Option<bool>,
        accent: Option<theme::AccentChoice>,
        size: Option<(i32, i32)>,
    },
    NotesHost {
        monitor: String,
        tab: notes::model::NotesTab,
        sample: bool,
        dark: Option<bool>,
    },
    CalendarHost {
        monitor: String,
        view: calendar::model::CalendarViewMode,
        inspector: bool,
        sample: bool,
        dark: Option<bool>,
    },
    FloatHost {
        monitor: String,
        kind: floating::FloatingKind,
        dark: Option<bool>,
    },
    Screenshot(ScreenshotOptions),
    Preview {
        scene: String,
        dark: bool,
    },
}

fn parse_pair(raw: &str, flag: &str) -> Result<(i32, i32), String> {
    let (w, h) = raw
        .split_once('x')
        .ok_or_else(|| format!("{flag} expects <W>x<H>"))?;
    let width: i32 = w
        .parse()
        .map_err(|_| format!("invalid width in {flag}: {w}"))?;
    let height: i32 = h
        .parse()
        .map_err(|_| format!("invalid height in {flag}: {h}"))?;
    Ok((width, height))
}

pub(crate) fn parse_args() -> Result<CliArgs, String> {
    let mut data_dir = default_data_dir();
    let mut monitor: Option<String> = None;
    let mut command = CliCommand::Run;
    let mut background = false;
    let mut screenshot_out: Option<PathBuf> = None;
    let mut backdrop: Option<PathBuf> = None;
    let mut query: Option<String> = None;
    let mut preview_scene: Option<String> = None;
    let mut dark = true;
    let mut dark_explicit: Option<bool> = None;
    let mut settings_host = false;
    let mut settings_page = settings::SettingsPage::General;
    let mut notes_host = false;
    let mut notes_tab = notes::model::NotesTab::Notes;
    let mut notes_sample = false;
    let mut calendar_host = false;
    let mut calendar_view = calendar::model::CalendarViewMode::Week;
    let mut calendar_inspector = false;
    let mut calendar_sample = false;
    let mut float_host: Option<floating::FloatingKind> = None;
    let mut accent_override: Option<theme::AccentChoice> = None;
    let mut settings_size: Option<(i32, i32)> = None;
    let mut sim_size: Option<(i32, i32)> = None;
    let mut canvas_size: Option<(i32, i32)> = None;
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--background" => background = true,
            "--data-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--data-dir requires a path".to_owned())?;
                data_dir = PathBuf::from(val);
            }
            "--monitor" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--monitor requires a connector name".to_owned())?;
                monitor = Some(val);
            }
            "--screenshot" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--screenshot requires an output file path".to_owned())?;
                screenshot_out = Some(PathBuf::from(val));
            }
            "--backdrop" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--backdrop requires an image path".to_owned())?;
                backdrop = Some(PathBuf::from(val));
            }
            "--query" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--query requires a search string".to_owned())?;
                query = Some(val);
            }
            "--preview" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--preview requires a scene name".to_owned())?;
                preview_scene = Some(val);
            }
            "--work-area" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--work-area requires <W>x<H>".to_owned())?;
                sim_size = Some(parse_pair(&val, "--work-area")?);
            }
            "--canvas" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--canvas requires <W>x<H>".to_owned())?;
                canvas_size = Some(parse_pair(&val, "--canvas")?);
            }
            "--appearance" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--appearance requires \"dark\" or \"light\"".to_owned())?;
                match val.as_str() {
                    "dark" => {
                        dark = true;
                        dark_explicit = Some(true);
                    }
                    "light" => {
                        dark = false;
                        dark_explicit = Some(false);
                    }
                    other => {
                        return Err(format!(
                            "invalid --appearance value: {other} (expected dark or light)"
                        ));
                    }
                }
            }
            "--settings-host" => settings_host = true,
            "--notes-host" => notes_host = true,
            "--notes-tab" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--notes-tab requires \"notes\" or \"tasks\"".to_owned())?;
                notes_tab = notes::model::NotesTab::from_slug(&val);
            }
            "--notes-sample" => notes_sample = true,
            "--calendar-host" => calendar_host = true,
            "--calendar-view" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--calendar-view requires day|5days|week".to_owned())?;
                calendar_view = calendar::model::CalendarViewMode::from_slug(&val);
            }
            "--calendar-inspector" => calendar_inspector = true,
            "--calendar-sample" => calendar_sample = true,
            "--float-host" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--float-host requires checklist|clock|timer".to_owned())?;
                float_host = Some(
                    floating::FloatingKind::from_slug(&val)
                        .ok_or_else(|| format!("unknown --float-host kind: {val}"))?,
                );
            }
            "--settings-page" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--settings-page requires a page name".to_owned())?;
                settings_page = settings::SettingsPage::from_slug(&val)
                    .ok_or_else(|| format!("unknown --settings-page: {val}"))?;
            }
            "--accent" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--accent requires a colour name".to_owned())?;
                accent_override = Some(theme::AccentChoice::from_setting(&val));
            }
            "--settings-size" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--settings-size requires <W>x<H>".to_owned())?;
                settings_size = Some(parse_pair(&val, "--settings-size")?);
            }
            "toggle" => command = CliCommand::Toggle,
            "hotkey" => {
                let val = args
                    .next()
                    .ok_or_else(|| "hotkey requires a combo string".to_owned())?;
                let canonical = flash_core::hotkey::canonical(&val)
                    .map_err(|e| format!("invalid hotkey combo: {e}"))?;
                command = CliCommand::Hotkey(canonical);
            }
            "hotkey-release" => {
                let val = args
                    .next()
                    .ok_or_else(|| "hotkey-release requires a combo string".to_owned())?;
                let canonical = flash_core::hotkey::canonical(&val)
                    .map_err(|e| format!("invalid hotkey combo: {e}"))?;
                command = CliCommand::HotkeyRelease(canonical);
            }
            "settings" => command = CliCommand::Settings,
            "notes" => {
                command = CliCommand::Notes(args.next());
            }
            "calendar" => {
                command = CliCommand::Calendar(args.next());
            }
            "quit" => command = CliCommand::Quit,
            "-h" | "--help" => {
                println!(
                    "usage: flash-linux [--data-dir <path>] [--monitor <connector>] [--screenshot <file.png> --monitor <connector> [--backdrop <image>] [--query <text>] [--appearance <dark|light>] [--work-area <WxH>] [--canvas <WxH>] | toggle | settings | quit]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if let Some(kind) = float_host {
        let Some(mon) = monitor.clone() else {
            return Err("--float-host requires --monitor <connector>".to_owned());
        };
        command = CliCommand::FloatHost {
            monitor: mon,
            kind,
            dark: dark_explicit,
        };
    } else if calendar_host {
        let Some(mon) = monitor.clone() else {
            return Err("--calendar-host requires --monitor <connector>".to_owned());
        };
        command = CliCommand::CalendarHost {
            monitor: mon,
            view: calendar_view,
            inspector: calendar_inspector,
            sample: calendar_sample,
            dark: dark_explicit,
        };
    } else if notes_host {
        let Some(mon) = monitor.clone() else {
            return Err("--notes-host requires --monitor <connector>".to_owned());
        };
        command = CliCommand::NotesHost {
            monitor: mon,
            tab: notes_tab,
            sample: notes_sample,
            dark: dark_explicit,
        };
    } else if settings_host {
        let Some(mon) = monitor.clone() else {
            return Err("--settings-host requires --monitor <connector>".to_owned());
        };
        command = CliCommand::SettingsHost {
            monitor: mon,
            page: settings_page,
            dark: dark_explicit,
            accent: accent_override,
            size: settings_size,
        };
    } else if let Some(scene) = preview_scene {
        if monitor.is_none() {
            return Err("--preview requires --monitor <connector>".to_owned());
        }
        command = CliCommand::Preview { scene, dark };
    } else if let Some(output) = screenshot_out {
        // The picture needs a mapped window for a moment. Without a named monitor it would open on
        // the focused one and take the keyboard from whoever is working there.
        if monitor.is_none() {
            return Err("--screenshot requires --monitor <connector>".to_owned());
        }
        command = CliCommand::Screenshot(ScreenshotOptions {
            output,
            backdrop,
            query,
            dark,
            monitor: monitor.clone(),
            sim_work_width: sim_size.map(|s| s.0),
            sim_work_height: sim_size.map(|s| s.1),
            canvas_width: canvas_size.map(|s| s.0),
            canvas_height: canvas_size.map(|s| s.1),
        });
    }

    Ok(CliArgs {
        data_dir,
        monitor,
        background,
        command,
    })
}
