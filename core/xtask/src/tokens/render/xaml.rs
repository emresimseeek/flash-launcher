//! The XAML resource dictionary the Windows app merges.

use std::fmt::Write as _;

use super::super::parse::weight_name;
use super::super::{GENERATED_HEADER, Tokens, Val};
use super::lookup;
use super::naming::{argb, number, xaml_key};

pub fn xaml(tokens: &Tokens) -> String {
    let mut out = format!("<!-- {GENERATED_HEADER} -->\n");
    out.push_str("<ResourceDictionary\n    xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"\n    xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\">\n");
    out.push_str("    <ResourceDictionary.ThemeDictionaries>\n");
    for (key, theme) in [("Light", "light"), ("Dark", "dark")] {
        let _ = writeln!(out, "        <ResourceDictionary x:Key=\"{key}\">");
        for (path, val) in &tokens.themes[theme] {
            if let Val::Color(c) = val {
                let k = xaml_key(path);
                let _ = writeln!(
                    out,
                    "            <Color x:Key=\"Flash{k}Color\">{}</Color>",
                    argb(*c)
                );
                let _ = writeln!(
                    out,
                    "            <SolidColorBrush x:Key=\"Flash{k}Brush\" Color=\"{{StaticResource Flash{k}Color}}\" />"
                );
            }
        }
        out.push_str("        </ResourceDictionary>\n");
    }
    // The user's contrast theme wins: every role points at a system colour.
    out.push_str("        <ResourceDictionary x:Key=\"HighContrast\">\n");
    for (path, system) in &tokens.high_contrast {
        let k = xaml_key(path);
        let _ = writeln!(
            out,
            "            <StaticResource x:Key=\"Flash{k}Color\" ResourceKey=\"{system}\" />"
        );
        let _ = writeln!(
            out,
            "            <SolidColorBrush x:Key=\"Flash{k}Brush\" Color=\"{{ThemeResource {system}}}\" />"
        );
    }
    out.push_str("        </ResourceDictionary>\n    </ResourceDictionary.ThemeDictionaries>\n");
    for path in tokens.app_paths("windows") {
        let k = xaml_key(path);
        let val = lookup(tokens, "windows", path);
        match val {
            Val::Dimension(n) if path.starts_with("radius.") => {
                let _ = writeln!(
                    out,
                    "    <CornerRadius x:Key=\"Flash{k}\">{}</CornerRadius>",
                    number(*n)
                );
            }
            Val::Dimension(n) | Val::Number(n) => {
                let _ = writeln!(
                    out,
                    "    <x:Double x:Key=\"Flash{k}\">{}</x:Double>",
                    number(*n)
                );
            }
            Val::Family(f) => {
                let _ = writeln!(
                    out,
                    "    <FontFamily x:Key=\"Flash{k}\">{}</FontFamily>",
                    f.join(", ")
                );
            }
            Val::Weight(w) => {
                let name = weight_name(*w).unwrap_or("Normal");
                let _ = writeln!(
                    out,
                    "    <FontWeight x:Key=\"Flash{k}\">{name}</FontWeight>"
                );
            }
            // Colours outside the themes are refused when the tokens load.
            Val::Color(_) => {}
        }
    }
    out.push_str("</ResourceDictionary>\n");
    out
}
