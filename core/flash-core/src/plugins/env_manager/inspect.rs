//! `PATH` auditing (missing/duplicate detection + clean deduplication) and strict env secret masking.

use std::collections::HashSet;
use std::path::Path;

/// Placeholder displayed for sensitive environment variable values.
pub(crate) const MASKED_VALUE: &str = "•••••• (masked)";

const MAX_DISPLAY_CHARS: usize = 96;

/// Short secret words that also begin innocent words (`PATH`, `KEYBOARD`, `AUTHOR`, `SIGNAL`),
/// so they count only at the end of a name token (`GITHUB_PAT`, `SSHPASS`, `MASTERKEY`), after
/// any trailing digits (`API_KEY2`, `DB_PASS1`), a glued encoding word (`API_KEYB64`) or one
/// plural `S` (`GITHUB_PATS`).
const SECRET_TOKEN_ENDS: [&str; 12] = [
    "KEY", "KEYS", "PAT", "PWD", "PASS", "AUTH", "CRED", "CREDS", "CERT", "CERTS", "SIGN", "DSN",
];

/// Secret words specific enough to count anywhere inside a token
/// (`PGPASSWORD`, `APITOKEN`, `APPLE_CERTIFICATE`, `SOLANA_KEYPAIR`).
const SECRET_STEMS: [&str; 26] = [
    "SECRET",
    "TOKEN",
    "PASSW",
    "PASSPHRASE",
    "PASSCODE",
    "CREDENTIAL",
    "CERTIFICAT",
    "PRIVATE",
    "COOKIE",
    "JWT",
    "OAUTH",
    "AUTHENTICAT",
    "AUTHORIZATION",
    "AUTHORIS",
    "AUTHHEADER",
    "AUTHSTRING",
    "SIGNING",
    "SIGNATURE",
    "SIGNED",
    "APIKEY",
    "ACCESSKEY",
    "PRIVKEY",
    "KEYSTORE",
    "KEYPAIR",
    "KEYFILE",
    "KEYTAB",
];

/// Encoding words glued to the end of a secret token (`SIGNING_KEYB64`, `DEPLOY_KEYPEM`).
const ENCODING_ENDS: [&str; 5] = ["BASE64", "B64", "HEX", "PEM", "JSON"];

/// Whole names whose values commonly carry credentials (`user:pass@` URLs, DSN keys) even
/// when no single token says so.
const SECRET_NAMES: [&str; 5] = [
    "DATABASE_URL",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "FTP_PROXY",
];

/// Names that end in a word from `SECRET_TOKEN_ENDS` but never hold a secret: the shell's current
/// and previous working folders.
const PLAIN_NAMES: [&str; 2] = ["PWD", "OLDPWD"];

/// Connection-string keys whose value is a secret (ADO.NET, ODBC, libpq, Azure Storage,
/// Service Bus).
const SECRET_SETTING_KEYS: [&str; 6] = [
    "password",
    "passwd",
    "pwd",
    "accountkey",
    "sharedaccesskey",
    "sharedaccesssignature",
];

/// Returns `true` when `name` marks a secret: a token ending in a secret word (trailing digits
/// aside), a secret stem inside a token, or one of the names known to carry credentials (all
/// ASCII case-insensitive).
#[must_use]
pub(crate) fn is_sensitive_key(name: &str) -> bool {
    if PLAIN_NAMES
        .iter()
        .any(|plain| name.eq_ignore_ascii_case(plain))
    {
        return false;
    }
    if SECRET_NAMES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
    {
        return true;
    }
    name_tokens(name).any(is_secret_token)
}

/// A token is secret when it holds a secret stem anywhere, starts with `AUTH` other than as
/// `AUTHOR` (`AUTHZ`, `AUTHCODE`), or, with trailing digits, a glued encoding word and one plural
/// `S` each optionally dropped, ends in a short secret word.
fn is_secret_token(token: &str) -> bool {
    let upper = token.to_ascii_uppercase();
    if SECRET_STEMS.iter().any(|stem| upper.contains(stem))
        || (upper.starts_with("AUTH") && !upper.starts_with("AUTHOR"))
    {
        return true;
    }
    let undigited = upper.trim_end_matches(|c: char| c.is_ascii_digit());
    // Each digit count is tried, since `B64` and `BASE64` end in digits themselves (`KEYB642`).
    let unencoded = (undigited.len()..=upper.len())
        .filter_map(|end| upper.get(..end))
        .find_map(|word| ENCODING_ENDS.iter().find_map(|enc| word.strip_suffix(enc)));
    [Some(undigited), unencoded]
        .into_iter()
        .flatten()
        .flat_map(|word| [Some(word), word.strip_suffix('S')])
        .flatten()
        .any(|word| SECRET_TOKEN_ENDS.iter().any(|end| word.ends_with(end)))
}

/// Splits a variable name at every non-alphanumeric character and at each lower-to-upper case
/// change, so `GITHUB_PAT`, `github-pat` and `githubPat` all yield a `PAT` token.
fn name_tokens(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .flat_map(split_camel_case)
        .filter(|token| !token.is_empty())
}

fn split_camel_case(part: &str) -> Vec<&str> {
    let cuts = part
        .as_bytes()
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase())
        .map(|(at, _)| at + 1);
    let mut tokens = Vec::new();
    let mut start = 0;
    for cut in cuts {
        tokens.push(part.get(start..cut).unwrap_or_default());
        start = cut;
    }
    tokens.push(part.get(start..).unwrap_or_default());
    tokens
}

/// Returns `true` when `value` holds a credential whatever its name: a URL with a password in
/// its userinfo, or a connection-string key such as `Password=` or `AccountKey=`.
#[must_use]
pub(crate) fn has_secret_value(value: &str) -> bool {
    has_url_password(value) || has_secret_setting(value)
}

/// RFC 3986: the authority runs from `//` to the next `/`, `?` or `#`, and its userinfo is
/// everything before the last `@`; a `:` there starts the password.
fn has_url_password(value: &str) -> bool {
    value.match_indices("://").any(|(at, sep)| {
        let rest = value.get(at + sep.len()..).unwrap_or_default();
        let end = rest
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(rest.len());
        let authority = rest.get(..end).unwrap_or_default();
        authority.rsplit_once('@').is_some_and(|(userinfo, _)| {
            userinfo
                .split_once(':')
                .is_some_and(|(_, password)| !password.is_empty())
        })
    })
}

fn has_secret_setting(value: &str) -> bool {
    let bytes = value.as_bytes();
    SECRET_SETTING_KEYS.iter().any(|key| {
        let key = key.as_bytes();
        bytes.windows(key.len()).enumerate().any(|(at, window)| {
            window.eq_ignore_ascii_case(key)
                && bytes
                    .get(at + key.len()..)
                    .is_some_and(setting_value_follows)
        })
    })
}

/// `= value` with optional spaces around `=` and a value that is not empty.
fn setting_value_follows(rest: &[u8]) -> bool {
    rest.trim_ascii_start()
        .strip_prefix(b"=")
        .and_then(|value| value.trim_ascii_start().first())
        .is_some_and(|first| !matches!(*first, b';' | b'&'))
}

/// Health status of one entry in `PATH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathEntryStatus {
    Valid,
    Duplicate,
    Missing,
    DuplicateMissing,
}

impl PathEntryStatus {
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Valid => "OK",
            Self::Duplicate => "Duplicate",
            Self::Missing => "Missing",
            Self::DuplicateMissing => "Duplicate · Missing",
        }
    }
}

/// One audited `PATH` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathEntry {
    pub(crate) raw: String,
    pub(crate) index: usize,
    pub(crate) status: PathEntryStatus,
}

/// Result of auditing a `PATH` string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathAudit {
    pub(crate) entries: Vec<PathEntry>,
    pub(crate) clean_path: String,
    pub(crate) valid_count: usize,
    pub(crate) duplicate_count: usize,
    pub(crate) missing_count: usize,
}

fn normalize_path_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['/', '\\']);
    #[cfg(target_os = "windows")]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        trimmed.to_owned()
    }
}

/// Audits `path_val` for missing directories and duplicate entries and produces a clean deduplicated `PATH`.
#[must_use]
pub(crate) fn audit_path_str<F>(path_val: &str, exists: F) -> PathAudit
where
    F: Fn(&Path) -> bool,
{
    let sep = if cfg!(target_os = "windows") {
        ';'
    } else {
        ':'
    };
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut clean_parts = Vec::new();
    let mut valid_count = 0usize;
    let mut duplicate_count = 0usize;
    let mut missing_count = 0usize;

    for (index, part) in std::env::split_paths(path_val).enumerate() {
        let raw = part.to_string_lossy().into_owned();
        if raw.trim().is_empty() {
            continue;
        }
        let key = normalize_path_key(&raw);
        let is_dup = !seen.insert(key);
        let is_missing = !exists(&part);
        let status = match (is_dup, is_missing) {
            (false, false) => {
                valid_count += 1;
                clean_parts.push(raw.clone());
                PathEntryStatus::Valid
            }
            (true, false) => {
                duplicate_count += 1;
                PathEntryStatus::Duplicate
            }
            (false, true) => {
                missing_count += 1;
                PathEntryStatus::Missing
            }
            (true, true) => {
                duplicate_count += 1;
                missing_count += 1;
                PathEntryStatus::DuplicateMissing
            }
        };
        entries.push(PathEntry { raw, index, status });
    }

    PathAudit {
        entries,
        clean_path: clean_parts.join(&sep.to_string()),
        valid_count,
        duplicate_count,
        missing_count,
    }
}

/// One environment variable with strict sensitivity classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvVarEntry {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) sensitive: bool,
}

impl EnvVarEntry {
    /// Returns a safe display string: always `MASKED_VALUE` for sensitive keys.
    #[must_use]
    pub(crate) fn display_value(&self) -> String {
        if self.sensitive {
            return MASKED_VALUE.to_owned();
        }
        let single_line = self.value.replace(['\r', '\n'], " ");
        let mut chars = single_line.chars();
        let preview: String = chars.by_ref().take(MAX_DISPLAY_CHARS).collect();
        if chars.next().is_some() {
            format!("{preview}…")
        } else {
            preview
        }
    }
}

/// Collects and sorts environment variables alphabetically while flagging sensitive keys.
#[must_use]
pub(crate) fn collect_env_vars<I>(vars: I) -> Vec<EnvVarEntry>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut out: Vec<EnvVarEntry> = vars
        .into_iter()
        .filter(|(k, _)| !k.is_empty())
        .map(|(name, value)| {
            let sensitive = is_sensitive_key(&name) || has_secret_value(&value);
            EnvVarEntry {
                name,
                value,
                sensitive,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::{MASKED_VALUE, collect_env_vars, has_secret_value, is_sensitive_key};

    #[test]
    fn path_like_names_are_not_masked() {
        for name in [
            "PATH",
            "CLASSPATH",
            "LD_LIBRARY_PATH",
            "PYTHONPATH",
            "GOPATH",
            "PATHEXT",
            "PATCH2",
            "PATHS",
            "CLASSPATHS",
            "SIGNALS",
            "GIT_AUTHORS",
            "KEYBOARDS",
            "HEXDUMP",
            "KEYBOARD_LAYOUT",
            "KEYMAP",
            "GIT_AUTHOR_NAME",
            "XAUTHORITY",
            "PASSENGER_APP_ENV",
            "PASSTHROUGH",
            "CERTBOT_DIR",
            "SIGNAL_CLI",
            "SHA256",
            "PWD",
            "OLDPWD",
        ] {
            assert!(!is_sensitive_key(name), "{name}");
        }
    }

    #[test]
    fn secret_suffixes_and_whole_secret_words_stay_masked() {
        for name in [
            "GITHUB_PAT",
            "githubPat",
            "SLACK_TOKEN",
            "CLIENT_SECRET",
            "SMTP_PASSWORD",
            "PGPASSWORD",
            "OPENAI_API_KEY",
            "APIKEY",
            "SIGNING_KEY",
            "MY_PWD_VAL",
            "SSHPASS",
            "DBPASS",
            "DBPWD",
            "TS_AUTHKEY",
            "AUTHORIZATION",
            "MASTERKEY",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
    }

    /// Each short secret word with names built on it: numbered, plural and compound forms.
    const SECRET_WORD_NAMES: [(&str, &[&str]); 13] = [
        (
            "KEY",
            &[
                "API_KEY2",
                "SOLANA_KEYPAIR",
                "ANDROID_KEYSTORE_BASE64",
                "GCP_KEYFILE_JSON",
                "DEPLOY_KEYB64",
                "DEPLOY_KEYB642",
                "DEPLOY_KEYBASE64",
                "DEPLOY_KEYPEM",
                "KRB5_KEYTAB",
                "API_KEYHEX",
                "DEPLOY_KEYJSON",
                "DEPLOY_KEYPEM2",
            ],
        ),
        ("SECRET", &["CLIENTSECRET2"]),
        ("TOKEN", &["NPM_TOKEN"]),
        ("PASS", &["PASSCODE", "DB_PASS1", "DB_PASSWRD"]),
        (
            "AUTH",
            &[
                "AUTHENTICATION",
                "TOTP_AUTHENTICATOR",
                "API_AUTHORISATION",
                "AUTHHEADER",
                "PROXY_AUTHSTRING",
                "BASIC_AUTHS",
                "AUTHZ_HEADER",
                "PROXYAUTHHEADER",
                "BASICAUTHSTRING",
                "AUTHCODE",
            ],
        ),
        ("CRED", &["SMTP_CREDS2"]),
        (
            "CERT",
            &[
                "APPLE_CERTIFICATE",
                "WINDOWS_CERTIFICATE",
                "BUILD_CERTIFICATE_BASE64",
                "CLIENT_CERTS",
                "CERTB64",
                "CERTBASE642",
            ],
        ),
        ("PRIVATE", &["SSH_PRIVATE"]),
        ("COOKIE", &["SESSION_COOKIE"]),
        ("JWT", &["JWT2", "API_JWTS"]),
        ("PAT", &["GITHUB_PAT2", "GITHUB_PATS", "GH_PATS"]),
        ("PWD", &["DB_PWD1"]),
        ("SIGN", &["CODESIGN2", "PRESIGNED_URL", "SIGNEDHEADER"]),
    ];

    #[test]
    fn numbered_plural_and_compound_secret_names_are_masked() {
        for (word, names) in SECRET_WORD_NAMES {
            for name in names {
                assert!(name.contains(word), "{name} lacks {word}");
                assert!(is_sensitive_key(name), "{name}");
            }
        }
    }

    #[test]
    fn names_known_to_carry_credentials_are_masked() {
        for name in [
            "DATABASE_URL",
            "SENTRY_DSN",
            "HTTPS_PROXY",
            "http_proxy",
            "HTTP_PROXY",
            "ALL_PROXY",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
    }

    #[test]
    fn a_url_password_marks_the_value_secret() {
        assert!(has_secret_value(
            "postgres://app:hunter2@db.internal:5432/app"
        ));
        assert!(has_secret_value("redis://:hunter2@cache:6379/0"));
        assert!(has_secret_value("mongodb://u:p@h1,h2/db?replicaSet=rs0"));
        assert!(!has_secret_value("https://example.com/a?b=c@d:e"));
        assert!(!has_secret_value("ssh://git@github.com/org/repo.git"));
        assert!(!has_secret_value("https://proxy.internal:8080"));
    }

    #[test]
    fn connection_string_secrets_mark_the_value_secret() {
        assert!(has_secret_value(
            "DefaultEndpointsProtocol=https;AccountName=acct;AccountKey=abc123==;EndpointSuffix=core.windows.net"
        ));
        assert!(has_secret_value(
            "Server=db;User Id=app;Password = hunter2;"
        ));
        assert!(has_secret_value("host=db user=app password=hunter2"));
        assert!(has_secret_value("DRIVER={x};PWD=hunter2"));
        assert!(has_secret_value(
            "Endpoint=sb://ns.servicebus.windows.net/;SharedAccessKeyName=Root;SharedAccessKey=abc="
        ));
        assert!(!has_secret_value("Server=db;Password=;"));
        assert!(!has_secret_value("Server=db;Database=app"));
    }

    #[test]
    fn a_credential_value_is_masked_under_any_name() {
        let vars = collect_env_vars(vec![
            (
                "APP_DB".to_owned(),
                "postgres://app:hunter2@db/app".to_owned(),
            ),
            ("PATH".to_owned(), "/usr/bin".to_owned()),
        ]);
        assert_eq!(vars[0].name, "APP_DB");
        assert!(vars[0].sensitive);
        assert_eq!(vars[0].display_value(), MASKED_VALUE);
        assert_eq!(vars[1].name, "PATH");
        assert!(!vars[1].sensitive);
        assert_eq!(vars[1].display_value(), "/usr/bin");
    }
}
