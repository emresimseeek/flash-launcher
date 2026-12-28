//! Comprehensive unit and integration tests for Pack-36 Batch 5 (`PACK36_E`):
//! App Leftover & Data Inspector and Local X.509 PEM/DER Certificate Inspector.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, PluginId, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::app_leftovers::scanner::{AppDataRoot, AppDataStatus, scan_app_leftovers};
use crate::plugins::cert_inspector::parser::{
    CertValidityStatus, PRIVATE_KEY_WARNING, contains_private_key, inspect_cert_bytes,
    inspect_cert_file,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack36_e_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().expect("lock").send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack36_e: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search");
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        if let Ok(Event::Results(block)) = rx.recv_timeout(remain) {
            let parsed = read_block(&block);
            if parsed.query_no == q {
                return (q, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for query {q}");
}

fn der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if value.len() < 128 {
        out.push(u8::try_from(value.len()).unwrap_or(0));
    } else if value.len() < 256 {
        out.push(0x81);
        out.push(u8::try_from(value.len()).unwrap_or(0));
    } else {
        out.push(0x82);
        let len16 = u16::try_from(value.len()).unwrap_or(0);
        out.extend_from_slice(&len16.to_be_bytes());
    }
    out.extend_from_slice(value);
    out
}

fn der_name(cn: &str, org: &str) -> Vec<u8> {
    let mut cn_atv = der_tlv(0x06, &[0x55, 0x04, 0x03]);
    cn_atv.extend(der_tlv(0x0C, cn.as_bytes()));
    let cn_set = der_tlv(0x31, &der_tlv(0x30, &cn_atv));

    let mut org_atv = der_tlv(0x06, &[0x55, 0x04, 0x0A]);
    org_atv.extend(der_tlv(0x0C, org.as_bytes()));
    let org_set = der_tlv(0x31, &der_tlv(0x30, &org_atv));

    let mut body = Vec::new();
    body.extend(cn_set);
    body.extend(org_set);
    der_tlv(0x30, &body)
}

fn build_synthetic_x509_der(
    subject_cn: &str,
    issuer_cn: &str,
    not_before_utc: &str,
    not_after_utc: &str,
    san_dns: &[&str],
) -> Vec<u8> {
    let mut tbs = Vec::new();
    // [0] v3 (2)
    tbs.extend(der_tlv(0xA0, &der_tlv(0x02, &[0x02])));
    // Serial number
    tbs.extend(der_tlv(0x02, &[0x01, 0xAB, 0xCD]));
    // Signature algorithm (dummy OID)
    tbs.extend(der_tlv(0x30, &der_tlv(0x06, &[0x2A, 0x86, 0x48])));
    // Issuer
    tbs.extend(der_name(issuer_cn, "Flash Test CA"));
    // Validity
    let mut val = der_tlv(0x17, not_before_utc.as_bytes());
    val.extend(der_tlv(0x17, not_after_utc.as_bytes()));
    tbs.extend(der_tlv(0x30, &val));
    // Subject
    tbs.extend(der_name(subject_cn, "Flash Local"));
    // SubjectPublicKeyInfo (dummy)
    tbs.extend(der_tlv(0x30, &der_tlv(0x03, &[0x00, 0x01, 0x02])));

    // [3] Extensions with subjectAltName (SAN)
    if !san_dns.is_empty() {
        let mut names = Vec::new();
        for dns in san_dns {
            names.extend(der_tlv(0x82, dns.as_bytes()));
        }
        let san_octets = der_tlv(0x04, &der_tlv(0x30, &names));
        let mut ext_body = der_tlv(0x06, &[0x55, 0x1D, 0x11]);
        ext_body.extend(san_octets);
        let ext_seq = der_tlv(0x30, &der_tlv(0x30, &ext_body));
        tbs.extend(der_tlv(0xA3, &ext_seq));
    }

    let mut cert_body = der_tlv(0x30, &tbs);
    cert_body.extend(der_tlv(0x30, &der_tlv(0x06, &[0x2A, 0x86, 0x48])));
    cert_body.extend(der_tlv(0x03, &[0x00, 0xDE, 0xAD]));
    der_tlv(0x30, &cert_body)
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn app_leftovers_scanner_classifies_orphaned_vs_active_and_sums_sizes() {
    let dir = temp_dir_in("pack36e", "leftovers");
    let active_dir = dir.join("ActiveApp");
    let orphan_dir = dir.join("OldDeletedApp");
    let _ = fs::create_dir_all(&active_dir);
    let _ = fs::create_dir_all(&orphan_dir);
    let _ = fs::write(active_dir.join("db.bin"), vec![1u8; 1024]);
    let _ = fs::write(orphan_dir.join("cache.bin"), vec![2u8; 4096]);

    let mut installed = HashSet::new();
    installed.insert("activeapp".to_owned());

    let report = scan_app_leftovers(
        &[AppDataRoot {
            path: dir,
            label: "TestAppData".to_owned(),
        }],
        &installed,
    );

    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.orphaned_count, 1);
    assert_eq!(report.orphaned_bytes, 4096);
    assert_eq!(report.entries[0].name, "OldDeletedApp");
    assert_eq!(report.entries[0].status, AppDataStatus::OrphanedLeftover);
    assert_eq!(report.entries[1].name, "ActiveApp");
    assert_eq!(report.entries[1].status, AppDataStatus::ActiveAppData);
}

#[test]
fn cert_inspector_parses_pem_der_san_validity_and_redacts_private_keys() {
    let der = build_synthetic_x509_der(
        "dev.flash.local",
        "Flash Root CA",
        "260101000000Z",
        "300101000000Z",
        &["dev.flash.local", "api.flash.local"],
    );
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        encode_base64(&der)
    );

    let parsed = inspect_cert_bytes(pem.as_bytes()).expect("pem parses");
    assert!(parsed.subject.contains("dev.flash.local"));
    assert!(parsed.issuer.contains("Flash Root CA"));
    assert_eq!(parsed.serial_hex, "01:AB:CD");
    assert_eq!(parsed.san_dns, vec!["dev.flash.local", "api.flash.local"]);
    assert_eq!(parsed.sha256_fingerprint.split(':').count(), 32);
    assert!(!parsed.private_key_redacted);
    assert!(matches!(
        parsed.validity_status(1_767_225_600),
        CertValidityStatus::Valid(_)
    ));
    assert!(matches!(
        parsed.validity_status(2_000_000_000),
        CertValidityStatus::Expired
    ));

    // Combined cert + private key sets private_key_redacted and never leaks key bytes.
    let combined = format!(
        "{pem}\n-----BEGIN PRIVATE KEY-----\nSECRET_KEY_MATERIAL\n-----END PRIVATE KEY-----\n"
    );
    assert!(contains_private_key(&combined));
    let parsed_combined = inspect_cert_bytes(combined.as_bytes()).expect("combined parses");
    assert!(parsed_combined.private_key_redacted);

    // Pure private key input is rejected with PRIVATE_KEY_WARNING.
    let key_only =
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----";
    assert_eq!(
        inspect_cert_bytes(key_only.as_bytes()).unwrap_err(),
        PRIVATE_KEY_WARNING
    );
}

#[test]
fn pack36_e_scopes_roundtrip_and_gating() {
    let dir = temp_dir_in("pack36e", "core");
    let appdata = dir.join("appdata");
    let orphan = appdata.join("GhostTool");
    let _ = fs::create_dir_all(&orphan);
    let _ = fs::write(orphan.join("junk.dat"), b"1234567890");

    let cert_path = dir.join("local.pem");
    let der = build_synthetic_x509_der(
        "flash.internal",
        "Flash CA",
        "260101000000Z",
        "300101000000Z",
        &["flash.internal"],
    );
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        encode_base64(&der)
    );
    let _ = fs::write(&cert_path, &pem);
    assert!(inspect_cert_file(&cert_path).is_ok());

    let (core, rx) = open_pack36_e_core(&dir.join("data"), true);
    if let Some(st) = core.app_leftovers_state() {
        st.set_test_overrides(
            vec![AppDataRoot {
                path: appdata,
                label: "LocalAppData".to_owned(),
            }],
            HashSet::new(),
        );
    }

    if cfg!(target_os = "linux") {
        let res = core.search(&SearchRequest {
            text: "",
            scope: Scope::AppLeftovers,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        });
        assert!(matches!(res, Err(Error::InvalidArgument { what: "scope" })));
    } else {
        let (q1, b1, rows1) = search_rows(&core, &rx, Scope::AppLeftovers, "");
        assert!(rows1.len() >= 2);
        let act1 = core
            .activate(q1, b1, 0, Pick::Primary)
            .expect("copy leftover report");
        assert!(matches!(act1, Action::CopyText(ref s) if s.contains("GhostTool")));
    }

    let (q2, b2, rows2) = search_rows(
        &core,
        &rx,
        Scope::CertInspector,
        &cert_path.display().to_string(),
    );
    assert!(rows2.len() >= 4);
    let act2 = core
        .activate(q2, b2, 0, Pick::Primary)
        .expect("copy cert summary");
    assert!(matches!(act2, Action::CopyText(ref s) if s.contains("flash.internal")));

    assert_eq!(PluginId::APP_LEFTOVERS, 88);
    assert_eq!(PluginId::CERT_INSPECTOR, 89);

    let (off_core, _off_rx) = open_pack36_e_core(&dir.join("off"), false);
    for scope in [Scope::AppLeftovers, Scope::CertInspector] {
        let res = off_core.search(&SearchRequest {
            text: "",
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        });
        assert!(matches!(res, Err(Error::InvalidArgument { what: "scope" })));
    }
}
