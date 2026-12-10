//! Rule identifiers, severities, and findings shared by install, the loader, and the CLI.

use std::cmp::Ordering;
use std::fmt;

/// How severe a finding is: errors block install, warnings never do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Blocks install and causes `flash check` to exit 1.
    Error,
    /// Reported by `flash check` without blocking install.
    Warning,
}

impl Severity {
    /// Lowercase text form used in diagnostic lines and tables.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which checks run a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleScope {
    /// Runs at install and in `flash check`.
    InstallAndCheck,
    /// Runs only in `flash check`.
    CheckOnly,
}

impl RuleScope {
    /// Text form used in generated documentation tables.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            RuleScope::InstallAndCheck => "install, check",
            RuleScope::CheckOnly => "check",
        }
    }
}

/// One entry in the append-only rule table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleDef {
    /// Stable rule identifier; never renamed or reused.
    pub id: &'static str,
    /// Whether the rule is an error or a warning.
    pub severity: Severity,
    /// Where the rule runs.
    pub scope: RuleScope,
    /// One-line description of when the rule fires.
    pub when: &'static str,
}

/// The append-only table of check rules.
pub const RULES: &[RuleDef] = &[
    RuleDef {
        id: "folder/empty",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "neither plugin.json nor a script command is found",
    },
    RuleDef {
        id: "folder/link-outside",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a link resolves outside the folder",
    },
    RuleDef {
        id: "folder/link-dangling",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a link resolves nowhere",
    },
    RuleDef {
        id: "folder/too-large",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "over 20 000 files or 256 MiB",
    },
    RuleDef {
        id: "manifest/size",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "plugin.json over 64 KiB",
    },
    RuleDef {
        id: "manifest/json",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "plugin.json is not valid JSON",
    },
    RuleDef {
        id: "manifest/field",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a manifest field breaks a rule, has the wrong type, or a required field is missing",
    },
    RuleDef {
        id: "manifest/api",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "api is newer than this Flash",
    },
    RuleDef {
        id: "manifest/path",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "icon, main, or this OS's exec is missing or resolves outside the folder",
    },
    RuleDef {
        id: "manifest/unknown-field",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "a top-level manifest field Flash ignores",
    },
    RuleDef {
        id: "script/header",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a script header key is missing, duplicated, or has a bad value",
    },
    RuleDef {
        id: "script/argument-without-keyword",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "@flash.argument without @flash.keyword",
    },
    RuleDef {
        id: "script/name",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a script file name outside [A-Za-z0-9._-]{1,128} or starting with .",
    },
    RuleDef {
        id: "script/too-many",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "more than 64 script commands in one folder",
    },
    RuleDef {
        id: "script/not-executable",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "unix: a #! script without an execute bit",
    },
    RuleDef {
        id: "script/keyword-duplicate",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a second script command in the folder with a keyword already used",
    },
    RuleDef {
        id: "script/other-os",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "a script command this OS cannot run",
    },
    RuleDef {
        id: "script/unknown-key",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "an @flash. key Flash ignores",
    },
    RuleDef {
        id: "sdk/stale",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "node plugins only: a file in flash/ differs from this Flash's SDK copy",
    },
    RuleDef {
        id: "sdk/imports",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "node plugins only: package.json lacks \"#flash\" or \"#flash/*\"",
    },
    RuleDef {
        id: "ts/missing",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "a .ts or .mts main and no typescript package found",
    },
    RuleDef {
        id: "ts/version",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "a .ts or .mts main and typescript is older than 5.8",
    },
    RuleDef {
        id: "ts/node",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "a .ts or .mts main and no Node.js 24.12 or newer",
    },
    RuleDef {
        id: "ts/TS<code>",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "a TypeScript compiler diagnostic",
    },
    RuleDef {
        id: "box/entry",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "runtime, main or exec in a box package",
    },
    RuleDef {
        id: "box/wasm",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "plugin.wasm missing, not a regular file, a link, over 16 MiB, or not a WebAssembly component",
    },
    RuleDef {
        id: "box/host",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a permissions.network entry breaks the box host syntax",
    },
    RuleDef {
        id: "box/files",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "permissions.files is not empty",
    },
    RuleDef {
        id: "build/jco-missing",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "no @bytecodealliance/jco package found",
    },
    RuleDef {
        id: "build/jco-version",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "jco version does not match the pinned version",
    },
    RuleDef {
        id: "build/import",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "component imports an interface outside the box allowlist",
    },
    RuleDef {
        id: "build/failed",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "componentize or compile check failed",
    },
    RuleDef {
        id: "manifest/api-feature",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a manifest field requires a newer api version than plugin.json declares",
    },
    RuleDef {
        id: "manifest/platforms",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "platforms is empty, has a repeated value, or names an OS other than macos or windows",
    },
    RuleDef {
        id: "manifest/platforms-exec",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "platforms lists an OS for which exec names no program",
    },
    RuleDef {
        id: "manifest/platforms-unused",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "exec names a program for an OS that platforms leaves out",
    },
    RuleDef {
        id: "manifest/other-os",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "the judged OS is not in platforms",
    },
    RuleDef {
        id: "manifest/settings-count",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "more than 32 settings declared in plugin.json",
    },
    RuleDef {
        id: "manifest/secret-default",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a secret setting declares a default value",
    },
    RuleDef {
        id: "manifest/required-default",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "a required setting also declares a default value",
    },
    RuleDef {
        id: "manifest/placeholder",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "a placeholder is set on a toggle or choice setting, exceeds 64 bytes, or contains control characters",
    },
    RuleDef {
        id: "sdk/env-stale",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "node plugins with a .ts or .mts main: flash/env.d.ts differs from what plugin.json generates",
    },
    RuleDef {
        id: "manifest/menu-icon",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "menuBar.icon PNG header names a color type other than greyscale with alpha",
    },
    RuleDef {
        id: "manifest/input-value",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "permissions.input has an unknown or repeated value",
    },
    RuleDef {
        id: "box/exports",
        severity: Severity::Error,
        scope: RuleScope::CheckOnly,
        when: "box package declares menuBar or permissions.input without the required component export",
    },
    RuleDef {
        id: "manifest/oauth-shape",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "oauth block fields break shape, scope, setting reference, or https URL rules",
    },
    RuleDef {
        id: "manifest/oauth-registration",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "oauth registration is unknown, restricted to first-party plugins, or missing required fields",
    },
    RuleDef {
        id: "manifest/oauth-hosts",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "oauth.custom endpoint host is not declared in permissions.network",
    },
    RuleDef {
        id: "oauth/api-host",
        severity: Severity::Warning,
        scope: RuleScope::CheckOnly,
        when: "permissions.network omits an API host used by the declared OAuth registration",
    },
    RuleDef {
        id: "manifest/local-network",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "permissions.localNetwork breaks loopback or lan host:port rules or exceeds 16 entries",
    },
    RuleDef {
        id: "manifest/system-permissions",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "permissions.system lists duplicate or invalid system capability names",
    },
    RuleDef {
        id: "manifest/data-permissions",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "permissions.data lists duplicate or invalid personal-data capability names",
    },
    RuleDef {
        id: "manifest/commands",
        severity: Severity::Error,
        scope: RuleScope::InstallAndCheck,
        when: "commands[] breaks id, title, argument, interval, or mode rules",
    },
];

/// One diagnostic produced by checking a plugin or script folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Stable rule identifier (for example `manifest/field` or `ts/TS2322`).
    pub rule: String,
    /// Error or warning.
    pub severity: Severity,
    /// Path relative to the checked folder using `/` separators, or empty for the folder itself.
    pub path: String,
    /// 1-based line number, or 0 when unknown.
    pub line: usize,
    /// 1-based column number, or 0 when unknown.
    pub col: usize,
    /// One-line message without absolute paths or file content.
    pub message: String,
}

impl Finding {
    /// Builds an error finding.
    #[must_use]
    pub fn error(
        rule: impl Into<String>,
        path: impl Into<String>,
        line: usize,
        col: usize,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            rule: rule.into(),
            severity: Severity::Error,
            path: path.into(),
            line,
            col,
            message: message.into(),
        }
    }

    /// Builds a warning finding.
    #[must_use]
    pub fn warning(
        rule: impl Into<String>,
        path: impl Into<String>,
        line: usize,
        col: usize,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            rule: rule.into(),
            severity: Severity::Warning,
            path: path.into(),
            line,
            col,
            message: message.into(),
        }
    }

    /// Sorts findings in canonical order: path, line, col, rule, message.
    pub fn sort(findings: &mut [Finding]) {
        findings.sort_by(Finding::cmp_canonical);
    }

    fn cmp_canonical(&self, other: &Finding) -> Ordering {
        self.path
            .cmp(&other.path)
            .then_with(|| self.line.cmp(&other.line))
            .then_with(|| self.col.cmp(&other.col))
            .then_with(|| self.rule.cmp(&other.rule))
            .then_with(|| self.message.cmp(&other.message))
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.path.is_empty() {
            f.write_str(&self.path)?;
            if self.line > 0 {
                write!(f, ":{}:{}", self.line, self.col.max(1))?;
            }
            f.write_str(": ")?;
        }
        write!(f, "{} {}: {}", self.severity, self.rule, self.message)
    }
}
