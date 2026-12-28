//! Notify-only update checker for Linux (the package manager owns the binary).
//!
//! Only stable releases carry an Arch package, so there is no Nightly track here as on macOS.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

const STABLE_ENDPOINT: &str =
    "https://api.github.com/repos/emresimseeek/flash-launcher/releases/latest";
const STABLE_RELEASES_URL: &str = "https://github.com/emresimseeek/flash-launcher/releases/latest";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RELEASE_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate,
    Available {
        version: String,
        tag: String,
        url: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl ReleaseVersion {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p.split('+').next().unwrap_or(p).to_owned())),
            None => (s.split('+').next().unwrap_or(s), None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre.filter(|p| !p.is_empty()),
        })
    }

    #[cfg(test)]
    pub fn is_prerelease(&self) -> bool {
        self.prerelease.is_some()
    }
}

impl PartialOrd for ReleaseVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ReleaseVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => std::cmp::Ordering::Equal,
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(pa), Some(pb)) => {
                if pa == pb {
                    continue;
                }
                match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => return na.cmp(&nb),
                    (Ok(_), Err(_)) => return std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => return std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => return pa.cmp(pb),
                }
            }
        }
    }
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn is_allowed_github_url(url: &str) -> bool {
    url.starts_with("https://api.github.com/") || url.starts_with("https://github.com/")
}

/// Checks GitHub Releases for a newer version without downloading or replacing any binary.
pub fn check_for_updates(local_version: &str) -> UpdateCheckOutcome {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(3)
        .build()
        .new_agent();
    let ua = format!("Flash/{local_version} (stable; linux)");
    let resp = match agent
        .get(STABLE_ENDPOINT)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &ua)
        .call()
    {
        Ok(r) => r,
        Err(_) => return UpdateCheckOutcome::Failed("Could not check for updates.".to_owned()),
    };
    if !resp.status().is_success() {
        return UpdateCheckOutcome::Failed(format!(
            "Release server returned HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let mut reader = resp
        .into_body()
        .into_reader()
        .take((MAX_RELEASE_BODY_BYTES + 1) as u64);
    let mut buf = Vec::new();
    if reader.read_to_end(&mut buf).is_err() || buf.len() > MAX_RELEASE_BODY_BYTES {
        return UpdateCheckOutcome::Failed("Could not read release metadata.".to_owned());
    }
    let Ok(json) = serde_json::from_slice::<Value>(&buf) else {
        return UpdateCheckOutcome::Failed("Invalid release metadata.".to_owned());
    };
    evaluate_release_json(&json, local_version)
}

fn evaluate_release_json(json: &Value, local_version: &str) -> UpdateCheckOutcome {
    let Some(local) = ReleaseVersion::parse(local_version) else {
        return UpdateCheckOutcome::Failed("Could not parse local version.".to_owned());
    };
    if json.get("draft").and_then(Value::as_bool) == Some(true)
        || json.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return UpdateCheckOutcome::UpToDate;
    }
    let tag = json
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let Some(remote) = ReleaseVersion::parse(&tag) else {
        return UpdateCheckOutcome::UpToDate;
    };
    if remote <= local {
        return UpdateCheckOutcome::UpToDate;
    }
    let raw_url = json
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|u| is_allowed_github_url(u))
        .unwrap_or(STABLE_RELEASES_URL);
    UpdateCheckOutcome::Available {
        version: tag.strip_prefix('v').unwrap_or(&tag).to_owned(),
        tag,
        url: raw_url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders_semver_and_nightly_tags() {
        let stable = ReleaseVersion::parse("v0.4.0").unwrap();
        let newer = ReleaseVersion::parse("v0.4.1").unwrap();
        let nightly = ReleaseVersion::parse("v0.4.1-nightly.20261215.42").unwrap();
        assert!(newer > stable);
        assert!(nightly > stable);
        assert!(newer > nightly);
        assert!(nightly.is_prerelease());
    }

    #[test]
    fn offers_a_newer_stable_release_and_nothing_else() {
        let release = |tag: &str, prerelease: bool, url: &str| {
            serde_json::json!({
                "tag_name": tag, "draft": false, "prerelease": prerelease, "html_url": url
            })
        };
        let page = "https://github.com/emresimseeek/flash-launcher/releases/tag/v0.5.0";
        assert_eq!(
            evaluate_release_json(&release("v0.5.0", false, page), "0.4.0"),
            UpdateCheckOutcome::Available {
                version: "0.5.0".to_owned(),
                tag: "v0.5.0".to_owned(),
                url: page.to_owned(),
            }
        );
        assert_eq!(
            evaluate_release_json(&release("v0.5.0", false, page), "0.5.0"),
            UpdateCheckOutcome::UpToDate
        );
        assert_eq!(
            evaluate_release_json(&release("v0.6.0", true, page), "0.5.0"),
            UpdateCheckOutcome::UpToDate
        );
        // A link that does not lead to GitHub is replaced by the release page.
        assert_eq!(
            evaluate_release_json(
                &release("v0.6.0", false, "https://evil.example/fake"),
                "0.5.0"
            ),
            UpdateCheckOutcome::Available {
                version: "0.6.0".to_owned(),
                tag: "v0.6.0".to_owned(),
                url: STABLE_RELEASES_URL.to_owned(),
            }
        );
    }
}
