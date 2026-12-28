//! Hex ids, input rules, identity, non-blocking capture and clipboard settings.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::super::capture::hash_of;
use super::super::test_support::{PNG, fixture, id_of, text_item};
use super::super::{
    ClipItem, ClipKind, FORMAT_RTF, MAX_ID_BYTES, MAX_PATHS, MAX_RICH_BYTES, MAX_TEXT_BYTES, hex,
    parse_hex,
};
use crate::error::ErrorKind;
use crate::test_support::events::Got;
use crate::test_support::records::kind;
use crate::test_support::wait::{notice_barrier, wait_for, wait_until};

#[test]
fn hex_round_trips_and_rejects_anything_else() {
    let hash: [u8; 32] = std::array::from_fn(|i| u8::try_from(i * 7).unwrap());
    let id = hex(&hash);
    assert_eq!(id.len(), 64);
    assert_eq!(parse_hex(&id), Some(hash));
    assert_eq!(parse_hex(&id.to_uppercase()), None);
    assert_eq!(parse_hex(&id[1..]), None);
    assert_eq!(parse_hex(&format!("{}g", &id[1..])), None);
    assert_eq!(parse_hex(""), None);
}

#[test]
fn invalid_clip_items_are_refused_and_keep_nothing() {
    let f = fixture("capture-refused");
    let invalid = |item: ClipItem<'_>| {
        assert_eq!(
            kind(f.core.clipboard_changed(&item)),
            Err(ErrorKind::InvalidArgument),
            "{item:?}"
        );
    };
    let base = text_item("x");
    invalid(ClipItem {
        html: b"<b>",
        kind: ClipKind::Image,
        png: PNG,
        text: "",
        ..base
    });
    invalid(ClipItem {
        rtf: b"{rtf",
        kind: ClipKind::Files,
        paths: &["/a"],
        text: "",
        ..base
    });
    invalid(ClipItem { png: PNG, ..base });
    invalid(ClipItem {
        paths: &["/a"],
        ..base
    });
    invalid(ClipItem {
        kind: ClipKind::Image,
        text: "",
        png: &[],
        ..base
    });
    invalid(ClipItem {
        kind: ClipKind::Image,
        text: "",
        png: b"GIF89a.....",
        ..base
    });
    invalid(ClipItem {
        kind: ClipKind::Image,
        png: PNG,
        ..base
    });
    let many: Vec<&str> = (0..=MAX_PATHS).map(|_| "/a").collect();
    let long = "/".repeat(MAX_ID_BYTES + 1);
    for paths in [
        &[][..],
        &many,
        &[""],
        &[long.as_str()],
        &["/a\nb"],
        &["/a\0"],
    ] {
        invalid(ClipItem {
            kind: ClipKind::Files,
            text: "",
            paths,
            ..base
        });
    }
    invalid(ClipItem {
        kind: ClipKind::Files,
        paths: &["/a"],
        ..base
    });
    let source = "s".repeat(MAX_ID_BYTES + 1);
    invalid(ClipItem {
        source_app: &source,
        ..base
    });
    assert_eq!(ClipKind::from_u32(0), None);
    assert_eq!(ClipKind::from_u32(4), None);
    assert_eq!(f.browse().len(), 0, "nothing invalid was kept");
}

#[test]
fn blank_and_oversized_text_items_are_skipped() {
    let f = fixture("capture-skipped");
    let huge = "x".repeat(MAX_TEXT_BYTES + 1);
    for text in ["", "  \n\t ", huge.as_str()] {
        f.core.clipboard_changed(&text_item(text)).unwrap();
    }
    assert_eq!(f.browse().len(), 0);
}

#[test]
fn copies_from_an_ignored_app_are_skipped() {
    let f = fixture("capture-ignored-app");
    f.core
        .setting_set("clipboard.ignored_apps", "[\"com.example.secret\"]")
        .unwrap();
    f.core
        .clipboard_changed(&ClipItem {
            source_app: "com.example.secret",
            ..text_item("a password")
        })
        .unwrap();
    assert_eq!(f.browse().len(), 0);
}

#[test]
fn an_oversized_rich_format_is_dropped_alone_while_the_text_stays() {
    let f = fixture("capture-oversized-rich");
    let big_html = vec![b'h'; MAX_RICH_BYTES + 1];
    f.copy(&ClipItem {
        html: &big_html,
        rtf: b"{\\rtf1 x}",
        ..text_item("kept with rtf only")
    });
    assert_eq!(f.browse(), ["kept with rtf only"]);
    let clip = f.core.clip_get(&id_of("kept with rtf only")).unwrap();
    assert_eq!(clip.formats, FORMAT_RTF);
    assert!(clip.html_path.is_none());
    assert!(clip.rtf_path.is_some());
}

#[test]
fn identity_is_the_kind_and_the_primary_content() {
    let a = hash_of(ClipKind::Text, "a\nb", &[], &[]);
    let files = hash_of(ClipKind::Files, "", &[], &["a", "b"]);
    assert_ne!(a, files, "the kind tag keeps them apart");
    assert_eq!(files, hash_of(ClipKind::Files, "", &[], &["b", "a"]));
    let f = fixture("capture-identity");
    f.copy(&ClipItem {
        source_app: "com.one",
        ..text_item("same text")
    });
    f.copy(&ClipItem {
        source_app: "com.two",
        html: b"<i>x</i>",
        ..text_item("same text")
    });
    assert_eq!(f.browse(), ["same text"]);
    f.copy(&ClipItem {
        kind: ClipKind::Files,
        text: "",
        paths: &["/x/b.txt", "/x/a.txt"],
        ..text_item("")
    });
    f.copy(&ClipItem {
        kind: ClipKind::Files,
        text: "",
        paths: &["/x/a.txt", "/x/b.txt"],
        ..text_item("")
    });
    assert_eq!(f.browse(), ["b.txt and 1 more", "same text"]);
}

#[test]
fn a_repeat_keeps_copied_at_and_moves_last_used() {
    let f = fixture("capture-repeat");
    f.copy_text("first");
    let first_at = *f.now.lock().unwrap();
    f.copy_text("second");
    f.copy_text("first");
    let again_at = *f.now.lock().unwrap();
    assert_eq!(f.browse(), ["first", "second"]);
    f.flush();
    let clip = f.core.clip_get(&id_of("first")).unwrap();
    assert_eq!((clip.copied_at, clip.last_used_at), (first_at, again_at));
}

#[test]
fn the_mirror_sees_a_copy_before_the_disk_and_a_copy_never_waits() {
    let f = fixture("capture-queued");
    f.copy_text("warm up");
    f.flush();
    let stats = f.core.writer_stats().unwrap();
    stats.delay_ms.store(3000, Ordering::SeqCst);
    f.copy_text("makes the writer sleep");
    // Wait until the writer commits and enters its 3 s pause.
    wait_until("writer to enter delay after second commit", || {
        stats.commits.load(Ordering::SeqCst) >= 2
    });
    let started = Instant::now();
    f.copy_text("queued");
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(f.browse()[0], "queued");
    let reader = flash_store::open_reader(&crate::db_dir(&f.dir)).unwrap();
    let hash = parse_hex(&id_of("queued")).unwrap();
    assert!(
        reader.clip_by_hash(&hash).unwrap().is_none(),
        "not on disk yet"
    );
    // Lifted first: a second 3 s pause after the flush commit would push clip_get past its 5 s
    // wait. clip_get flushes a queued clip itself.
    stats.delay_ms.store(0, Ordering::SeqCst);
    let clip = f.core.clip_get(&id_of("queued")).unwrap();
    assert_eq!(clip.text, "queued");
}

#[cfg(target_os = "linux")]
const DEFAULT_IGNORED: &[&str] = &[
    "org.keepassxc.KeePassXC",
    "Bitwarden",
    "com.bitwarden.desktop",
    "1Password",
];
#[cfg(not(target_os = "linux"))]
const DEFAULT_IGNORED: &[&str] = &["com.apple.Passwords", "com.apple.keychainaccess"];

fn default_ignored_setting() -> String {
    format!("[\"{}\"]", DEFAULT_IGNORED.join("\", \""))
}

#[test]
fn default_ignored_apps_are_password_stores() {
    let f = fixture("settings-default");
    assert_eq!(
        f.core.setting_get("clipboard.ignored_apps").unwrap(),
        default_ignored_setting()
    );
    for source_app in DEFAULT_IGNORED.iter().copied() {
        f.core
            .clipboard_changed(&ClipItem {
                source_app,
                ..text_item("a password")
            })
            .unwrap();
    }
    assert_eq!(
        f.browse().len(),
        0,
        "copies from the default ignored apps are not kept"
    );
    f.copy_text("kept");
    assert_eq!(f.browse(), ["kept"]);
}

#[test]
fn ignored_apps_are_checked_and_apply_live() {
    let f = fixture("settings");
    assert_eq!(
        kind(f.core.setting_set("clipboard.ignored_apps", "[\"\"]")),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind(f.core.setting_set("clipboard.ignored_apps", "5")),
        Err(ErrorKind::InvalidArgument)
    );
    let path = f.dir.join("config.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[clipboard]"));
    let edited = text.replace(
        &format!("# ignored_apps = {}", default_ignored_setting()),
        "ignored_apps = [\"com.hand.edit\"]",
    );
    assert_ne!(edited, text);
    // Only notices posted from here on count.
    let _ = notice_barrier(&f.core, &f.rx);
    std::fs::write(&path, edited).unwrap();
    // The reload publishes the new value before it hands it to the plugin, so the value alone
    // can show early; the section notice comes after the plugin has it.
    wait_for(&f.rx, |g| matches!(g, Got::Settings("clipboard")));
    assert!(
        f.core
            .setting_get("clipboard.ignored_apps")
            .unwrap()
            .contains("com.hand.edit")
    );
    f.core
        .clipboard_changed(&ClipItem {
            source_app: "com.hand.edit",
            ..text_item("hidden")
        })
        .unwrap();
    assert_eq!(f.browse().len(), 0);
}

#[test]
fn otp_uris_and_private_keys_are_never_kept_or_indexed() {
    let f = fixture("capture-secrets");
    let secrets = [
        "otpauth://totp/Bank:me?secret=GEZDGNBVGY3TQOJQ&issuer=Bank",
        "scan this: OTPAUTH://TOTP/x?secret=ABC then done",
        "otpauth-migration://offline?data=CjEKCkhlbGxvId6tvu8",
        "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBg\n-----END PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----\nMHcCAQEEI\n-----END EC PRIVATE KEY-----",
        "key below\n-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----\n",
        "-----BEGIN ENCRYPTED PRIVATE KEY-----\nMIIFHDBOBgkq\n-----END ENCRYPTED PRIVATE KEY-----",
    ];
    for text in secrets {
        f.core.clipboard_changed(&text_item(text)).unwrap();
    }
    f.copy_text("kept after the secrets");
    f.flush();
    assert_eq!(f.browse(), ["kept after the secrets"]);
    let reader = flash_store::open_reader(&crate::db_dir(&f.dir)).unwrap();
    for text in secrets {
        let hash = hash_of(ClipKind::Text, text, &[], &[]);
        assert!(reader.clip_by_hash(&hash).unwrap().is_none(), "{text}");
    }
}

#[test]
fn public_pem_blocks_and_plain_otp_talk_are_kept() {
    let f = fixture("capture-public-pem");
    let kept = [
        "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkq\n-----END PUBLIC KEY-----",
        "-----BEGIN CERTIFICATE-----\nMIIDdzCCAl+g\n-----END CERTIFICATE-----",
        "the otpauth scheme is documented in the key uri format",
    ];
    for text in kept {
        f.copy_text(text);
    }
    f.flush();
    assert_eq!(f.browse().len(), kept.len());
}
