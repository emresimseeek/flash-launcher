//! Precompiled `.cwasm` code cache, digest verification, and `flash-box run` preamble builder.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::limits::{BOX_CWASM_BYTES, BOX_WASM_BYTES};
use serde::{Deserialize, Serialize};

use crate::api::{BoxConfinement, SpawnSpec};

const CWASM_FILE: &str = "compiled.cwasm";
const CWASM_TMP: &str = "compiled.cwasm.tmp";
const KEY_FILE: &str = "compiled.key";
const KEY_TMP: &str = "compiled.key.tmp";

/// Structured stderr prefix emitted by `flash-box` on Linux after applying self-confinement.
pub const SANDBOX_REPORT_PREFIX: &str = "flash-box-sandbox:";

/// OS-level containment level reported by `flash-box` on stderr before reading untrusted input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxSandboxLevel {
    /// All requested Linux self-sandbox controls (including full Landlock ABI) are enforced.
    Full,
    /// Landlock is enforced, though the running kernel lacks some newer ABI features.
    PartialAbi,
    /// Landlock is unsupported or disabled in the kernel; seccomp, `no_new_privs`, `dumpable=0`,
    /// and rlimits remain enforced.
    DegradedNoLandlock,
    /// No self-sandbox line was reported (older helper, or macOS/Windows where confinement lives
    /// outside the helper process).
    #[default]
    NotReported,
}

/// Parses one stderr line for the `flash-box-sandbox:` containment report.
#[must_use]
pub fn parse_sandbox_level(line: &str) -> Option<BoxSandboxLevel> {
    let rest = line
        .trim_end_matches(['\r', '\n'])
        .strip_prefix(SANDBOX_REPORT_PREFIX)?;
    let level = rest
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("level="))?;
    match level {
        "full" => Some(BoxSandboxLevel::Full),
        "partial_abi" => Some(BoxSandboxLevel::PartialAbi),
        "degraded_no_landlock" => Some(BoxSandboxLevel::DegradedNoLandlock),
        _ => None,
    }
}

/// Scans captured stderr text for the first reported [`BoxSandboxLevel`].
#[must_use]
pub fn parse_sandbox_level_from_stderr(stderr: &str) -> BoxSandboxLevel {
    stderr
        .lines()
        .find_map(parse_sandbox_level)
        .unwrap_or(BoxSandboxLevel::NotReported)
}

const MIB: usize = 1024 * 1024;

// What the helper commits besides its guest memory and the code: Wasmtime's engine and instance
// metadata for up to 64 instances, tables up to 100 000 elements, the guest's async stacks, the
// threads of the stdin reader, watchdog and sleep timer, and a capability reply line of up to
// 6 MiB held as text, as parsed JSON and as decoded bytes at once.
const BOX_RUNTIME_BYTES: usize = 64 * MIB;

// Cranelift's working set while it compiles: one function's IR and register allocation per compile
// thread, with one thread per logical processor and a function body of up to wasmparser's 7.6 MB.
// Nothing in the code bounds this below the machine's size, so it is an allowance with headroom for
// a JavaScript plugin, whose component carries a whole JavaScript engine, rather than a derived sum.
const COMPILER_WORKING_BYTES: usize = 1024 * MIB;

/// Digest abstraction injected by `flash-core` (which owns `blake3`), keeping `flash-plugin-host`
/// free of cryptographic dependencies.
pub trait CodeDigest: Send + Sync {
    /// Lowercase 64-char hex blake3 digest of `bytes`.
    fn blake3_hex(&self, bytes: &[u8]) -> String;

    /// Lowercase 64-char hex blake3 digest of the file at `path`.
    fn blake3_file_hex(&self, path: &Path) -> io::Result<String>;
}

/// Production [`CodeDigest`] backed by `blake3`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Blake3Digest;

impl CodeDigest for Blake3Digest {
    fn blake3_hex(&self, bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    fn blake3_file_hex(&self, path: &Path) -> io::Result<String> {
        let mut file = fs::File::open(path)?;
        let mut hasher = blake3::Hasher::new();
        io::copy(&mut file, &mut hasher)?;
        Ok(hasher.finalize().to_hex().to_string())
    }
}

/// Parses `flash-box compile` stdout (`{"engine":"...","bytes":N}\n<cwasm>`).
#[must_use]
pub fn parse_compile_output(stdout: &[u8]) -> Option<(String, Vec<u8>)> {
    let lf = stdout.iter().position(|&b| b == b'\n')?;
    let header_val: serde_json::Value = serde_json::from_slice(&stdout[..lf]).ok()?;
    let engine = header_val.get("engine")?.as_str()?.to_owned();
    let expected_len = usize::try_from(header_val.get("bytes")?.as_u64()?).ok()?;
    let cwasm = &stdout[lf + 1..];
    if engine.len() != 16 || cwasm.len() != expected_len {
        return None;
    }
    Some((engine, cwasm.to_vec()))
}

/// Removes `compiled.cwasm` and `compiled.key` from `cache_dir` (used on `STALE_CODE`).
pub fn remove_compiled_cache(cache_dir: &Path) {
    let _ = fs::remove_file(cache_dir.join(CWASM_FILE));
    let _ = fs::remove_file(cache_dir.join(KEY_FILE));
}

/// Metadata written atomically to `<data>/plugins/box/<id_>/compiled.key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledKey {
    /// Blake3 of the source `plugin.wasm`.
    pub wasm_blake3: String,
    /// Blake3 of the `flash-box` binary that compiled it.
    pub helper_blake3: String,
    /// 16-hex Wasmtime engine compatibility hash reported by `flash-box compile`.
    pub engine_hash: String,
    /// Blake3 of the exact `compiled.cwasm` bytes.
    pub cwasm_blake3: String,
}

/// Returns `<data_root>/plugins/box/<id with / as _>/`.
#[must_use]
pub fn box_cache_dir(data_root: &Path, plugin_id: &str) -> PathBuf {
    data_root
        .join("plugins")
        .join("box")
        .join(plugin_id.replace('/', "_"))
}

/// Reads `compiled.key` and `compiled.cwasm` once into memory, verifies `wasm_blake3`,
/// `helper_blake3`, and the `.cwasm` buffer's blake3 digest, and returns `(engine_hash, cwasm)`.
///
/// On a digest mismatch, deletes both cache files and returns `None` so the caller recompiles.
pub fn read_verified_cwasm(
    cache_dir: &Path,
    wasm_blake3: &str,
    helper_blake3: &str,
    digest: &dyn CodeDigest,
) -> Option<(String, Vec<u8>)> {
    let key_path = cache_dir.join(KEY_FILE);
    let cwasm_path = cache_dir.join(CWASM_FILE);
    let key_bytes = fs::read(&key_path).ok()?;
    let key: CompiledKey = serde_json::from_slice(&key_bytes).ok()?;
    if key.wasm_blake3 != wasm_blake3 || key.helper_blake3 != helper_blake3 {
        return None;
    }
    let cwasm = fs::read(&cwasm_path).ok()?;
    if digest.blake3_hex(&cwasm) != key.cwasm_blake3 {
        let _ = fs::remove_file(&cwasm_path);
        let _ = fs::remove_file(&key_path);
        return None;
    }
    Some((key.engine_hash, cwasm))
}

/// Atomically writes `compiled.cwasm` and then `compiled.key` via tmp + rename.
pub fn write_compiled_cache(cache_dir: &Path, key: &CompiledKey, cwasm: &[u8]) -> io::Result<()> {
    fs::create_dir_all(cache_dir)?;
    let cwasm_tmp = cache_dir.join(CWASM_TMP);
    let cwasm_final = cache_dir.join(CWASM_FILE);
    fs::write(&cwasm_tmp, cwasm)?;
    fs::rename(&cwasm_tmp, &cwasm_final)?;

    let key_bytes = serde_json::to_vec(key).map_err(io::Error::other)?;
    let key_tmp = cache_dir.join(KEY_TMP);
    let key_final = cache_dir.join(KEY_FILE);
    fs::write(&key_tmp, &key_bytes)?;
    fs::rename(&key_tmp, &key_final)?;
    Ok(())
}

/// Builds the `FLASHBOX 1\n<len>\n<cwasm>` preamble written to `flash-box run`'s stdin before
/// `start`.
#[must_use]
pub fn build_preamble(cwasm: &[u8]) -> Vec<u8> {
    let header = format!("FLASHBOX 1\n{}\n", cwasm.len());
    let mut out = Vec::with_capacity(header.len() + cwasm.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(cwasm);
    out
}

/// The limits a box helper runs under when its guest may grow to `memory_mib` of linear memory. The
/// helper keeps the code it read from its stdin for the whole run, and Wasmtime copies it into its
/// own executable memory, so the code counts twice at its largest allowed size.
#[must_use]
pub fn box_confinement(memory_mib: usize) -> BoxConfinement {
    BoxConfinement {
        process_memory_bytes: memory_mib
            .saturating_mul(MIB)
            .saturating_add(BOX_CWASM_BYTES.saturating_mul(2))
            .saturating_add(BOX_RUNTIME_BYTES),
    }
}

/// The limits `flash-box compile` runs under. It reads the whole wasm into a buffer that grows by
/// doubling, so up to twice the wasm cap; `Component::from_binary` keeps a compiled image as large as
/// the code cap while `precompile_component` builds its object sections and serializes them into a
/// second buffer of the same size; and the runtime overhead is the run's.
#[must_use]
pub fn compile_confinement() -> BoxConfinement {
    BoxConfinement {
        process_memory_bytes: BOX_WASM_BYTES
            .saturating_mul(2)
            .saturating_add(BOX_CWASM_BYTES.saturating_mul(3))
            .saturating_add(BOX_RUNTIME_BYTES)
            .saturating_add(COMPILER_WORKING_BYTES),
    }
}

/// Builds the [`SpawnSpec`] for `flash-box run`.
#[must_use]
pub fn box_run_spec(
    helper: &Path,
    memory_mib: usize,
    cpu_ms: u64,
    call_cpu_ms: u64,
    engine: &str,
) -> SpawnSpec {
    SpawnSpec {
        program: helper.to_path_buf(),
        args: vec![
            OsString::from("run"),
            OsString::from("--memory-mib"),
            OsString::from(memory_mib.to_string()),
            OsString::from("--cpu-ms"),
            OsString::from(cpu_ms.to_string()),
            OsString::from("--call-cpu-ms"),
            OsString::from(call_cpu_ms.to_string()),
            OsString::from("--engine"),
            OsString::from(engine),
        ],
        cwd: PathBuf::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    struct SimpleDigest;

    impl CodeDigest for SimpleDigest {
        fn blake3_hex(&self, bytes: &[u8]) -> String {
            let sum: u64 = bytes.iter().fold(0u64, |acc, &b| {
                acc.wrapping_mul(31).wrapping_add(u64::from(b))
            });
            format!("{sum:016x}")
        }

        fn blake3_file_hex(&self, path: &Path) -> io::Result<String> {
            Ok(self.blake3_hex(&fs::read(path)?))
        }
    }

    #[test]
    fn cache_verifies_digest_and_deletes_on_flipped_bit() {
        let scratch = Scratch::new("host", "box_cache");
        let dir = box_cache_dir(scratch.path(), "acme/gif");
        let digest = SimpleDigest;
        let cwasm = b"precompiled-bytes".to_vec();
        let key = CompiledKey {
            wasm_blake3: "wasm1".to_owned(),
            helper_blake3: "helper1".to_owned(),
            engine_hash: "0123456789abcdef".to_owned(),
            cwasm_blake3: digest.blake3_hex(&cwasm),
        };
        write_compiled_cache(&dir, &key, &cwasm).unwrap();

        let hit = read_verified_cwasm(&dir, "wasm1", "helper1", &digest).unwrap();
        assert_eq!(hit.0, "0123456789abcdef");
        assert_eq!(hit.1, cwasm);

        // Helper hash mismatch -> miss.
        assert!(read_verified_cwasm(&dir, "wasm1", "helper2", &digest).is_none());

        // Flipped bit in compiled.cwasm -> miss and deletes both files.
        let mut bad = cwasm.clone();
        bad[0] ^= 1;
        fs::write(dir.join(CWASM_FILE), &bad).unwrap();
        assert!(read_verified_cwasm(&dir, "wasm1", "helper1", &digest).is_none());
        assert!(!dir.join(CWASM_FILE).exists());
        assert!(!dir.join(KEY_FILE).exists());
    }

    #[test]
    fn preamble_carries_header_length_and_exact_bytes() {
        let payload = b"hello-cwasm";
        let preamble = build_preamble(payload);
        assert_eq!(preamble, b"FLASHBOX 1\n11\nhello-cwasm");
    }

    #[test]
    fn box_confinement_adds_both_code_copies_and_the_runtime_to_the_guest_memory() {
        assert_eq!(
            box_confinement(32),
            BoxConfinement {
                process_memory_bytes: 224 * 1024 * 1024
            }
        );
        assert_eq!(box_confinement(1).process_memory_bytes, 193 * 1024 * 1024);
    }

    #[test]
    fn parse_sandbox_level_distinguishes_full_partial_and_missing_landlock() {
        assert_eq!(
            parse_sandbox_level(
                "flash-box-sandbox: level=full landlock=fully_enforced seccomp=applied no_new_privs=1 dumpable=0 core=0 nofile=32"
            ),
            Some(BoxSandboxLevel::Full)
        );
        assert_eq!(
            parse_sandbox_level(
                "flash-box-sandbox: level=partial_abi landlock=partially_enforced seccomp=applied"
            ),
            Some(BoxSandboxLevel::PartialAbi)
        );
        assert_eq!(
            parse_sandbox_level(
                "flash-box-sandbox: level=degraded_no_landlock landlock=not_enforced seccomp=applied"
            ),
            Some(BoxSandboxLevel::DegradedNoLandlock)
        );
        assert_eq!(
            parse_sandbox_level("flash-box-sandbox: level=unknown"),
            None
        );
        assert_eq!(parse_sandbox_level("ordinary stderr line"), None);
        assert_eq!(
            parse_sandbox_level_from_stderr(
                "noise\nflash-box-sandbox: level=degraded_no_landlock\n"
            ),
            BoxSandboxLevel::DegradedNoLandlock
        );
        assert_eq!(
            parse_sandbox_level_from_stderr("no report here"),
            BoxSandboxLevel::NotReported
        );
    }
}
