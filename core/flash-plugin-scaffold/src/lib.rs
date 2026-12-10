//! Shared plugin scaffolding, template table, slug rules, and embedded SDK file copy.
//!
//! Both Create Plugin (`flash-core`) and `flash sdk` (`flash-cli`) write the exact same embedded
//! SDK files from this crate so the two can never drift.
#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use flash_plugin_protocol::manifest::id_ok;
use flash_plugin_protocol::message::API_VERSION;
use thiserror::Error;

/// Exact SDK file set copied into `<plugin>/flash/`.
pub const SDK_FILES: &[(&str, &str)] = &[
    ("index.d.ts", include_str!("../../../sdk/types/index.d.ts")),
    (
        "protocol.d.ts",
        include_str!("../../../sdk/types/protocol.d.ts"),
    ),
    (
        "harness.d.ts",
        include_str!("../../../sdk/types/harness.d.ts"),
    ),
    ("node.d.ts", include_str!("../../../sdk/types/node.d.ts")),
    (
        "helpers.mts",
        include_str!("../../../sdk/types/helpers.mts"),
    ),
    (
        "testing.mts",
        include_str!("../../../sdk/types/testing.mts"),
    ),
];

/// Generic `flash/env.d.ts` written when no manifest is present.
pub const GENERIC_ENV_DTS: &str = include_str!("../../../sdk/types/env.d.ts");

/// Generated `flash/env.d.ts` matching `flash_plugin_check::generate_env_dts` for a plugin with no settings.
const EMPTY_SETTINGS_ENV_DTS: &str = "// Written by `flash sdk` from plugin.json. Do not edit; run `flash sdk` again after changing settings.\nexport interface PluginSettings {}\n";

const TSCONFIG_JSON: &str = r#"{
  "compilerOptions": {
    "noEmit": true,
    "strict": true,
    "target": "esnext",
    "lib": ["esnext", "dom"],
    "module": "nodenext",
    "moduleResolution": "nodenext",
    "erasableSyntaxOnly": true,
    "verbatimModuleSyntax": true,
    "allowImportingTsExtensions": true,
    "types": []
  },
  "include": ["main.ts", "flash/*.d.ts", "test/**/*.mts"]
}
"#;

const GITIGNORE: &str = "node_modules/\ndist/\n";

/// Maximum slug length (matches the manifest id name part).
pub const MAX_SLUG_BYTES: usize = 32;
/// Maximum generated keyword length (matches manifest keyword rule).
pub const MAX_KEYWORD_BYTES: usize = 16;

/// One built-in plugin template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateSpec {
    /// Stable identifier (for example `"list"`, `"search"`).
    pub id: &'static str,
    /// Display name shown in the Create Plugin scope.
    pub name: &'static str,
    /// One-line subtitle describing what the template demonstrates.
    pub description: &'static str,
    /// True when this template declares `permissions.input`.
    pub declares_input: bool,
    /// Embedded `plugin.json.tmpl` content.
    pub plugin_json: &'static str,
    /// Embedded `main.ts` content.
    pub main_ts: &'static str,
    /// Embedded `test/main.test.mts` content.
    pub test_mts: &'static str,
}

/// Built-in plugin templates in display order.
pub const TEMPLATES: &[TemplateSpec] = &[
    TemplateSpec {
        id: "list",
        name: "List",
        description: "A list of rows with actions",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/list/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/list/main.ts"),
        test_mts: include_str!("../../../sdk/templates/list/test/main.test.mts"),
    },
    TemplateSpec {
        id: "search",
        name: "Search with network",
        description: "Typeahead search with fetchJson and error handling",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/search/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/search/main.ts"),
        test_mts: include_str!("../../../sdk/templates/search/test/main.test.mts"),
    },
    TemplateSpec {
        id: "detail",
        name: "Detail",
        description: "A list whose rows open a detail view",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/detail/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/detail/main.ts"),
        test_mts: include_str!("../../../sdk/templates/detail/test/main.test.mts"),
    },
    TemplateSpec {
        id: "form",
        name: "Form",
        description: "A form with multi-line text and a submit action",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/form/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/form/main.ts"),
        test_mts: include_str!("../../../sdk/templates/form/test/main.test.mts"),
    },
    TemplateSpec {
        id: "grid",
        name: "Grid",
        description: "A grid of items",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/grid/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/grid/main.ts"),
        test_mts: include_str!("../../../sdk/templates/grid/test/main.test.mts"),
    },
    TemplateSpec {
        id: "menu-bar",
        name: "Menu Bar Item",
        description: "A menu-bar item with a section, action, and refresh interval",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/menu-bar/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/menu-bar/main.ts"),
        test_mts: include_str!("../../../sdk/templates/menu-bar/test/main.test.mts"),
    },
    TemplateSpec {
        id: "selected-text",
        name: "Selected Text",
        description: "Reads the selected text and offers Copy and Paste results",
        declares_input: true,
        plugin_json: include_str!("../../../sdk/templates/selected-text/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/selected-text/main.ts"),
        test_mts: include_str!("../../../sdk/templates/selected-text/test/main.test.mts"),
    },
    TemplateSpec {
        id: "oauth",
        name: "OAuth API",
        description: "Authenticated API requests using Flash OAuth and ctx.auth.token()",
        declares_input: false,
        plugin_json: include_str!("../../../sdk/templates/oauth/plugin.json.tmpl"),
        main_ts: include_str!("../../../sdk/templates/oauth/main.ts"),
        test_mts: include_str!("../../../sdk/templates/oauth/test/main.test.mts"),
    },
];

/// Looks up a template by its stable id.
#[must_use]
pub fn find_template(id: &str) -> Option<&'static TemplateSpec> {
    TEMPLATES.iter().find(|t| t.id == id)
}

/// Converts a display name into a lowercase `[a-z0-9-]` slug up to 32 bytes.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let cut = if trimmed.len() > MAX_SLUG_BYTES {
        &trimmed[..MAX_SLUG_BYTES]
    } else {
        trimmed
    };
    cut.trim_end_matches('-').to_owned()
}

/// Derives the default keyword from a slug (at most 16 bytes, no trailing `-`).
#[must_use]
pub fn default_keyword(slug: &str) -> String {
    let cut = if slug.len() > MAX_KEYWORD_BYTES {
        &slug[..MAX_KEYWORD_BYTES]
    } else {
        slug
    };
    cut.trim_end_matches('-').to_owned()
}

/// Parameters for scaffolding a new plugin folder.
#[derive(Debug, Clone)]
pub struct ScaffoldRequest<'a> {
    /// Template id from [`TEMPLATES`].
    pub template_id: &'a str,
    /// User-entered plugin name (trimmed, 1-64 bytes).
    pub name: &'a str,
    /// Author id part (lowercase `[a-z0-9-]`, 1-32 bytes).
    pub author: &'a str,
    /// Optional keyword to include in `plugin.json`; `None` omits the keyword field.
    pub keyword: Option<&'a str>,
    /// Parent directory where `<slug>/` will be created.
    pub parent_dir: &'a Path,
}

/// Result of scaffolding a plugin folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldOutput {
    /// Final created plugin folder path (`<parent_dir>/<slug>`).
    pub folder: PathBuf,
    /// Generated plugin id (`<author>/<slug>`).
    pub id: String,
    /// Generated slug.
    pub slug: String,
    /// Keyword written to `plugin.json`, if any.
    pub keyword: Option<String>,
    /// True if the template declares `permissions.input`.
    pub declares_input: bool,
}

/// Failure while validating or writing a scaffolded plugin.
#[derive(Debug, Error)]
pub enum ScaffoldError {
    /// Unknown template id.
    #[error("unknown plugin template")]
    UnknownTemplate,
    /// Name is empty, over 64 bytes, or contains control characters.
    #[error("Type a name for the plugin first.")]
    InvalidName,
    /// Name produces an empty slug (no ASCII letters or digits).
    #[error("Use letters or digits in the name.")]
    EmptySlug,
    /// Author or resulting plugin id breaks the manifest id rule.
    #[error("Author must use lowercase letters, digits, or - (1-32 characters).")]
    InvalidAuthor,
    /// Target folder already exists on disk.
    #[error("A folder named {0} already exists.")]
    FolderExists(String),
    /// Filesystem write or rename failed.
    #[error("could not write plugin folder: {0}")]
    Io(#[from] io::Error),
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Writes the six SDK files plus `env.d.ts` into `<folder>/flash/`.
pub fn write_sdk_files(folder: &Path, env_dts: Option<&str>) -> io::Result<()> {
    let dir = folder.join("flash");
    fs::create_dir_all(&dir)?;
    for (name, content) in SDK_FILES {
        fs::write(dir.join(name), content)?;
    }
    fs::write(dir.join("env.d.ts"), env_dts.unwrap_or(GENERIC_ENV_DTS))?;
    Ok(())
}

/// Scaffolds a new plugin folder atomically: writes into a temporary sibling directory inside
/// `parent_dir` and renames it into `<parent_dir>/<slug>` as the final step.
pub fn scaffold_plugin(req: &ScaffoldRequest<'_>) -> Result<ScaffoldOutput, ScaffoldError> {
    let spec = find_template(req.template_id).ok_or(ScaffoldError::UnknownTemplate)?;
    let name = req.name.trim();
    if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
        return Err(ScaffoldError::InvalidName);
    }
    let slug_str = slug(name);
    if slug_str.is_empty() {
        return Err(ScaffoldError::EmptySlug);
    }
    let id = format!("{}/{slug_str}", req.author);
    if !id_ok(&id) {
        return Err(ScaffoldError::InvalidAuthor);
    }

    fs::create_dir_all(req.parent_dir)?;
    let dest = req.parent_dir.join(&slug_str);
    if dest.exists() {
        return Err(ScaffoldError::FolderExists(slug_str));
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = req
        .parent_dir
        .join(format!(".flash-scaffold-{}-{seq}", std::process::id()));
    let result = write_template_tree(&tmp, spec, name, &id, req.author, &slug_str, req.keyword);
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(err.into());
    }
    if dest.exists() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(ScaffoldError::FolderExists(slug_str));
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(err.into());
    }

    Ok(ScaffoldOutput {
        folder: dest,
        id,
        slug: slug_str,
        keyword: req.keyword.map(ToOwned::to_owned),
        declares_input: spec.declares_input,
    })
}

fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

fn render_readme(name: &str, slug: &str, id: &str) -> String {
    format!(
        "# {name}\n\n\
         A Flash plugin (`{id}`).\n\n\
         ## Development\n\n\
         - Edit `main.ts` and save: Flash hot-reloads this folder automatically while developer mode is on.\n\
         - Install TypeScript once in the parent folder (`npm i -D --save-exact typescript@7.0.2`) to type-check with `tsc --noEmit`.\n\
         - Run tests with `node --test test/main.test.mts`.\n\
         - Before publishing to the Flash Store, update `id` in `plugin.json` to your store handle (`<handle>/{slug}`).\n"
    )
}

fn render_package_json(slug: &str) -> String {
    format!(
        "{{\n  \"name\": \"flash-plugin-{slug}\",\n  \"version\": \"0.1.0\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"imports\": {{\n    \"#flash\": \"./flash/index.d.ts\",\n    \"#flash/*\": \"./flash/*.mts\"\n  }}\n}}\n"
    )
}

fn write_template_tree(
    dir: &Path,
    spec: &TemplateSpec,
    name: &str,
    id: &str,
    author: &str,
    slug: &str,
    keyword: Option<&str>,
) -> io::Result<()> {
    fs::create_dir_all(dir.join("test"))?;
    let keyword_line = match keyword {
        Some(kw) if !kw.is_empty() => format!("  \"keyword\": \"{}\",\n", json_escape(kw)),
        _ => String::new(),
    };
    let plugin_json = spec
        .plugin_json
        .replace("{{id}}", id)
        .replace("{{name}}", &json_escape(name))
        .replace("{{author}}", &json_escape(author))
        .replace("{{api}}", API_VERSION)
        .replace("{{keyword_line}}", &keyword_line);
    let main_ts = spec.main_ts.replace("{{name}}", &json_escape(name));
    fs::write(dir.join("plugin.json"), plugin_json)?;
    fs::write(dir.join("main.ts"), main_ts)?;
    fs::write(dir.join("package.json"), render_package_json(slug))?;
    fs::write(dir.join("tsconfig.json"), TSCONFIG_JSON)?;
    fs::write(dir.join("test/main.test.mts"), spec.test_mts)?;
    fs::write(dir.join("README.md"), render_readme(name, slug, id))?;
    fs::write(dir.join(".gitignore"), GITIGNORE)?;
    write_sdk_files(dir, Some(EMPTY_SETTINGS_ENV_DTS))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_plugin_protocol::manifest::Manifest;
    use flash_testkit::Scratch;

    #[test]
    fn slug_follows_the_script_rule() {
        assert_eq!(slug("GitHub Search"), "github-search");
        assert_eq!(slug("  My   Plugin!!  "), "my-plugin");
        assert_eq!(slug("Çağrı İstanbul"), "a-r-stanbul");
        assert_eq!(slug("a".repeat(50).as_str()).len(), MAX_SLUG_BYTES);
        assert_eq!(slug("!!!"), "");
    }

    #[test]
    fn an_empty_slug_is_refused() {
        let scratch = Scratch::new("scaffold", "empty-slug");
        let err = scaffold_plugin(&ScaffoldRequest {
            template_id: "list",
            name: "!!!",
            author: "local",
            keyword: None,
            parent_dir: scratch.path(),
        })
        .unwrap_err();
        assert!(matches!(err, ScaffoldError::EmptySlug));
    }

    #[test]
    fn an_existing_folder_is_refused() {
        let scratch = Scratch::new("scaffold", "exists");
        fs::create_dir_all(scratch.path().join("my-plugin")).unwrap();
        let err = scaffold_plugin(&ScaffoldRequest {
            template_id: "list",
            name: "My Plugin",
            author: "local",
            keyword: Some("my-plugin"),
            parent_dir: scratch.path(),
        })
        .unwrap_err();
        assert!(matches!(err, ScaffoldError::FolderExists(ref s) if s == "my-plugin"));
    }

    #[test]
    fn every_template_writes_exactly_its_files() {
        let scratch = Scratch::new("scaffold", "all");
        let expected_rel = [
            ".gitignore",
            "README.md",
            "flash/env.d.ts",
            "flash/harness.d.ts",
            "flash/helpers.mts",
            "flash/index.d.ts",
            "flash/node.d.ts",
            "flash/protocol.d.ts",
            "flash/testing.mts",
            "main.ts",
            "package.json",
            "plugin.json",
            "test/main.test.mts",
            "tsconfig.json",
        ];
        for spec in TEMPLATES {
            let parent = scratch.path().join(spec.id);
            let out = scaffold_plugin(&ScaffoldRequest {
                template_id: spec.id,
                name: "Demo Plugin",
                author: "you",
                keyword: Some("demo"),
                parent_dir: &parent,
            })
            .unwrap();
            assert_eq!(out.id, "you/demo-plugin");
            let mut found = Vec::new();
            collect_files(&out.folder, &out.folder, &mut found);
            found.sort();
            assert_eq!(found, expected_rel, "template {}", spec.id);
            let manifest: Manifest =
                serde_json::from_str(&fs::read_to_string(out.folder.join("plugin.json")).unwrap())
                    .unwrap();
            assert_eq!(manifest.check(), Ok(()), "template {}", spec.id);
            assert_eq!(manifest.api, API_VERSION);
            assert_eq!(manifest.id, "you/demo-plugin");
            assert_eq!(manifest.keyword.as_deref(), Some("demo"));
        }
    }

    fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                collect_files(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }
}
