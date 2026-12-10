//! Offline Node `--import` fixture fetch preload for `flash harness --net-fixture` in Node mode.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use flash_plugin_capabilities::net_fixture::FixtureFetch;
use flash_plugin_host::spawn::OsSpawn;
use flash_plugin_host::{BoxConfinement, Spawn, SpawnSpec, Spawned};
use serde_json::{Value, json};

const PRELOAD_JS: &str = r##"
import { readFileSync, writeFileSync } from "node:fs";

const CONFIG_PATH = new URL("./net-fixture-config.json", import.meta.url);
const cfg = JSON.parse(readFileSync(CONFIG_PATH, "utf8"));
const entries = Array.isArray(cfg.entries) ? cfg.entries : [];
const declaredHosts = Array.isArray(cfg.declaredHosts) ? cfg.declaredHosts : [];
const recordPath = typeof cfg.recordPath === "string" ? cfg.recordPath : null;
const used = new Array(entries.length).fill(false);
const recorded = [];
const enc = new TextEncoder();

const FORBIDDEN = new Set([
  "host", "connection", "keep-alive", "te", "trailer", "transfer-encoding",
  "upgrade", "content-length", "expect", "accept-encoding",
]);
const ALLOWED_METHODS = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]);
const NULL_BODY_STATUSES = new Set([204, 205, 304]);

function flushRecord(item) {
  recorded.push(item);
  if (recordPath !== null) {
    try {
      writeFileSync(recordPath, JSON.stringify(recorded));
    } catch {}
  }
}

function stripQuery(raw) {
  const noFrag = raw.split("#")[0] ?? raw;
  return noFrag.split("?")[0] ?? noFrag;
}

function hostAllowed(host) {
  for (const entry of declaredHosts) {
    if (entry.startsWith("*.")) {
      const suffix = entry.slice(2);
      if (host.length > suffix.length + 1 && host.endsWith("." + suffix)) return true;
    } else if (host === entry) {
      return true;
    }
  }
  return false;
}

function isValidHostname(host) {
  if (!host || host.length > 253 || host.endsWith(".")) return false;
  const labels = host.split(".");
  if (labels.length < 2) return false;
  for (const label of labels) {
    if (
      !label ||
      label.length > 63 ||
      label.startsWith("-") ||
      label.endsWith("-") ||
      !/^[A-Za-z0-9-]+$/.test(label)
    ) {
      return false;
    }
  }
  const last = labels[labels.length - 1].toLowerCase();
  if (/^\d+$/.test(last) || last.startsWith("0x")) return false;
  return true;
}

function checkUrl(raw) {
  if (!raw || raw.length > 8192 || /[\x00-\x1f\x7f-\x9f]/.test(raw)) return false;
  const noFrag = raw.split("#")[0] ?? raw;
  const idx = noFrag.indexOf("://");
  if (idx <= 0 || noFrag.slice(0, idx).toLowerCase() !== "https") return false;
  const rest = noFrag.slice(idx + 3);
  const authEnd = rest.search(/[/?]/);
  const auth = authEnd === -1 ? rest : rest.slice(0, authEnd);
  if (!auth || auth.includes("@") || auth.includes("%") || auth.startsWith("[")) return false;
  const colon = auth.indexOf(":");
  let host = auth;
  if (colon !== -1) {
    const portStr = auth.slice(colon + 1);
    if (!/^\d+$/.test(portStr) || Number(portStr) !== 443) return false;
    host = auth.slice(0, colon);
  }
  if (!isValidHostname(host)) return false;
  return hostAllowed(host.toLowerCase());
}

async function measureBodyBytes(req, init) {
  if (init && init.body !== undefined) {
    const b = init.body;
    if (b === null) return 0;
    if (typeof b === "string") return enc.encode(b).length;
    if (ArrayBuffer.isView(b) || b instanceof ArrayBuffer) return b.byteLength;
    if (typeof Blob !== "undefined" && b instanceof Blob) return b.size;
    if (b instanceof URLSearchParams) return enc.encode(b.toString()).length;
    return (await new Response(b).arrayBuffer()).byteLength;
  }
  if (req && req.body !== null) {
    return (await req.clone().arrayBuffer()).byteLength;
  }
  return 0;
}

function collectHeaderNames(headersInit) {
  const names = [];
  const h = new Headers(headersInit ?? {});
  h.forEach((_value, key) => {
    names.push(key.toLowerCase());
  });
  return names;
}

function checkHeaders(headersInit) {
  const h = new Headers(headersInit ?? {});
  h.forEach((value, key) => {
    const lower = key.toLowerCase();
    if (lower.startsWith("proxy-") || FORBIDDEN.has(lower)) {
      throw Object.assign(new Error("forbidden header"), { code: "DENIED" });
    }
    if (/[\r\n\0]/.test(value)) {
      throw Object.assign(new Error("invalid header value"), { code: "DENIED" });
    }
  });
}

function waitMs(ms, signal) {
  if (signal?.aborted) {
    return Promise.reject(signal.reason instanceof Error ? signal.reason : new DOMException("Aborted", "AbortError"));
  }
  return new Promise((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      reject(signal.reason instanceof Error ? signal.reason : new DOMException("Aborted", "AbortError"));
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    signal?.addEventListener("abort", onAbort);
  });
}

globalThis.fetch = async (input, init) => {
  const req = input instanceof Request ? input : null;
  const signal = init && init.signal !== undefined ? init.signal : req?.signal;
  if (signal?.aborted) {
    throw signal.reason instanceof Error ? signal.reason : new DOMException("Aborted", "AbortError");
  }
  const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
  const method = String(init?.method ?? req?.method ?? "GET").toUpperCase();
  const headersInit = init?.headers !== undefined ? init.headers : req?.headers;
  const bodyBytes = await measureBodyBytes(req, init);

  let headerNames = [];
  try {
    headerNames = collectHeaderNames(headersInit);
    checkHeaders(headersInit);
  } catch (err) {
    flushRecord({ method, urlWithoutQuery: stripQuery(url), headerNames, bodyBytes, status: null, denied: true });
    throw err;
  }
  if (!ALLOWED_METHODS.has(method) || !checkUrl(url)) {
    flushRecord({ method, urlWithoutQuery: stripQuery(url), headerNames, bodyBytes, status: null, denied: true });
    throw Object.assign(new Error("denied"), { code: "DENIED" });
  }

  let matchIdx = -1;
  let lastIdx = -1;
  for (let i = 0; i < entries.length; i += 1) {
    const e = entries[i];
    if (String(e.method).toUpperCase() === method && e.url === url) {
      if (!used[i]) {
        used[i] = true;
        matchIdx = i;
        break;
      }
      lastIdx = i;
    }
  }
  if (matchIdx === -1) matchIdx = lastIdx;
  if (matchIdx === -1) {
    flushRecord({ method, urlWithoutQuery: stripQuery(url), headerNames, bodyBytes, status: 503, denied: false });
    const res = new Response("", { status: 503 });
    Object.defineProperty(res, "url", { value: url });
    return res;
  }

  const entry = entries[matchIdx];
  if (typeof entry.delayMs === "number" && entry.delayMs > 0) {
    await waitMs(entry.delayMs, signal);
  }
  const responseUrl = typeof entry.responseUrl === "string" ? entry.responseUrl : url;
  if (typeof entry.responseUrl === "string" && !checkUrl(responseUrl)) {
    flushRecord({ method, urlWithoutQuery: stripQuery(url), headerNames, bodyBytes, status: null, denied: true });
    throw Object.assign(new Error("redirect denied"), { code: "DENIED" });
  }

  const payload = NULL_BODY_STATUSES.has(entry.status)
    ? null
    : typeof entry.bodyBase64 === "string"
      ? Uint8Array.from(atob(entry.bodyBase64), (c) => c.charCodeAt(0))
      : (entry.body ?? "");
  flushRecord({ method, urlWithoutQuery: stripQuery(url), headerNames, bodyBytes, status: entry.status, denied: false });
  const res = new Response(payload, { status: entry.status, headers: entry.headers ?? undefined });
  Object.defineProperty(res, "url", { value: responseUrl });
  return res;
};
"##;

/// Process spawner used by `flash harness` that optionally preloads the offline fetch fixture in Node.
pub(crate) struct HarnessSpawn {
    preload_import: Option<String>,
}

impl HarnessSpawn {
    pub(crate) fn new(preload_import: Option<String>) -> Self {
        Self { preload_import }
    }
}

impl Spawn for HarnessSpawn {
    fn spawn(&self, spec: &SpawnSpec) -> io::Result<Spawned> {
        let Some(import_url) = &self.preload_import else {
            return OsSpawn.spawn(spec);
        };
        let mut args = Vec::with_capacity(spec.args.len() + 2);
        args.push(OsString::from("--import"));
        args.push(OsString::from(import_url));
        args.extend(spec.args.iter().cloned());
        let modified = SpawnSpec {
            program: spec.program.clone(),
            args,
            cwd: spec.cwd.clone(),
        };
        OsSpawn.spawn(&modified)
    }

    // The box helper is no Node process, so the preload never applies to it.
    fn spawn_box(&self, spec: &SpawnSpec, confinement: BoxConfinement) -> io::Result<Spawned> {
        OsSpawn.spawn_box(spec, confinement)
    }
}

fn path_to_file_url(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    raw_path_to_file_url(&abs.to_string_lossy())
}

fn raw_path_to_file_url(raw: &str) -> String {
    if let Some(unc) = strip_verbatim_unc(raw) {
        return format_unc_file_url(unc);
    }
    if let Some(local) = raw
        .strip_prefix("\\\\?\\")
        .or_else(|| raw.strip_prefix("//?/"))
    {
        return format_local_file_url(local);
    }
    if let Some(unc) = raw.strip_prefix("\\\\").or_else(|| raw.strip_prefix("//"))
        && !unc.starts_with('/')
    {
        return format_unc_file_url(unc);
    }
    format_local_file_url(raw)
}

fn strip_verbatim_unc(raw: &str) -> Option<&str> {
    ["\\\\?\\UNC\\", "\\\\?\\unc\\", "//?/UNC/", "//?/unc/"]
        .into_iter()
        .find_map(|prefix| raw.strip_prefix(prefix))
}

fn format_unc_file_url(unc: &str) -> String {
    let slashed = unc.replace('\\', "/");
    let (host, rest) = match slashed.find('/') {
        Some(idx) => (&slashed[..idx], &slashed[idx..]),
        None => (slashed.as_str(), ""),
    };
    format!("file://{host}{}", percent_encode_path(rest, false))
}

fn format_local_file_url(local: &str) -> String {
    let slashed = local.replace('\\', "/");
    let bytes = slashed.as_bytes();
    let is_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let encoded = percent_encode_path(&slashed, is_drive);
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

fn percent_encode_path(path: &str, preserve_drive_colon: bool) -> String {
    let mut out = String::with_capacity(path.len());
    for (idx, b) in path.bytes().enumerate() {
        let is_unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        let is_preserved = b == b'/' || (preserve_drive_colon && idx == 1 && b == b':');
        if is_unreserved || is_preserved {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Validates `fixture_path` and stages the preload script + config JSON in `temp_root`.
pub(crate) fn prepare_node_fixture_preload(
    temp_root: &Path,
    fixture_path: &Path,
    declared_hosts: &[String],
    record_path: Option<&Path>,
) -> Result<String, String> {
    // Run Rust's strict fixture parser first so invalid JSON/base64 fails cleanly upfront.
    let _ = FixtureFetch::from_file(fixture_path)?;
    let raw_text = fs::read_to_string(fixture_path)
        .map_err(|e| format!("cannot read net fixture {}: {e}", fixture_path.display()))?;
    let entries: Value =
        serde_json::from_str(&raw_text).map_err(|e| format!("invalid net fixture JSON: {e}"))?;

    let config = json!({
        "entries": entries,
        "declaredHosts": declared_hosts,
        "recordPath": record_path.map(|p| p.to_string_lossy().into_owned()),
    });
    let cfg_path = temp_root.join("net-fixture-config.json");
    let cfg_bytes =
        serde_json::to_vec(&config).map_err(|e| format!("encode net fixture config: {e}"))?;
    fs::write(&cfg_path, cfg_bytes).map_err(|e| format!("write net fixture config: {e}"))?;

    let script_path = temp_root.join("net-fixture-preload.mjs");
    fs::write(&script_path, PRELOAD_JS).map_err(|e| format!("write net fixture preload: {e}"))?;
    Ok(path_to_file_url(&script_path))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use flash_testkit::Scratch;

    use super::{path_to_file_url, raw_path_to_file_url};

    #[test]
    fn raw_path_to_file_url_strips_windows_verbatim_prefixes_and_encodes_reserved_bytes() {
        assert_eq!(
            raw_path_to_file_url(r"\\?\C:\Users\Me #1\a?b%20.mjs"),
            "file:///C:/Users/Me%20%231/a%3Fb%2520.mjs"
        );
        assert_eq!(
            raw_path_to_file_url(r"\\?\UNC\server\share\Me #1\a?b%20.mjs"),
            "file://server/share/Me%20%231/a%3Fb%2520.mjs"
        );
        assert_eq!(
            raw_path_to_file_url("/tmp/Me #1/a?b%20.mjs"),
            "file:///tmp/Me%20%231/a%3Fb%2520.mjs"
        );
    }

    #[test]
    fn path_to_file_url_encodes_spaces_hashes_and_percents_on_disk() {
        let dir = Scratch::new("cli", "file_url_encode");
        let sub = dir.path().join("Me #1");
        assert!(fs::create_dir_all(&sub).is_ok());
        let file = sub.join("a%20b.mjs");
        assert!(fs::write(&file, "export {};\n").is_ok());
        let url = path_to_file_url(&file);
        assert!(url.starts_with("file:///"), "{url}");
        assert!(!url.contains("//?/"), "{url}");
        assert!(url.ends_with("/Me%20%231/a%2520b.mjs"), "{url}");
    }
}
