//! The one import allowlist for sandboxed WebAssembly box components.
//!
//! Shared between `flash-box compile` (which refuses anything outside this list), `flash-box run`
//! (which links every served entry by hand and every trap entry as a trap), and `flash build`.

/// How `flash-box run` links an allowlisted component import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportHandling {
    /// Implemented by the helper (`flash:plugin/host`, `wasi:clocks/*`, `wasi:random/*`).
    Served,
    /// Defined as a stub that traps immediately if called at runtime.
    Trap,
}

/// One allowlisted WebAssembly component import interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxImport {
    /// Exact interface identifier including version (e.g. `flash:plugin/host@1.0.0`).
    pub interface: &'static str,
    /// Whether the helper serves or traps calls to this interface.
    pub handling: ImportHandling,
}

/// Every component import interface permitted in a box plugin.
///
/// The WASI 0.2 interfaces come from the `QuickJS` component runtime; anything outside this list
/// (including `jco:node/*`) is refused at compile time.
pub const BOX_IMPORTS: &[BoxImport] = &[
    BoxImport {
        interface: "flash:plugin/host@1.0.0",
        handling: ImportHandling::Served,
    },
    // Clocks (served by the helper using std time).
    BoxImport {
        interface: "wasi:clocks/monotonic-clock@0.2.0",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/monotonic-clock@0.2.3",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/monotonic-clock@0.2.4",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/monotonic-clock@0.2.6",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/monotonic-clock@0.2.12",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/wall-clock@0.2.0",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/wall-clock@0.2.3",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/wall-clock@0.2.4",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/wall-clock@0.2.6",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:clocks/wall-clock@0.2.12",
        handling: ImportHandling::Served,
    },
    // Randomness (served by the helper using the OS CSPRNG).
    BoxImport {
        interface: "wasi:random/random@0.2.0",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/random@0.2.3",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/random@0.2.4",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/random@0.2.6",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/random@0.2.12",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure@0.2.0",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure@0.2.3",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure@0.2.4",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure@0.2.6",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure@0.2.12",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure-seed@0.2.0",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure-seed@0.2.3",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure-seed@0.2.4",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure-seed@0.2.6",
        handling: ImportHandling::Served,
    },
    BoxImport {
        interface: "wasi:random/insecure-seed@0.2.12",
        handling: ImportHandling::Served,
    },
    // Unserved WASI interfaces present in the QuickJS runtime; every call traps.
    BoxImport {
        interface: "wasi:io/error@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/error@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/error@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/error@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/error@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/poll@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/poll@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/poll@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/poll@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/poll@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/streams@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/streams@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/streams@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/streams@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:io/streams@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/environment@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/environment@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/environment@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/environment@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/environment@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/exit@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/exit@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/exit@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/exit@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/exit@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdin@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdin@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdin@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdin@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdin@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdout@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdout@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdout@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdout@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stdout@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stderr@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stderr@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stderr@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stderr@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/stderr@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-input@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-input@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-input@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-input@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-input@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-output@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-output@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-output@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-output@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-output@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdin@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdin@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdin@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdin@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdin@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdout@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdout@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdout@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdout@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stdout@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stderr@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stderr@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stderr@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stderr@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:cli/terminal-stderr@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/types@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/types@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/types@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/types@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/types@0.2.12",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/preopens@0.2.0",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/preopens@0.2.3",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/preopens@0.2.4",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/preopens@0.2.6",
        handling: ImportHandling::Trap,
    },
    BoxImport {
        interface: "wasi:filesystem/preopens@0.2.12",
        handling: ImportHandling::Trap,
    },
];

/// Looks up an import interface name in [`BOX_IMPORTS`].
#[must_use]
pub fn lookup_box_import(interface: &str) -> Option<ImportHandling> {
    BOX_IMPORTS
        .iter()
        .find(|entry| entry.interface == interface)
        .map(|entry| entry.handling)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_host_and_wasi_and_rejects_jco_node() {
        assert_eq!(
            lookup_box_import("flash:plugin/host@1.0.0"),
            Some(ImportHandling::Served)
        );
        assert_eq!(
            lookup_box_import("wasi:random/random@0.2.0"),
            Some(ImportHandling::Served)
        );
        assert_eq!(
            lookup_box_import("wasi:clocks/monotonic-clock@0.2.12"),
            Some(ImportHandling::Served)
        );
        assert_eq!(
            lookup_box_import("wasi:filesystem/types@0.2.0"),
            Some(ImportHandling::Trap)
        );
        assert_eq!(
            lookup_box_import("wasi:cli/environment@0.2.12"),
            Some(ImportHandling::Trap)
        );
        assert_eq!(lookup_box_import("jco:node/fs@0.1.0"), None);
        assert_eq!(lookup_box_import("jco:node/timers@0.1.0"), None);
    }
}
