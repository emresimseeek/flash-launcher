//! RAM-only store catalog built on demand from a verified signed index and dropped when idle.

use std::collections::{BTreeMap, BTreeSet};

use flash_http::policy::match_declared_host;
use flash_plugin_protocol::manifest::{DataPermission, SystemPermission, parse_api_version};
use flash_plugin_protocol::message::API_VERSION;
use flash_types::store::{
    INDEX_FORMAT, IndexBody, IndexPermissions, IndexPlugin, IndexVersion, Listing, Platform,
    RevokedEntry, Version,
};

use crate::abi::{STORE_LINE_FLAG_NEW, StoreLineKind};
use crate::lists_plugin::StoreDetailLine;
use crate::plugins::external::permission_text::{
    data_permission_summary, system_permission_summary,
};
use crate::plugins::external::review::DetectedFolderKind;
use crate::store::rights::{adds, other_rights_widen};

/// Maximum rows returned by one search in the Store scope.
pub const STORE_SCOPE_ROWS: usize = 100;
/// Maximum changelog bytes rendered in the Store detail view (4 KiB).
pub const STORE_CHANGES_BYTES: usize = 4 * 1024;

/// Installed store plugin metadata parsed from `[plugins] store` and live plugin state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent live status flags mapped directly onto UI accessories"
)]
pub struct InstalledStoreInfo {
    /// Installed `SemVer` version string.
    pub version: String,
    /// Installed build number (`>= 1`).
    pub build: u32,
    /// Network hosts declared by the installed version.
    pub network: Vec<String>,
    /// Every other permission the installed version declares.
    pub permissions: IndexPermissions,
    /// Whether the plugin is currently running a live process.
    pub is_running: bool,
    /// Whether the plugin is currently turned off by the user.
    pub is_disabled: bool,
    /// Whether the plugin is currently compiling its WebAssembly box.
    pub is_preparing: bool,
    /// Whether the plugin is currently downloading or verifying.
    pub is_downloading: bool,
}

/// Eligibility status of a store plugin entry for the running Flash instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryEligibility {
    /// Eligible to install or update to `version`.
    Eligible(IndexVersion),
    /// Only newer-API versions exist for this OS.
    NeedsNewerFlash(IndexVersion),
    /// No sandbox box helper is configured.
    NoBox(IndexVersion),
    /// A local or developer box plugin with the same id is already installed.
    DuplicateLocal(IndexVersion),
}

/// One resolved store plugin entry in the RAM catalog.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "catalog metadata flags mirrored from the signed store index"
)]
pub struct CatalogPlugin {
    pub id: String,
    pub author: String,
    pub name: String,
    pub description: String,
    pub verified: bool,
    pub unmaintained: bool,
    pub eligibility: EntryEligibility,
    pub is_revoked: bool,
    pub is_first_party: bool,
}

impl CatalogPlugin {
    /// Returns the offered or fallback version metadata.
    #[must_use]
    pub fn version_meta(&self) -> &IndexVersion {
        match &self.eligibility {
            EntryEligibility::Eligible(v)
            | EntryEligibility::NeedsNewerFlash(v)
            | EntryEligibility::NoBox(v)
            | EntryEligibility::DuplicateLocal(v) => v,
        }
    }

    /// Returns true if an eligible update is newer than `installed`.
    #[must_use]
    pub fn has_update(&self, installed: &InstalledStoreInfo) -> bool {
        let EntryEligibility::Eligible(offered) = &self.eligibility else {
            return false;
        };
        is_newer_version(
            &offered.version,
            offered.build,
            &installed.version,
            installed.build,
        )
    }

    /// Returns true when the offered update adds network rights not covered by `installed`, or a
    /// signed permission of another kind `installed` lacks.
    #[must_use]
    pub fn update_adds_rights(&self, installed: &InstalledStoreInfo) -> bool {
        let EntryEligibility::Eligible(offered) = &self.eligibility else {
            return false;
        };
        !rights_covered(&offered.network, &installed.network)
            || offered
                .permissions
                .as_ref()
                .is_some_and(|signed| other_rights_widen(signed, &installed.permissions))
    }

    /// Right-side accessory hint shown on the Store row.
    #[must_use]
    pub fn accessory(
        &self,
        installed: Option<&InstalledStoreInfo>,
        revoked_ids: &BTreeSet<String>,
    ) -> &'static str {
        if self.is_revoked || revoked_ids.contains(&self.id) {
            return "Removed by the store";
        }
        if let Some(info) = installed {
            if info.is_downloading {
                return "Downloading\u{2026}";
            }
            if info.is_preparing {
                return "Preparing\u{2026}";
            }
            if info.is_disabled {
                return "Turned off";
            }
            if self.has_update(info) {
                return "Update";
            }
            return "Installed";
        }
        match self.eligibility {
            EntryEligibility::NeedsNewerFlash(_) => "Needs a newer Flash",
            EntryEligibility::NoBox(_) => "Not available",
            EntryEligibility::DuplicateLocal(_) => "Local installed",
            EntryEligibility::Eligible(_) => "",
        }
    }
}

/// Complete RAM catalog parsed from one verified signed index.
#[derive(Debug, Clone)]
pub struct StoreCatalog {
    /// Index expiration timestamp (Unix seconds).
    pub expires_s: i64,
    /// Plugins listed for this OS, in name order.
    pub plugins: Vec<CatalogPlugin>,
    /// Kill-list entries from the verified index.
    pub revoked: Vec<RevokedEntry>,
}

impl StoreCatalog {
    /// Builds a catalog from verified `index_bytes` for `os`, `bucket`, and local state.
    pub fn build_from_bytes(
        index_bytes: &[u8],
        os: &str,
        bucket: u8,
        has_box_helper: bool,
        local_ids: &BTreeSet<String>,
        revoked_ids: &BTreeSet<String>,
    ) -> Result<Self, &'static str> {
        let body: IndexBody =
            serde_json::from_slice(index_bytes).map_err(|_| "invalid index json")?;
        if body.format != INDEX_FORMAT {
            return Err("unsupported index format");
        }
        let target_platform = platform_for_os(os);
        let mut plugins = Vec::new();

        for raw in body.plugins {
            if raw.id.is_empty() || raw.name.is_empty() || !raw.id.contains('/') {
                continue;
            }
            if !plugin_matches_platform(&raw, target_platform) {
                continue;
            }
            let author = raw.id.split_once('/').map_or("", |(a, _)| a).to_owned();
            let is_first_party = author == "flash";
            let is_revoked =
                revoked_ids.contains(&raw.id) || is_plugin_fully_revoked(&raw.id, &body.revoked);
            let Some(eligibility) = select_eligibility(
                &raw,
                &body.revoked,
                bucket,
                has_box_helper,
                local_ids.contains(&raw.id),
            ) else {
                continue;
            };
            plugins.push(CatalogPlugin {
                id: raw.id,
                author,
                name: raw.name,
                description: raw.description,
                verified: raw.verified,
                unmaintained: raw.unmaintained,
                eligibility,
                is_revoked,
                is_first_party,
            });
        }
        plugins.sort_by_key(|a| a.name.to_lowercase());
        Ok(Self {
            expires_s: body.expires,
            plugins,
            revoked: body.revoked,
        })
    }

    /// Finds a catalog plugin by id.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&CatalogPlugin> {
        self.plugins.iter().find(|p| p.id == id)
    }

    /// Returns true if the index is expired at `now_s`.
    #[must_use]
    pub fn is_expired(&self, now_s: i64) -> bool {
        now_s >= self.expires_s
    }
}

/// Compares `(new_ver, new_build)` against `(old_ver, old_build)` using `SemVer` 2.0.0 precedence.
#[must_use]
pub fn is_newer_version(new_ver: &str, new_build: u32, old_ver: &str, old_build: u32) -> bool {
    let Ok(nv) = Version::parse(new_ver) else {
        return false;
    };
    let Ok(ov) = Version::parse(old_ver) else {
        return false;
    };
    match nv.cmp(&ov) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => new_build > old_build,
        std::cmp::Ordering::Less => false,
    }
}

/// Returns true when every host in `requested` is covered by `existing` (exact or wildcard match).
#[must_use]
pub fn rights_covered(requested: &[String], existing: &[String]) -> bool {
    requested
        .iter()
        .all(|host| existing.iter().any(|e| e == host) || match_declared_host(host, existing))
}

/// Returns true if `(plugin_id, version)` matches any entry in `revoked`.
#[must_use]
pub fn is_version_revoked(plugin_id: &str, version: &str, revoked: &[RevokedEntry]) -> bool {
    revoked.iter().any(|entry| {
        if entry.id != plugin_id {
            return false;
        }
        match &entry.versions {
            None => true,
            Some(list) => list.iter().any(|v| v == version),
        }
    })
}

/// Builds the typed detail lines for a store plugin entry.
#[must_use]
pub fn build_plugin_detail_lines(
    plugin: &CatalogPlugin,
    installed: Option<&InstalledStoreInfo>,
    listing: Option<&Listing>,
    revoked_ids: &BTreeSet<String>,
) -> Vec<StoreDetailLine> {
    let mut lines = vec![StoreDetailLine {
        kind: StoreLineKind::Title,
        flags: 0,
        text: plugin.name.clone(),
    }];
    let version_str = plugin.version_meta().version.as_str();
    let byline = if plugin.verified {
        format!(
            "by {} \u{00b7} version {version_str} \u{00b7} Verified",
            plugin.author
        )
    } else {
        format!("by {} \u{00b7} version {version_str}", plugin.author)
    };
    lines.push(StoreDetailLine {
        kind: StoreLineKind::Byline,
        flags: 0,
        text: byline,
    });
    lines.push(StoreDetailLine {
        kind: StoreLineKind::Paragraph,
        flags: 0,
        text: plugin.description.clone(),
    });

    append_warnings(&mut lines, plugin, installed, revoked_ids);
    append_rights(&mut lines, plugin, installed);

    lines.push(StoreDetailLine {
        kind: StoreLineKind::Note,
        flags: 0,
        text: "Reviewed before listing \u{00b7} built from its source".to_owned(),
    });
    if plugin.unmaintained {
        lines.push(StoreDetailLine {
            kind: StoreLineKind::Note,
            flags: 0,
            text: "Not updated by its author any more".to_owned(),
        });
    }
    if let Some(listing) = listing
        && !listing.changelog.trim().is_empty()
    {
        lines.push(StoreDetailLine {
            kind: StoreLineKind::Heading,
            flags: 0,
            text: format!("What's new in {version_str}"),
        });
        let truncated = truncate_utf8(&listing.changelog, STORE_CHANGES_BYTES);
        lines.push(StoreDetailLine {
            kind: StoreLineKind::Paragraph,
            flags: 0,
            text: truncated.to_owned(),
        });
    }
    lines
}

fn append_warnings(
    lines: &mut Vec<StoreDetailLine>,
    plugin: &CatalogPlugin,
    installed: Option<&InstalledStoreInfo>,
    revoked_ids: &BTreeSet<String>,
) {
    if plugin.is_revoked || revoked_ids.contains(&plugin.id) {
        lines.push(StoreDetailLine {
            kind: StoreLineKind::Warning,
            flags: 0,
            text: "Removed from the store for safety".to_owned(),
        });
        return;
    }
    match &plugin.eligibility {
        EntryEligibility::NeedsNewerFlash(_) => lines.push(StoreDetailLine {
            kind: StoreLineKind::Warning,
            flags: 0,
            text: "Needs a newer Flash".to_owned(),
        }),
        EntryEligibility::NoBox(_) => lines.push(StoreDetailLine {
            kind: StoreLineKind::Warning,
            flags: 0,
            text: "This Flash can't run store plugins yet".to_owned(),
        }),
        EntryEligibility::DuplicateLocal(_) => lines.push(StoreDetailLine {
            kind: StoreLineKind::Warning,
            flags: 0,
            text: "A local plugin with this id is installed".to_owned(),
        }),
        EntryEligibility::Eligible(_) => {}
    }
    let _ = installed;
}

fn append_rights(
    lines: &mut Vec<StoreDetailLine>,
    plugin: &CatalogPlugin,
    installed: Option<&InstalledStoreInfo>,
) {
    lines.push(StoreDetailLine {
        kind: StoreLineKind::Heading,
        flags: 0,
        text: "Asks for".to_owned(),
    });
    let offered = plugin.version_meta();
    for host in &offered.network {
        let is_new = installed
            .is_some_and(|info| !rights_covered(std::slice::from_ref(host), &info.network));
        push_right(lines, is_new, format!("Network: {host}"));
    }
    let signed = offered.permissions.as_ref();
    if let Some(signed) = signed {
        append_signed_rights(lines, signed, installed.map(|info| &info.permissions));
    }
    lines.push(StoreDetailLine {
        kind: StoreLineKind::Item,
        flags: 0,
        text: "Storage for its own settings".to_owned(),
    });
    match signed.map(|s| s.files.as_slice()) {
        Some(files) if !files.is_empty() => {
            let had = installed.map(|info| info.permissions.files.as_slice());
            for folder in files {
                push_right(
                    lines,
                    had.is_some_and(|had| adds(std::slice::from_ref(folder), had)),
                    format!("Files: {folder}"),
                );
            }
        }
        _ => lines.push(StoreDetailLine {
            kind: StoreLineKind::ItemNone,
            flags: 0,
            text: "No files or folders".to_owned(),
        }),
    }
}

/// Lists the signed non-network permissions other than files, marking each one `had` lacks.
fn append_signed_rights(
    lines: &mut Vec<StoreDetailLine>,
    signed: &IndexPermissions,
    had: Option<&IndexPermissions>,
) {
    let is_new = |entry: &String, had_list: fn(&IndexPermissions) -> &[String]| {
        had.is_some_and(|had| adds(std::slice::from_ref(entry), had_list(had)))
    };
    for endpoint in &signed.local_network.loopback {
        push_right(
            lines,
            is_new(endpoint, |p| &p.local_network.loopback),
            format!("Local network (this device): {endpoint}"),
        );
    }
    for endpoint in &signed.local_network.lan {
        push_right(
            lines,
            is_new(endpoint, |p| &p.local_network.lan),
            format!("Local network (LAN): {endpoint}"),
        );
    }
    for name in &signed.system {
        let text = match wire_enum::<SystemPermission>(name) {
            Some(perm) => system_permission_summary(perm, DetectedFolderKind::Box),
            None => name,
        };
        push_right(
            lines,
            is_new(name, |p| &p.system),
            format!("System: {text}"),
        );
    }
    for name in &signed.data {
        let text = match wire_enum::<DataPermission>(name) {
            Some(perm) => data_permission_summary(perm),
            None => name,
        };
        push_right(lines, is_new(name, |p| &p.data), format!("Data: {text}"));
    }
    for source in &signed.input {
        let text = match source.as_str() {
            "selection" => "the text you select",
            "clipboard" => "your newest copied text",
            other => other,
        };
        push_right(
            lines,
            is_new(source, |p| &p.input),
            format!("Reads: {text}"),
        );
    }
    if signed.measure {
        push_right(
            lines,
            had.is_some_and(|had| !had.measure),
            "Measures: your internet speed, using data on your plan".to_owned(),
        );
    }
}

/// Reads a permission kind from its manifest wire name; `None` for a name this build lacks.
fn wire_enum<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

/// Pushes one "Asks for" item, prefixed and flagged as new when the installed version lacks it.
fn push_right(lines: &mut Vec<StoreDetailLine>, is_new: bool, text: String) {
    let (flags, text) = if is_new {
        (STORE_LINE_FLAG_NEW, format!("New: {text}"))
    } else {
        (0, text)
    };
    lines.push(StoreDetailLine {
        kind: StoreLineKind::Item,
        flags,
        text,
    });
}

fn select_eligibility(
    raw: &IndexPlugin,
    revoked: &[RevokedEntry],
    bucket: u8,
    has_box_helper: bool,
    is_local_duplicate: bool,
) -> Option<EntryEligibility> {
    let mut newer_api_candidate: Option<IndexVersion> = None;
    for version in &raw.versions {
        if is_version_revoked(&raw.id, &version.version, revoked) {
            continue;
        }
        if bucket >= version.rollout_percent {
            continue;
        }
        if !api_compatible(&version.api) {
            if newer_api_candidate.is_none() {
                newer_api_candidate = Some(version.clone());
            }
            continue;
        }
        if is_local_duplicate {
            return Some(EntryEligibility::DuplicateLocal(version.clone()));
        }
        if !has_box_helper {
            return Some(EntryEligibility::NoBox(version.clone()));
        }
        return Some(EntryEligibility::Eligible(version.clone()));
    }
    newer_api_candidate.map(EntryEligibility::NeedsNewerFlash)
}

fn api_compatible(api: &str) -> bool {
    let Some((req_major, req_minor)) = parse_api_version(api) else {
        return false;
    };
    let Some((our_major, our_minor)) = parse_api_version(API_VERSION) else {
        return false;
    };
    req_major == our_major && req_minor <= our_minor
}

fn is_plugin_fully_revoked(id: &str, revoked: &[RevokedEntry]) -> bool {
    revoked
        .iter()
        .any(|entry| entry.id == id && entry.versions.is_none())
}

fn platform_for_os(os: &str) -> Platform {
    match os {
        "macos" => Platform::Macos,
        "windows" => Platform::Windows,
        "linux" => Platform::Linux,
        _ => Platform::Unknown,
    }
}

/// A manifest without `platforms` runs everywhere: store packages are WebAssembly. The index has no
/// word for that and lists macOS and Windows together, so Linux reads both as "no limit".
fn plugin_matches_platform(raw: &IndexPlugin, target: Platform) -> bool {
    raw.platforms.contains(&target)
        || (target == Platform::Linux
            && (raw.platforms.is_empty()
                || (raw.platforms.contains(&Platform::Macos)
                    && raw.platforms.contains(&Platform::Windows))))
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Parses `[plugins] store` value `"<version>+<build> blake3:<64 hex>"` into `(version, build, pin)`.
#[must_use]
pub fn parse_store_config_value(raw: &str) -> Option<(String, u32, String)> {
    let (ver_build, pin) = raw.split_once(' ')?;
    let (ver, build_str) = ver_build.split_once('+')?;
    if ver.is_empty() || ver.len() > 32 || Version::parse(ver).is_err() {
        return None;
    }
    let build: u32 = build_str.parse().ok()?;
    if build == 0 {
        return None;
    }
    let hex = pin.strip_prefix("blake3:")?;
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    Some((ver.to_owned(), build, pin.to_owned()))
}

/// Formats `[plugins] store` value `"<version>+<build> <pin>"`.
#[must_use]
pub fn format_store_config_value(version: &str, build: u32, pin: &str) -> String {
    format!("{version}+{build} {pin}")
}

/// Builds a map of installed store plugins from `[plugins] store` entries.
#[must_use]
pub fn installed_store_versions(
    entries: &[(String, String)],
) -> BTreeMap<String, (String, u32, String)> {
    let mut out = BTreeMap::new();
    for (id, raw) in entries {
        if let Some(parsed) = parse_store_config_value(raw) {
            out.insert(id.clone(), parsed);
        }
    }
    out
}
