//! The reference page, `design/TOKENS.md`.

use std::fmt::Write as _;

use super::super::checks::pair_ratio;
use super::super::{GENERATED_HEADER, Tokens, Val, is_brand};
use super::naming::number;

pub fn reference(tokens: &Tokens) -> String {
    let mut out = format!("<!-- {GENERATED_HEADER} -->\n\n# Design tokens\n\n");
    out.push_str("Every value both apps use. Edit `design/tokens/*.tokens.json` and run `just tokens`; `just check` fails if this page or the generated code is out of date.\n\n");
    out.push_str("## Colour roles\n\n| Role | Light | Dark | Rule |\n|---|---|---|---|\n");
    for path in tokens.themes["dark"].keys() {
        let cell = |theme: &str| {
            let Some(Val::Color(c)) = tokens.themes[theme].get(path) else {
                return String::new();
            };
            match tokens.alias_of.get(&(theme.to_owned(), path.clone())) {
                Some(alias) => format!("`#{c:06X}` ({alias})"),
                None => format!("`#{c:06X}`"),
            }
        };
        let rule = tokens.description("", path).unwrap_or_default();
        let _ = writeln!(
            out,
            "| `{path}` | {} | {} | {rule} |",
            cell("light"),
            cell("dark")
        );
    }
    out.push_str("\n## Contrast\n\nWCAG 2 contrast ratio of every checked text/background pair. The build fails below the minimum.\n\n| Text | Background | Min | Light | Dark |\n|---|---|---|---|---|\n");
    for pair in &tokens.contrast {
        let ratio = |theme: &str| {
            if pair.only_theme.as_deref().is_some_and(|t| t != theme) {
                return "—".to_owned();
            }
            pair_ratio(tokens, theme, pair).map_or_else(|_| String::new(), |r| format!("{r:.2}"))
        };
        let _ = writeln!(
            out,
            "| `{}` | `{}` | {} | {} | {} |",
            pair.fg,
            pair.bg,
            number(pair.min),
            ratio("light"),
            ratio("dark")
        );
    }
    out.push_str("\n## Brand (themes alias these; apps never read them directly)\n\n| Token | Value | Rule |\n|---|---|---|\n");
    for (path, val) in tokens.common.iter().filter(|(p, _)| is_brand(p)) {
        let rule = tokens.description("", path).unwrap_or_default();
        let _ = writeln!(out, "| `{path}` | {} | {rule} |", show(val));
    }
    out.push_str(
        "\n## Sizes (pt on the Mac, epx on Windows)\n\n| Token | Value | Rule |\n|---|---|---|\n",
    );
    for (path, val) in tokens.common.iter().filter(|(p, _)| !is_brand(p)) {
        let rule = tokens.description("", path).unwrap_or_default();
        let _ = writeln!(out, "| `{path}` | {} | {rule} |", show(val));
    }
    out.push_str("\n## Per platform\n\n| Token | Mac | Windows | Rule |\n|---|---|---|---|\n");
    for (path, mac) in &tokens.platforms["mac"] {
        let windows = tokens.platforms["windows"]
            .get(path)
            .map_or_else(String::new, show);
        let rule = ["mac", "windows"]
            .iter()
            .filter_map(|p| {
                tokens
                    .descriptions
                    .get(&format!("{p}:{path}"))
                    .map(|d| format!("{p}: {d}"))
            })
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(out, "| `{path}` | {} | {windows} | {rule} |", show(mac));
    }
    out
}

fn show(val: &Val) -> String {
    match val {
        Val::Color(c) => format!("`#{c:06X}`"),
        Val::Dimension(n) | Val::Number(n) => number(*n),
        Val::Weight(w) => w.to_string(),
        Val::Family(f) => f.join(", "),
    }
}
