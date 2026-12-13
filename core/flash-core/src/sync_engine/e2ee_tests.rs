//! Hermetic unit tests for Cloud Sync Client-Side E2EE.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::cloud::{HostServices, HostStatus, SecretReadResult};

use super::e2ee::{
    E2eeError, E2eeMasterKey, delete_master_key, e2ee_known_digest, is_e2ee_envelope,
    load_master_key, store_master_key,
};

#[derive(Default)]
struct FakeKeychain {
    map: Mutex<HashMap<String, Vec<u8>>>,
}

impl HostServices for FakeKeychain {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        match self.map.lock().unwrap().get(key) {
            Some(v) => SecretReadResult::Found(v.clone()),
            None => SecretReadResult::NotFound,
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        self.map
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        self.map.lock().unwrap().remove(key);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(String::new())
    }
}

#[test]
fn recovery_key_roundtrip_and_checksum_validation() {
    let key = E2eeMasterKey::generate().unwrap();
    let rk = key.to_recovery_key();
    assert!(rk.as_str().starts_with("FLSH-"));

    let restored = E2eeMasterKey::from_recovery_key(rk.as_str()).unwrap();
    assert_eq!(restored.kid(), key.kid());
    assert_eq!(restored.as_bytes(), key.as_bytes());

    // Lowercase and FLASH- prefix are also accepted.
    let alt = rk
        .as_str()
        .replacen("FLSH-", "flash-", 1)
        .to_ascii_lowercase();
    let restored_alt = E2eeMasterKey::from_recovery_key(&alt).unwrap();
    assert_eq!(restored_alt.kid(), key.kid());

    // Corrupted checksum character is rejected.
    let mut chars: Vec<char> = rk.as_str().chars().collect();
    let last = chars.len() - 2;
    chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
    let bad: String = chars.into_iter().collect();
    assert_eq!(
        E2eeMasterKey::from_recovery_key(&bad).unwrap_err(),
        E2eeError::InvalidOrCorrupted
    );
}

#[test]
fn record_encrypt_decrypt_roundtrip_and_aad_binding() {
    let key = E2eeMasterKey::generate().unwrap();
    let other_key = E2eeMasterKey::generate().unwrap();
    let item_key = "snippet/abc123";
    let plaintext = r#"{"name":"Sig","text":"Super secret snippet body"}"#;

    let sealed = key.encrypt_record(item_key, plaintext).unwrap();
    assert!(is_e2ee_envelope(&sealed));
    assert!(!sealed.contains("Super secret snippet body"));

    let decrypted = key.decrypt_record(item_key, &sealed).unwrap();
    assert_eq!(decrypted, plaintext);

    // Wrong key fails with KeyMismatch.
    assert_eq!(
        other_key.decrypt_record(item_key, &sealed).unwrap_err(),
        E2eeError::KeyMismatch
    );

    // Cross-item-key swap fails AAD verification.
    assert_eq!(
        key.decrypt_record("snippet/other999", &sealed).unwrap_err(),
        E2eeError::InvalidOrCorrupted
    );

    // Base revision is bound in AAD so tampering base_rev in the envelope fails authentication.
    let bound = key
        .encrypt_record_with_base(item_key, plaintext, Some(7))
        .unwrap();
    let (dec_bound, base_rev) = key.decrypt_record_with_meta(item_key, &bound).unwrap();
    assert_eq!(dec_bound, plaintext);
    assert_eq!(base_rev, Some(7));
    let tampered = bound.replace("\"base_rev\":7", "\"base_rev\":8");
    assert_eq!(
        key.decrypt_record_with_meta(item_key, &tampered)
            .unwrap_err(),
        E2eeError::InvalidOrCorrupted
    );
}

#[test]
fn keychain_store_load_delete_and_known_digest() {
    let host: Arc<dyn HostServices> = Arc::new(FakeKeychain::default());
    let origin = Some("https://api.flashlauncher.app");
    assert!(load_master_key(&host, origin).unwrap().is_none());

    let key = E2eeMasterKey::generate().unwrap();
    store_master_key(&host, origin, &key).unwrap();

    let loaded = load_master_key(&host, origin).unwrap().unwrap();
    assert_eq!(loaded.kid(), key.kid());
    assert_eq!(loaded.as_bytes(), key.as_bytes());

    let d1 = e2ee_known_digest(key.kid(), "plain");
    let d2 = e2ee_known_digest(key.kid(), "plain");
    let d3 = e2ee_known_digest("00000000", "plain");
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);

    delete_master_key(&host, origin).unwrap();
    assert!(load_master_key(&host, origin).unwrap().is_none());
}
