//! Scheduled & manual password-protected encrypted local `.flashbackup` archives.
//!
//! Uses `ring::pbkdf2` (PBKDF2-HMAC-SHA256, 600,000 iterations) + `ring::aead::CHACHA20_POLY1305`
//! with authenticated metadata AAD. Passphrases are never written to `config.toml` or logs;
//! scheduled-backup passphrases live exclusively in OS Keychain / Credential Manager via
//! [`crate::cloud::HostServices`].

pub mod archive;
pub mod crypto;
pub mod scheduler;
#[cfg(test)]
mod tests;

pub use archive::{
    BackupAiCommand, BackupMetaCounts, BackupNote, BackupPreviewSummary, BackupTask,
    ENCRYPTED_BACKUP_EXT, ENCRYPTED_BACKUP_FORMAT, ENCRYPTED_BACKUP_PREFIX,
    ENCRYPTED_BACKUP_VERSION, EncryptedBackupEnvelope, EncryptedBackupFileInfo,
    EncryptedBackupPayload, MAX_ENCRYPTED_BACKUP_BYTES, list_backups, open_backup_json,
    prune_backups, seal_backup_json, write_backup_atomic,
};
pub use crypto::{
    BACKUP_PASSPHRASE_KEY, DEFAULT_PBKDF2_ITERATIONS, MIN_PASSPHRASE_LEN, MIN_PBKDF2_ITERATIONS,
    delete_saved_passphrase, has_saved_passphrase, load_saved_passphrase, save_passphrase,
};
pub use scheduler::{BackupDueDecision, BackupScheduleState, BackupScheduler, is_backup_due};
