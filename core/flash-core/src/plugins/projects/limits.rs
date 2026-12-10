//! Named limits for the editor projects and Obsidian integrations.

/// Maximum size of any JSON or XML state file read whole (16 MiB), bounding memory on huge or
/// growing files.
pub const MAX_STATE_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Maximum size of the single SQLite value holding a VS Code-family recent list (4 MiB).
pub const MAX_DB_VALUE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum recent entries read per editor source, matching VS Code's own cap.
pub const MAX_ENTRIES_PER_SOURCE: usize = 500;

/// Maximum project rows kept across all sources in one loaded scope.
pub const MAX_PROJECT_ROWS: usize = 2_000;

/// Maximum folders carried in one multi-folder workspace key and `OPEN_IN_APP` action.
pub const MAX_MULTI_FOLDERS: usize = 16;

/// Maximum Obsidian vaults loaded from `obsidian.json`.
pub const MAX_VAULTS: usize = 32;

/// Maximum Obsidian markdown notes kept across all vaults in one loaded scope.
pub const MAX_NOTES: usize = 50_000;

/// Maximum filesystem entries walked per Obsidian load across all vaults (4x `MAX_NOTES` so
/// vaults with attachments still list their notes while bounding RAM).
pub const MAX_VAULT_WALK_ENTRIES: u32 = 200_000;

/// Maximum Create Note tail rows shown for a typed query in the Obsidian scope.
pub const MAX_CREATE_ROWS: usize = 3;

/// Maximum XML element nesting depth allowed by the state-file XML reader.
pub const MAX_XML_DEPTH: usize = 32;

/// Maximum XML elements allowed in one state file.
pub const MAX_XML_ELEMENTS: usize = 100_000;
