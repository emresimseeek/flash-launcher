//! `flash run`: run a plugin query, action, or menu handler directly from the terminal.

use std::path::{Path, PathBuf};

use flash_plugin_protocol::harness::{HarnessReply, HarnessRequest};
use flash_plugin_protocol::menu::MenuReason;
use flash_plugin_protocol::message::Os;
use flash_plugin_protocol::row::{Action, FollowUp};
use serde_json::{Map, Value};

use crate::harness_auth::HarnessOptions;
use crate::harness_cmd::Session;

const USAGE: &str = "\
usage: flash run [folder] [query] [--action <row>:<idx>] [--menu [open|interval|enable|action|reload|retry]]
                 [--box] [--os macos|windows] [--net-fixture <file>] [--setting <k>=<v>]...
                 [--token <t>] [--json]";

struct RunArgs {
    folder: PathBuf,
    query: String,
    action: Option<(String, usize)>,
    menu: Option<MenuReason>,
    is_box: bool,
    target_os: Option<Os>,
    net_fixture: Option<PathBuf>,
    settings: Map<String, Value>,
    token: Option<String>,
    json: bool,
}

/// Parses arguments and runs `flash run`.
pub fn run_run_args(rest: &[String]) -> i32 {
    let parsed = match parse_args(rest) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return 0;
        }
        Err(msg) => {
            eprintln!("flash run: {msg}");
            eprintln!("{USAGE}");
            return 2;
        }
    };
    execute_run(&parsed)
}

fn parse_args(rest: &[String]) -> Result<Option<RunArgs>, String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut action: Option<(String, usize)> = None;
    let mut menu: Option<MenuReason> = None;
    let mut is_box = false;
    let mut target_os: Option<Os> = None;
    let mut net_fixture: Option<PathBuf> = None;
    let mut settings = Map::new();
    let mut token: Option<String> = None;
    let mut json = false;

    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "--help" | "-h" => return Ok(None),
            "--box" => {
                is_box = true;
                idx += 1;
            }
            "--json" => {
                json = true;
                idx += 1;
            }
            "--action" => {
                let val = rest.get(idx + 1).ok_or("--action requires <row>:<idx>")?;
                action = Some(parse_action_spec(val)?);
                idx += 2;
            }
            "--menu" => {
                if let Some(next) = rest.get(idx + 1)
                    && let Some(reason) = parse_menu_reason(next)
                {
                    menu = Some(reason);
                    idx += 2;
                } else {
                    menu = Some(MenuReason::Open);
                    idx += 1;
                }
            }
            "--os" => {
                let val = rest
                    .get(idx + 1)
                    .and_then(|s| Os::parse(s))
                    .ok_or("--os requires macos or windows")?;
                target_os = Some(val);
                idx += 2;
            }
            "--net-fixture" => {
                let val = rest.get(idx + 1).ok_or("--net-fixture requires a path")?;
                net_fixture = Some(PathBuf::from(val));
                idx += 2;
            }
            "--setting" => {
                let val = rest.get(idx + 1).ok_or("--setting requires key=value")?;
                let (k, v) = parse_setting_pair(val)?;
                settings.insert(k, v);
                idx += 2;
            }
            "--token" => {
                let val = rest.get(idx + 1).ok_or("--token requires a value")?;
                token = Some(val.clone());
                idx += 2;
            }
            other if !other.starts_with('-') => {
                positionals.push(other.to_owned());
                idx += 1;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }

    let (folder, query) = resolve_folder_and_query(&positionals)?;
    Ok(Some(RunArgs {
        folder,
        query,
        action,
        menu,
        is_box,
        target_os,
        net_fixture,
        settings,
        token,
        json,
    }))
}

fn resolve_folder_and_query(positionals: &[String]) -> Result<(PathBuf, String), String> {
    match positionals {
        [] => Ok((PathBuf::from("."), String::new())),
        [one] => {
            if Path::new(one).is_dir() && Path::new(one).join("plugin.json").is_file() {
                Ok((PathBuf::from(one), String::new()))
            } else if Path::new("plugin.json").is_file() {
                Ok((PathBuf::from("."), one.clone()))
            } else {
                Ok((PathBuf::from(one), String::new()))
            }
        }
        [first, second] => Ok((PathBuf::from(first), second.clone())),
        _ => Err("too many positional arguments".to_owned()),
    }
}

fn parse_action_spec(raw: &str) -> Result<(String, usize), String> {
    let Some((row, idx_str)) = raw.rsplit_once(':') else {
        return Err(format!(
            "invalid --action \"{raw}\" (expected <row-id-or-index>:<action-index>)"
        ));
    };
    let action_index = idx_str
        .parse::<usize>()
        .map_err(|_| format!("invalid action index in \"{raw}\""))?;
    Ok((row.to_owned(), action_index))
}

fn parse_menu_reason(raw: &str) -> Option<MenuReason> {
    match raw {
        "open" => Some(MenuReason::Open),
        "interval" => Some(MenuReason::Interval),
        "enable" => Some(MenuReason::Enable),
        "action" => Some(MenuReason::Action),
        "reload" => Some(MenuReason::Reload),
        "retry" => Some(MenuReason::Retry),
        _ => None,
    }
}

fn parse_setting_pair(raw: &str) -> Result<(String, Value), String> {
    let Some((key, val)) = raw.split_once('=') else {
        return Err(format!("invalid --setting \"{raw}\" (expected key=value)"));
    };
    let parsed =
        serde_json::from_str::<Value>(val).unwrap_or_else(|_| Value::String(val.to_owned()));
    Ok((key.to_owned(), parsed))
}

fn execute_run(args: &RunArgs) -> i32 {
    let options = HarnessOptions {
        is_box: args.is_box,
        token: args.token.clone(),
        token_on_refresh: None,
        net_fixture: args.net_fixture.as_deref(),
        target_os: args.target_os,
    };
    let mut session = match Session::open(&args.folder, options) {
        Ok(session) => session,
        Err(msg) => {
            eprintln!("flash run: {msg}");
            return 2;
        }
    };

    if !args.settings.is_empty()
        && let HarnessReply::Settings(reply) = session.handle(HarnessRequest::Settings {
            n: 1,
            values: args.settings.clone(),
        })
        && let Some(err) = reply.failed
    {
        eprintln!("flash run: setting error: {err}");
        session.stop();
        return 2;
    }

    let code = if let Some(reason) = args.menu {
        run_menu(&mut session, reason, args.json)
    } else {
        run_query_and_action(&mut session, args)
    };
    session.stop();
    code
}

fn run_menu(session: &mut Session, reason: MenuReason, as_json: bool) -> i32 {
    let reply = session.handle(HarnessRequest::Menu { n: 2, reason });
    if as_json {
        if let Ok(text) = serde_json::to_string_pretty(&reply) {
            println!("{text}");
        }
        return i32::from(matches!(
            reply,
            HarnessReply::Menu(ref m) if m.failed == Some(true)
        ));
    }
    match reply {
        HarnessReply::Menu(m) => {
            if m.failed == Some(true) {
                eprintln!("flash run: menu handler failed");
                return 1;
            }
            if let Some(menu) = m.menu {
                println!(
                    "plugin: {}  menu hidden={}  items={}",
                    session.plugin_id(),
                    menu.hidden,
                    menu.items.items.len()
                );
                if let Some(title) = menu.title {
                    println!("  title: {title}");
                }
                if let Some(tooltip) = menu.tooltip {
                    println!("  tooltip: {tooltip}");
                }
            }
            0
        }
        HarnessReply::Error(e) => {
            eprintln!("flash run: {}", e.error);
            1
        }
        _ => 1,
    }
}

fn run_query_and_action(session: &mut Session, args: &RunArgs) -> i32 {
    let query_reply = session.handle(HarnessRequest::Query {
        n: 2,
        text: args.query.clone(),
    });
    let (failed, ms) = match &query_reply {
        HarnessReply::Query(q) => (q.failed.is_some(), q.ms),
        HarnessReply::Error(e) => {
            eprintln!("flash run: {}", e.error);
            return 1;
        }
        _ => return 1,
    };

    let action_reply = if let Some((ref row_ref, action_index)) = args.action {
        let Some(row_id) = resolve_row_id(session, row_ref) else {
            eprintln!("flash run: no row matching \"{row_ref}\"");
            return 1;
        };
        Some(session.handle(HarnessRequest::Run {
            n: 3,
            row: row_id,
            action: action_index,
        }))
    } else {
        None
    };

    if args.json {
        let payload = if let Some(ref act) = action_reply {
            serde_json::json!({ "query": query_reply, "action": act })
        } else {
            serde_json::json!(query_reply)
        };
        if let Ok(text) = serde_json::to_string_pretty(&payload) {
            println!("{text}");
        }
        let act_failed = matches!(
            action_reply,
            Some(
                HarnessReply::Error(_)
                    | HarnessReply::Run(flash_plugin_protocol::harness::HarnessRunReply {
                        failed: Some(true),
                        ..
                    })
            )
        );
        return i32::from(failed || act_failed);
    }

    print_human_rows(session, ms);

    if let Some(act_reply) = action_reply {
        match act_reply {
            HarnessReply::Run(r) => {
                println!(
                    "action: refresh={} failed={} then={}",
                    r.refresh,
                    r.failed.unwrap_or(false),
                    r.then
                        .as_ref()
                        .map_or("none".to_owned(), describe_follow_up)
                );
                return i32::from(failed || r.failed == Some(true));
            }
            HarnessReply::Error(e) => {
                eprintln!("flash run: action error: {}", e.error);
                return 1;
            }
            _ => return 1,
        }
    }

    i32::from(failed)
}

fn print_human_rows(session: &Session, ms: u64) {
    println!(
        "plugin: {}  rows={}  elapsed={}ms",
        session.plugin_id(),
        session.last_rows().len(),
        ms
    );
    for (idx, row) in session.last_rows().iter().enumerate() {
        print!("  [{idx}] {} — {}", row.id, row.title);
        if let Some(sub) = &row.subtitle
            && !sub.is_empty()
        {
            print!(" ({sub})");
        }
        if let Some(acc) = &row.accessory
            && !acc.is_empty()
        {
            print!(" [{acc}]");
        }
        println!();
        for (a_idx, act) in row.actions.iter().enumerate() {
            println!("      action[{a_idx}]: {}", describe_action(act));
        }
    }
}

fn resolve_row_id(session: &Session, row_ref: &str) -> Option<String> {
    if session.last_rows().iter().any(|r| r.id == row_ref) {
        return Some(row_ref.to_owned());
    }
    let idx = row_ref.parse::<usize>().ok()?;
    session.last_rows().get(idx).map(|r| r.id.clone())
}

fn describe_action(action: &Action) -> String {
    match action {
        Action::CopyText { title, .. } => format!("copyText \"{title}\""),
        Action::PasteText { title, .. } => format!("pasteText \"{title}\""),
        Action::OpenUrl { title, url, .. } => format!("openUrl \"{title}\" -> {url}"),
        Action::OpenFile { title, path, .. } => format!("openFile \"{title}\" -> {path}"),
        Action::RevealFile { title, path, .. } => format!("revealFile \"{title}\" -> {path}"),
        Action::SetQuery { title, text, .. } => format!("setQuery \"{title}\" -> \"{text}\""),
        Action::OpenSettings { title, .. } => format!("openSettings \"{title}\""),
        Action::Run { title, id, .. } => format!("run \"{title}\" ({id})"),
        Action::CopyImage { title, .. } => format!("copyImage \"{title}\""),
        Action::CopyFile { title, .. } => format!("copyFile \"{title}\""),
        Action::SaveFile { title, .. } => format!("saveFile \"{title}\""),
        Action::Push { title, .. } => format!("push \"{title}\""),
    }
}

fn describe_follow_up(follow: &FollowUp) -> String {
    match follow {
        FollowUp::CopyText { .. } => "copyText".to_owned(),
        FollowUp::PasteText { .. } => "pasteText".to_owned(),
        FollowUp::OpenUrl { url, .. } => format!("openUrl({url})"),
        FollowUp::OpenFile { path } => format!("openFile({path})"),
        FollowUp::RevealFile { path } => format!("revealFile({path})"),
        FollowUp::SetQuery { text } => format!("setQuery({text})"),
        FollowUp::OpenSettings => "openSettings".to_owned(),
        FollowUp::CopyImage { .. } => "copyImage".to_owned(),
        FollowUp::CopyFile { .. } => "copyFile".to_owned(),
        FollowUp::Push { .. } => "push".to_owned(),
        FollowUp::Replace { .. } => "replace".to_owned(),
        FollowUp::Pop => "pop".to_owned(),
        FollowUp::PopToRoot => "popToRoot".to_owned(),
        FollowUp::Close => "close".to_owned(),
    }
}
