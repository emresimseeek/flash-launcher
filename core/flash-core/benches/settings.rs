//! Parsing a whole config.toml after a hand edit: syntax with spans, kinds, checks, defaults, and warnings for unknown sections.

use std::fmt::Write as _;
use std::hint::black_box;

use criterion::{Criterion, criterion_group};
use flash_core::SettingKind;
use flash_core::plugins::calculator::CALCULATOR_SCHEMA;
use flash_core::plugins::clipboard::CLIPBOARD_SCHEMA;
use flash_core::plugins::files::FILES_SCHEMA;
use flash_core::plugins::snippets::SNIPPETS_SCHEMA;
use flash_core::plugins::text::TEXT_SCHEMA;
use flash_core::plugins::timers::TIMERS_SCHEMA;
use flash_core::settings::{
    COMMANDS_SCHEMA, CORE_SCHEMA, Schema, SettingDescriptor, SyncRule, Value, parse,
};

fn positive(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if n > 0 => Ok(()),
        _ => Err("must be above 0"),
    }
}

const fn desc(key: &'static str, kind: SettingKind, default: &'static str) -> SettingDescriptor {
    SettingDescriptor {
        key,
        kind,
        default,
        doc: "A setting of the bench schema.",
        check: None,
        sync: SyncRule::Never,
    }
}

static BENCH_SCHEMA: Schema = Schema {
    section: "bench",
    settings: &[
        desc("enabled", SettingKind::Bool, "true"),
        SettingDescriptor {
            check: Some(positive),
            ..desc("limit", SettingKind::Integer, "50")
        },
        desc("ratio", SettingKind::Float, "0.25"),
        desc("name", SettingKind::String, "\"flash\""),
        desc("folders", SettingKind::StringList, "[]"),
        desc(
            "skip",
            SettingKind::StringList,
            "[\"node_modules\", \".git\"]",
        ),
        desc("threshold", SettingKind::Integer, "100"),
        desc("scale", SettingKind::Float, "1.0"),
        desc("hotkey", SettingKind::String, "\"alt+space\""),
        desc("compact", SettingKind::Bool, "false"),
    ],
    check: None,
};

/// About 4 KB, as a lived-in file looks: the header and doc comments of the default file, a real
/// value for every kind, trailing comments, the real [files] section, and two sections no schema
/// knows.
fn config_text() -> String {
    let mut text = String::from(
        "# flash settings. Hand edits apply live, a moment after you save.\n\
         # Every key below shows its default; remove the leading \"# \" to change it.\n\n\
         [core]\n# Write debug detail to the log file while flash runs.\ndeveloper_mode = true\n\
         # Learn from what you open to rank results first.\nlearning = false\n\n\
         [calculator]\n# Decimal separator for the calculator: \"auto\" follows the system, or \".\" or \",\".\n\
         decimal_separator = \",\"\n\n\
         [bench]\n",
    );
    let values = [
        "enabled = false",
        "limit = 25 # fewer rows",
        "ratio = 0.75",
        "name = \"my launcher with a fairly long name\"",
        "threshold = 200",
        "scale = 2",
        "hotkey = \"cmd+shift+space\"",
        "compact = true",
        "skip = [\"node_modules\", \".git\", \"target\", \"bin\", \"obj\", \".cache\"]",
    ];
    for value in values {
        let _ = writeln!(
            text,
            "# A setting of the bench schema, with its doc line.\n{value}"
        );
    }
    text.push_str("folders = [\n");
    for i in 0..24 {
        let _ = writeln!(
            text,
            "    \"/Users/someone/Documents/projects/folder-number-{i}\","
        );
    }
    text.push_str(
        "]\n\n# A plugin from a newer flash.\n[windows]\nthreshold = 100\nmode = \"auto\"\n\n",
    );
    text.push_str("[notes]\nhistory = 1000\nignore = [\"com.agilebits.onepassword7\"]\n\n");
    text.push_str(
        "[clipboard]\n# Apps whose copies never enter clipboard history, by bundle id or AUMID.\n\
         ignored_apps = [\"com.agilebits.onepassword7\", \"com.apple.keychainaccess\"]\n\n",
    );
    // The real [files] section with the doc lines the default file writes; roots are absolute paths
    // in the OS's own spelling (escaped for TOML on Windows), or the section would not parse.
    text.push_str("[files]\n");
    for setting in FILES_SCHEMA.settings {
        let value = match setting.key {
            "roots" if cfg!(windows) => {
                r#"["C:\\Users\\someone\\Documents", "D:\\Work\\Projects"]"#
            }
            "roots" => "[\"/Users/someone/Documents\", \"/Volumes/Work/Projects\"]",
            "skip" => "[\"node_modules\"]",
            "skip_hidden" => "false",
            "exclude" => "[]",
            other => panic!("a new [files] key needs a bench value: {other}"),
        };
        let _ = writeln!(text, "# {}\n{} = {value}", setting.doc, setting.key);
    }
    text.push('\n');
    text.push_str(
        "[snippets]\n# Snippets with at least this many characters are pasted instead of typed; \
         snippets with a line break or tab are always pasted.\npaste_threshold = 150\n# Expand \
         snippet keywords as you type. When off, snippets stay searchable and pasteable from the \
         panel, and Flash does not watch the keyboard.\nexpand = true\n\n\
         [timers]\npomodoro_focus_minutes = 25\npomodoro_short_break_minutes = 5\n\
         pomodoro_long_break_minutes = 15\npomodoro_rounds = 4\nkeep_awake_display = true\n\n",
    );
    text.push_str(
        "[text]\n# When reading the selection directly fails, copy it with Cmd+C and restore the \
         clipboard.\ncopy_fallback = true\n\n",
    );
    while text.len() < 4000 {
        text.push_str("# A padding comment line, so the file has the size of a lived-in config.\n");
    }
    text
}

fn parse_4k(c: &mut Criterion) {
    // The core always parses its own two sections and every built-in plugin's, so the bench does as well.
    let schemas: [&'static Schema; 9] = [
        &CORE_SCHEMA,
        &COMMANDS_SCHEMA,
        &CALCULATOR_SCHEMA,
        &CLIPBOARD_SCHEMA,
        &FILES_SCHEMA,
        &SNIPPETS_SCHEMA,
        &TIMERS_SCHEMA,
        &TEXT_SCHEMA,
        &BENCH_SCHEMA,
    ];
    let text = config_text();
    let (snapshot, warnings) = parse(&text, &schemas).unwrap_or_else(|e| panic!("parse: {e}"));
    assert_eq!(
        warnings.len(),
        2,
        "two unknown sections: [windows] and [notes]"
    );
    assert_eq!(
        snapshot.get("snippets.paste_threshold").as_deref(),
        Some("150")
    );
    assert_eq!(snapshot.get("text.copy_fallback").as_deref(), Some("true"));
    assert!(text.len() >= 4000);
    assert_eq!(snapshot.get("bench.limit").as_deref(), Some("25"));
    assert_eq!(snapshot.get("files.skip_hidden").as_deref(), Some("false"));
    assert_eq!(snapshot.get("core.learning").as_deref(), Some("false"));
    assert_eq!(
        snapshot.get("calculator.decimal_separator").as_deref(),
        Some("\",\"")
    );
    assert!(
        snapshot
            .get("clipboard.ignored_apps")
            .is_some_and(|v| v.contains("onepassword"))
    );
    let mut group = c.benchmark_group("settings");
    group.bench_function("parse_4k", |b| {
        b.iter(|| parse(black_box(&text), &schemas).unwrap_or_else(|e| panic!("parse: {e}")));
    });
    group.finish();
}

criterion_group!(benches, parse_4k);
