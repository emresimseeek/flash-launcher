//! Store wire types, `PluginId`, `SemVer` 2.0.0 `Version` precedence, index/verdict envelopes and
//! `OpenAPI` schema tests.

use flash_types::store::{
    ApprovalJob, ApprovalJobParts, BlobRef, BundleSummary, CatalogEntry, ED25519_SIGNATURE_BYTES,
    FeedbackState, Finding, FindingParts, INDEX_FORMAT, INDEX_PAYLOAD_TYPE, IndexBody, IndexHead,
    IndexPermissions, IndexPermissionsParts, IndexPlugin, IndexPluginParts, IndexVersion,
    IndexVersionParts, KEY_CERT_PAYLOAD_TYPE, KeyCert, Listing, ListingMedia, OwnRating, OwnReport,
    PLUGIN_ID_PART_BYTES, Platform, PluginId, PluginRatingEntry, QuarantinedEntry, RATINGS_FORMAT,
    RATINGS_SHOWN_MIN, RatingRequest, Report, ReportReason, ReportRequest, RevokeReason,
    RevokedEntry, SIGNED_INDEX_CONTENT_TYPE, STORE_ROOT_KEY, Severity, StageUpdateRequest,
    StoreRatingsFile, StoreTier, SubmissionAccepted, SubmissionKind, SubmissionStage,
    SubmissionState, SubmissionStatus, SubmissionStatusParts, TICKET_BYTES, TicketRequest,
    TicketResponse, ToolchainInfo, ToolchainInfoParts, TrustState, VERDICT_PAYLOAD_TYPE,
    VERSION_MAX_BYTES, VerdictBody, VerdictBodyParts, VerdictOutcome, Version, decode_hex_fixed,
    decode_index_envelope, decode_verdict_envelope, dsse_pae, encode_hex_lower,
    encode_index_envelope, encode_verdict_envelope,
};

#[test]
fn plugin_id_accepts_valid_edges_and_rejects_invalid() {
    let max_part = "a".repeat(PLUGIN_ID_PART_BYTES);
    let max_id = format!("{max_part}/{max_part}");
    for valid in ["a/b", "0/9", "kenny/gif-search", "a-1/b--2", &max_id] {
        let parsed = PluginId::parse(valid).unwrap();
        assert_eq!(parsed.as_str(), valid);
        assert_eq!(parsed.to_string(), valid);
        let (author, name) = valid.split_once('/').unwrap();
        assert_eq!(parsed.author(), author);
        assert_eq!(parsed.name(), name);
        let json = serde_json::to_string(&parsed).unwrap();
        let back: PluginId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, parsed);
    }

    let over_max = "a".repeat(PLUGIN_ID_PART_BYTES + 1);
    let over_author = format!("{over_max}/ok");
    let over_name = format!("ok/{over_max}");
    for invalid in [
        "",
        "no-slash",
        "/name",
        "author/",
        "a/b/c",
        "-a/b",
        "a/-b",
        "Ada/gif",
        "ada/Gif",
        "ada/gif_search",
        "ada/gif.search",
        "ada/gif search",
        &over_author,
        &over_name,
    ] {
        assert!(
            PluginId::parse(invalid).is_err(),
            "expected PluginId rejection for {invalid:?}"
        );
    }
}

#[test]
fn version_orders_semver_2_0_0_example_chain() {
    // Official SemVer 2.0.0 rule 11 precedence chain.
    let chain = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.1",
        "1.1.0",
        "2.0.0",
        "2.1.0",
        "2.1.1",
    ];
    let parsed: Vec<Version> = chain.iter().map(|s| Version::parse(s).unwrap()).collect();
    for pair in parsed.windows(2) {
        assert!(pair[0] < pair[1], "expected {} < {}", pair[0], pair[1]);
        assert!(pair[1] > pair[0], "expected {} > {}", pair[1], pair[0]);
    }
}

#[test]
fn version_handles_prerelease_numeric_and_ascii_edges() {
    // Numeric identifiers always sort below non-numeric identifiers.
    assert!(Version::parse("1.0.0-1").unwrap() < Version::parse("1.0.0-alpha").unwrap());
    assert!(Version::parse("1.0.0-999").unwrap() < Version::parse("1.0.0-0a").unwrap());
    // Leading zero is allowed on alphanumeric identifiers, forbidden on numeric ones.
    assert!(Version::parse("1.0.0-01a").is_ok());
    assert!(Version::parse("1.0.0-01").is_err());
    // Large numeric pre-release identifiers compare numerically without overflow.
    let a = Version::parse("1.0.0-99999999999999999999").unwrap();
    let b = Version::parse("1.0.0-100000000000000000000").unwrap();
    assert!(a < b);

    // Exact 32-byte limit passes; 33 bytes fails.
    let exact_32 = format!("1.0.0-{}", "a".repeat(VERSION_MAX_BYTES - 6));
    assert_eq!(exact_32.len(), VERSION_MAX_BYTES);
    assert!(Version::parse(&exact_32).is_ok());
    let over_32 = format!("{exact_32}a");
    assert!(Version::parse(&over_32).is_err());

    for invalid in [
        "",
        "1",
        "1.0",
        "1.0.0.0",
        "01.0.0",
        "1.01.0",
        "1.0.01",
        "1.0.0+build.1",
        "1.0.0-alpha+001",
        "1.0.0-",
        "1.0.0-alpha..1",
        "1.0.0-.alpha",
        "1.0.0-alpha.",
        "1.0.0-alpha_1",
        "v1.0.0",
        "+1.0.0",
    ] {
        assert!(
            Version::parse(invalid).is_err(),
            "expected Version rejection for {invalid:?}"
        );
    }

    let v = Version::parse("1.2.3-rc.1").unwrap();
    assert_eq!((v.major(), v.minor(), v.patch()), (1, 2, 3));
    assert_eq!(v.prerelease(), Some("rc.1"));
    let json = serde_json::to_string(&v).unwrap();
    assert_eq!(json, r#""1.2.3-rc.1""#);
    assert_eq!(serde_json::from_str::<Version>(&json).unwrap(), v);
}

#[test]
fn report_finding_and_bundle_summary_round_trip() {
    let finding = Finding::new(FindingParts {
        rule: "store/manifest".to_owned(),
        severity: Severity::Error,
        path: "plugin.json".to_owned(),
        line: 4,
        col: 12,
        message: "description is empty".to_owned(),
    });
    let report = Report::new(vec![finding], 1, 0).with_bundle(BundleSummary::new(
        23,
        41_233,
        "9f".repeat(32),
    ));
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("contactedHosts"));
    let decoded: Report = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, report);

    let audit =
        Report::new(Vec::new(), 0, 0).with_contacted_hosts(vec!["api.giphy.com".to_owned()]);
    let audit_json = serde_json::to_string(&audit).unwrap();
    assert!(audit_json.contains("contactedHosts"));
    assert_eq!(serde_json::from_str::<Report>(&audit_json).unwrap(), audit);

    let unknown_sev: Severity = serde_json::from_str(r#""notice""#).unwrap();
    assert_eq!(unknown_sev, Severity::Unknown);
}

#[test]
fn index_schema_and_listing_round_trip_with_unknown_members_and_variants() {
    let hash = "a".repeat(64);
    let body = IndexBody::new(
        1_764_460_800,
        1_765_065_600,
        vec![IndexPlugin::new(IndexPluginParts {
            id: "kenny/gif-search".to_owned(),
            name: "GIF Search".to_owned(),
            description: "Search and copy GIFs.".to_owned(),
            keyword: Some("gif".to_owned()),
            platforms: vec![Platform::Macos, Platform::Windows],
            verified: true,
            unmaintained: false,
            versions: vec![IndexVersion::new(IndexVersionParts {
                version: "1.2.0".to_owned(),
                build: 1,
                api: "1.1".to_owned(),
                package: BlobRef::new(hash.clone(), 1_520_311),
                source: BlobRef::new(hash.clone(), 41_233),
                listing: BlobRef::new(hash.clone(), 3_904),
                network: vec!["api.giphy.com".to_owned()],
                permissions: None,
                rollout_percent: 25,
                listed_at: 1_764_400_000,
            })],
        })],
        vec![RevokedEntry::new(
            "evil/stealer".to_owned(),
            None,
            RevokeReason::Malware,
            1_764_450_000,
        )],
    )
    .with_quarantined(vec![QuarantinedEntry::new(
        "other/flagged".to_owned(),
        1_764_800_000,
    )]);
    assert_eq!(body.format, INDEX_FORMAT);
    let json = serde_json::to_string(&body).unwrap();
    assert!(json.contains("\"rolloutPercent\":25"));
    assert!(json.contains("\"listedAt\":1764400000"));
    assert!(json.contains(r#""quarantined":[{"id":"other/flagged","since":1764800000}]"#));
    assert_eq!(serde_json::from_str::<IndexBody>(&json).unwrap(), body);

    // Forward-compatibility: extra members and newer enum variants decode cleanly.
    let newer = r#"{
        "version": 10,
        "expires": 20,
        "format": 1,
        "extraTop": true,
        "plugins": [{
            "id": "a/b",
            "name": "B",
            "description": "desc",
            "platforms": ["macos", "freebsd"],
            "verified": false,
            "unmaintained": true,
            "extraPlugin": 123,
            "versions": []
        }],
        "revoked": [{
            "id": "c/d",
            "versions": ["1.0.0"],
            "reason": "policy_change",
            "since": 5,
            "extraRevoked": "x"
        }]
    }"#;
    let decoded: IndexBody = serde_json::from_str(newer).unwrap();
    assert_eq!(
        decoded.plugins[0].platforms,
        vec![Platform::Macos, Platform::Unknown]
    );
    assert_eq!(decoded.revoked[0].reason, RevokeReason::Unknown);
    assert_eq!(decoded.quarantined, Vec::new());

    let listing = Listing::new(
        "Initial release.".to_owned(),
        Some("# GIF Search".to_owned()),
        vec![ListingMedia::new(hash, 1500, 950)],
        vec!["api.giphy.com".to_owned()],
    );
    let listing_json = serde_json::to_string(&listing).unwrap();
    assert!(listing_json.contains("\"contactedHosts\""));
    assert_eq!(
        serde_json::from_str::<Listing>(&listing_json).unwrap(),
        listing
    );
}

#[test]
fn dsse_pae_and_envelopes_round_trip_and_reject_tampering() {
    let pae = dsse_pae(VERDICT_PAYLOAD_TYPE, b"{}");
    assert_eq!(pae, b"DSSEv1 34 application/vnd.flash.verdict+json 2 {}");
    assert_ne!(
        dsse_pae(VERDICT_PAYLOAD_TYPE, b"{}"),
        dsse_pae(INDEX_PAYLOAD_TYPE, b"{}")
    );
    assert_ne!(
        dsse_pae(KEY_CERT_PAYLOAD_TYPE, b"{}"),
        dsse_pae(INDEX_PAYLOAD_TYPE, b"{}")
    );
    assert_eq!(
        SIGNED_INDEX_CONTENT_TYPE,
        "application/vnd.flash.signed-index"
    );
    assert_eq!(STORE_ROOT_KEY, None);

    // Hex codec: lowercase only.
    let sig = [0xab_u8; ED25519_SIGNATURE_BYTES];
    let hex = encode_hex_lower(&sig);
    assert_eq!(hex.len(), 128);
    assert_eq!(decode_hex_fixed::<ED25519_SIGNATURE_BYTES>(&hex), Some(sig));
    assert_eq!(
        decode_hex_fixed::<ED25519_SIGNATURE_BYTES>(&hex.to_ascii_uppercase()),
        None
    );

    // Verdict envelope round-trip.
    let body = br#"{"submission":1}"#;
    let verdict_file = encode_verdict_envelope(&sig, body).unwrap();
    let decoded_verdict = decode_verdict_envelope(&verdict_file).unwrap();
    assert_eq!(decoded_verdict.sig, sig);
    assert_eq!(decoded_verdict.body, body);

    // Padded verdict file is rejected.
    let mut padded = verdict_file.clone();
    padded.push(b'\n');
    assert!(decode_verdict_envelope(&padded).is_err());

    // Index envelope round-trip.
    let cert = br#"{"serial":1,"key":"aa","notAfter":999}"#;
    let index = br#"{"version":1,"expires":999}"#;
    let cert_sig = [0x11_u8; ED25519_SIGNATURE_BYTES];
    let index_sig = [0x22_u8; ED25519_SIGNATURE_BYTES];
    let index_file = encode_index_envelope(cert, &cert_sig, &index_sig, index).unwrap();
    let decoded_index = decode_index_envelope(&index_file).unwrap();
    assert_eq!(decoded_index.cert, cert);
    assert_eq!(decoded_index.cert_sig, cert_sig);
    assert_eq!(decoded_index.index_sig, index_sig);
    assert_eq!(decoded_index.index, index);

    // Cross-type envelope confusion is rejected at framing level.
    assert!(decode_verdict_envelope(&index_file).is_err());
    assert!(decode_index_envelope(&verdict_file).is_err());

    // KeyCert denies unknown fields; IndexHead ignores unknown fields.
    let cert_obj = KeyCert::new(1, "00".repeat(32), 1_765_000_000);
    let cert_json = serde_json::to_string(&cert_obj).unwrap();
    assert_eq!(
        serde_json::from_str::<KeyCert>(&cert_json).unwrap(),
        cert_obj
    );
    assert!(
        serde_json::from_str::<KeyCert>(r#"{"serial":1,"key":"aa","notAfter":10,"extra":true}"#)
            .is_err()
    );
    let head: IndexHead =
        serde_json::from_str(r#"{"version":5,"expires":100,"format":1,"plugins":[]}"#).unwrap();
    assert_eq!(head, IndexHead::new(5, 100));

    let trust = TrustState::new(1, 5, "ff".repeat(32));
    assert_eq!(
        serde_json::from_str::<TrustState>(&serde_json::to_string(&trust).unwrap()).unwrap(),
        trust
    );
}

#[test]
fn verdict_submission_and_approval_wire_types_round_trip() {
    let hash = "b".repeat(64);
    let verdict = VerdictBody::new(VerdictBodyParts {
        submission: 42,
        plugin: "kenny/gif-search".to_owned(),
        version: "1.2.0".to_owned(),
        build: 1,
        outcome: VerdictOutcome::Approved,
        findings: Vec::new(),
        source: BlobRef::new(hash.clone(), 1000),
        package: Some(BlobRef::new(hash.clone(), 5000)),
        listing: Some(BlobRef::new(hash.clone(), 300)),
        media: vec![BlobRef::new(hash.clone(), 8000)],
        manifest_sha256: Some(hash.clone()),
        contacted_hosts: vec!["api.giphy.com".to_owned()],
        toolchain: ToolchainInfo::new(ToolchainInfoParts {
            flash: "0.12.3".to_owned(),
            cli: "0.12.3".to_owned(),
            node: "24.22.3".to_owned(),
            typescript: "7.0.2".to_owned(),
            jco: "1.11.0".to_owned(),
            image: "sha256:deadbeef".to_owned(),
        }),
        created_at: 1_764_400_000,
    });
    let verdict_json = serde_json::to_string(&verdict).unwrap();
    assert_eq!(
        serde_json::from_str::<VerdictBody>(&verdict_json).unwrap(),
        verdict
    );

    let accepted = SubmissionAccepted::new(42, SubmissionState::Queued);
    assert_eq!(
        serde_json::to_string(&accepted).unwrap(),
        r#"{"id":42,"state":"queued"}"#
    );

    let status = SubmissionStatus::new(SubmissionStatusParts {
        id: 42,
        state: SubmissionState::Approved,
        stage: Some(SubmissionStage::Packaging),
        findings: Vec::new(),
        version: "1.2.0".to_owned(),
        tier: Some(StoreTier::New),
        listed_from: Some(1_764_486_400),
        message: None,
    });
    let status_json = serde_json::to_string(&status).unwrap();
    assert!(status_json.contains("\"listedFrom\":1764486400"));
    assert_eq!(
        serde_json::from_str::<SubmissionStatus>(&status_json).unwrap(),
        status
    );

    let job = ApprovalJob::new(ApprovalJobParts {
        submission: 42,
        kind: SubmissionKind::Publish,
        plugin: "kenny/gif-search".to_owned(),
        version: "1.2.0".to_owned(),
        source: BlobRef::new(hash, 1000),
        previous_manifest: None,
        catalog: vec![CatalogEntry::new(
            "other/calc".to_owned(),
            "Calc".to_owned(),
            None,
            "Math".to_owned(),
        )],
        toolchain: "sha256:deadbeef".to_owned(),
    });
    let job_json = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<ApprovalJob>(&job_json).unwrap(), job);

    let stage_req = StageUpdateRequest {
        stage: SubmissionStage::Auditing,
    };
    assert_eq!(
        serde_json::to_string(&stage_req).unwrap(),
        r#"{"stage":"auditing"}"#
    );

    // Every enum decodes an unknown value to Unknown.
    assert_eq!(
        serde_json::from_str::<VerdictOutcome>(r#""deferred""#).unwrap(),
        VerdictOutcome::Unknown
    );
    assert_eq!(
        serde_json::from_str::<SubmissionKind>(r#""rescan""#).unwrap(),
        SubmissionKind::Unknown
    );
    assert_eq!(
        serde_json::from_str::<SubmissionState>(r#""cancelled""#).unwrap(),
        SubmissionState::Unknown
    );
    assert_eq!(
        serde_json::from_str::<SubmissionStage>(r#""signing""#).unwrap(),
        SubmissionStage::Unknown
    );
    assert_eq!(
        serde_json::from_str::<StoreTier>(r#""partner""#).unwrap(),
        StoreTier::Unknown
    );
}

#[test]
fn ratings_file_round_trip() {
    assert_eq!(RATINGS_FORMAT, 1);
    assert_eq!(RATINGS_SHOWN_MIN, 3);

    let ratings = StoreRatingsFile::new(vec![PluginRatingEntry::new(
        "kenny/gif-search".to_owned(),
        46,
        128,
    )]);
    let ratings_json = serde_json::to_string(&ratings).unwrap();
    assert_eq!(
        ratings_json,
        r#"{"format":1,"plugins":[{"id":"kenny/gif-search","stars10":46,"count":128}]}"#
    );
    assert_eq!(
        serde_json::from_str::<StoreRatingsFile>(&ratings_json).unwrap(),
        ratings
    );
    // Forward-compatibility: extra members and missing `plugins` decode cleanly.
    let older_or_newer: StoreRatingsFile =
        serde_json::from_str(r#"{"format":1,"extra":true}"#).unwrap();
    assert_eq!(older_or_newer, StoreRatingsFile::new(Vec::new()));
}

#[test]
fn feedback_wire_types_round_trip() {
    assert_eq!(TICKET_BYTES, 256);

    let ticket_req = TicketRequest {
        plugin: "kenny/gif-search".to_owned(),
    };
    let ticket_req_json = serde_json::to_string(&ticket_req).unwrap();
    assert_eq!(ticket_req_json, r#"{"plugin":"kenny/gif-search"}"#);
    assert_eq!(
        serde_json::from_str::<TicketRequest>(&ticket_req_json).unwrap(),
        ticket_req
    );

    let ticket_resp = TicketResponse::new("t1.k1.kenny/gif-search.1764800000.aa.bb".to_owned());
    let ticket_resp_json = serde_json::to_string(&ticket_resp).unwrap();
    assert_eq!(
        ticket_resp_json,
        r#"{"ticket":"t1.k1.kenny/gif-search.1764800000.aa.bb"}"#
    );
    assert_eq!(
        serde_json::from_str::<TicketResponse>(&ticket_resp_json).unwrap(),
        ticket_resp
    );

    let rating_req = RatingRequest {
        stars: 4,
        version: "1.2.0".to_owned(),
        ticket: "t1.k1.kenny/gif-search.1764800000.aa.bb".to_owned(),
    };
    let rating_req_json = serde_json::to_string(&rating_req).unwrap();
    assert_eq!(
        rating_req_json,
        r#"{"stars":4,"version":"1.2.0","ticket":"t1.k1.kenny/gif-search.1764800000.aa.bb"}"#
    );
    assert_eq!(
        serde_json::from_str::<RatingRequest>(&rating_req_json).unwrap(),
        rating_req
    );

    for (reason, wire) in [
        (ReportReason::Malicious, "malicious"),
        (ReportReason::Misleading, "misleading"),
        (ReportReason::Offensive, "offensive"),
        (ReportReason::Legal, "legal"),
        (ReportReason::Broken, "broken"),
    ] {
        assert_eq!(reason.as_str(), wire);
        let json = serde_json::to_string(&reason).unwrap();
        assert_eq!(json, format!(r#""{wire}""#));
        assert_eq!(serde_json::from_str::<ReportReason>(&json).unwrap(), reason);
    }
    assert_eq!(ReportReason::Unknown.as_str(), "unknown");
    assert_eq!(
        serde_json::from_str::<ReportReason>(r#""spam""#).unwrap(),
        ReportReason::Unknown
    );

    let report_with_ticket = ReportRequest {
        reason: ReportReason::Malicious,
        version: "1.2.0".to_owned(),
        ticket: Some("t1.k1.kenny/gif-search.1764800000.aa.bb".to_owned()),
    };
    let report_json = serde_json::to_string(&report_with_ticket).unwrap();
    assert_eq!(
        report_json,
        r#"{"reason":"malicious","version":"1.2.0","ticket":"t1.k1.kenny/gif-search.1764800000.aa.bb"}"#
    );
    assert_eq!(
        serde_json::from_str::<ReportRequest>(&report_json).unwrap(),
        report_with_ticket
    );

    let report_without_ticket = ReportRequest {
        reason: ReportReason::Broken,
        version: "1.2.0".to_owned(),
        ticket: None,
    };
    let no_ticket_json = serde_json::to_string(&report_without_ticket).unwrap();
    assert_eq!(no_ticket_json, r#"{"reason":"broken","version":"1.2.0"}"#);
    assert_eq!(
        serde_json::from_str::<ReportRequest>(&no_ticket_json).unwrap(),
        report_without_ticket
    );

    let state = FeedbackState::new(
        Some(OwnRating::new(5, 1_764_800_100)),
        Some(OwnReport::new(ReportReason::Misleading, 1_764_800_200)),
    );
    let state_json = serde_json::to_string(&state).unwrap();
    assert_eq!(
        state_json,
        r#"{"rating":{"stars":5,"rated_at":1764800100},"report":{"reason":"misleading","reported_at":1764800200}}"#
    );
    assert_eq!(
        serde_json::from_str::<FeedbackState>(&state_json).unwrap(),
        state
    );

    let empty_state = FeedbackState::new(None, None);
    assert_eq!(serde_json::to_string(&empty_state).unwrap(), "{}");
    assert_eq!(
        serde_json::from_str::<FeedbackState>(r#"{"extra":1}"#).unwrap(),
        empty_state
    );
}

#[cfg(feature = "openapi")]
#[test]
fn store_and_bundle_openapi_schemas_omit_unknown_variants() {
    use flash_types::bundle::BundleKind;
    use utoipa::PartialSchema;

    for (name, schema) in [
        (
            "BundleKind",
            serde_json::to_value(BundleKind::schema()).unwrap(),
        ),
        (
            "Severity",
            serde_json::to_value(Severity::schema()).unwrap(),
        ),
        (
            "Platform",
            serde_json::to_value(Platform::schema()).unwrap(),
        ),
        (
            "RevokeReason",
            serde_json::to_value(RevokeReason::schema()).unwrap(),
        ),
        (
            "VerdictOutcome",
            serde_json::to_value(VerdictOutcome::schema()).unwrap(),
        ),
        (
            "SubmissionKind",
            serde_json::to_value(SubmissionKind::schema()).unwrap(),
        ),
        (
            "SubmissionState",
            serde_json::to_value(SubmissionState::schema()).unwrap(),
        ),
        (
            "SubmissionStage",
            serde_json::to_value(SubmissionStage::schema()).unwrap(),
        ),
        (
            "StoreTier",
            serde_json::to_value(StoreTier::schema()).unwrap(),
        ),
        (
            "ReportReason",
            serde_json::to_value(ReportReason::schema()).unwrap(),
        ),
    ] {
        let text = schema.to_string();
        assert!(!text.contains("\"unknown\""), "{name}: {text}");
    }

    let id_schema = serde_json::to_value(PluginId::schema()).unwrap();
    assert_eq!(id_schema["type"], "string", "{id_schema}");
    let version_schema = serde_json::to_value(Version::schema()).unwrap();
    assert_eq!(version_schema["type"], "string", "{version_schema}");
}

#[test]
fn index_version_with_signed_permissions_decodes() {
    let hash = "a".repeat(64);
    let json = format!(
        r#"{{"version":"2.0.0","build":3,"api":"1.10",
            "package":{{"sha256":"{hash}","size":10}},
            "source":{{"sha256":"{hash}","size":11}},
            "listing":{{"sha256":"{hash}","size":12}},
            "network":["api.example.com"],
            "permissions":{{"system":["apps"],"data":["notes:read"],"measure":true,
                "localNetwork":{{"loopback":["127.0.0.1:11434"]}},"camera":["front"]}},
            "rolloutPercent":100,"listedAt":5}}"#
    );
    let decoded: IndexVersion = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.version, "2.0.0");
    assert_eq!(decoded.network, vec!["api.example.com".to_owned()]);
    assert_eq!(
        decoded.permissions,
        Some(IndexPermissions::new(IndexPermissionsParts {
            measure: true,
            loopback: vec!["127.0.0.1:11434".to_owned()],
            system: vec!["apps".to_owned()],
            data: vec!["notes:read".to_owned()],
            ..IndexPermissionsParts::default()
        }))
    );
}

#[test]
fn index_permissions_have_one_spelling_and_skip_empty_members() {
    let unordered = IndexPermissions::new(IndexPermissionsParts {
        system: vec!["windows".to_owned(), "apps".to_owned(), "apps".to_owned()],
        data: vec!["util".to_owned(), "notes:read".to_owned()],
        ..IndexPermissionsParts::default()
    });
    assert_eq!(
        unordered.system,
        vec!["apps".to_owned(), "windows".to_owned()]
    );
    assert_eq!(
        unordered.data,
        vec!["notes:read".to_owned(), "util".to_owned()]
    );
    assert_eq!(
        serde_json::to_string(&unordered).unwrap(),
        r#"{"system":["apps","windows"],"data":["notes:read","util"]}"#
    );
    assert_eq!(
        serde_json::to_string(&IndexPermissions::default()).unwrap(),
        "{}"
    );

    let hash = "a".repeat(64);
    let legacy = IndexVersion::new(IndexVersionParts {
        version: "1.0.0".to_owned(),
        build: 1,
        api: "1.10".to_owned(),
        package: BlobRef::new(hash.clone(), 1),
        source: BlobRef::new(hash.clone(), 1),
        listing: BlobRef::new(hash, 1),
        network: Vec::new(),
        permissions: None,
        rollout_percent: 100,
        listed_at: 1,
    });
    let legacy_json = serde_json::to_string(&legacy).unwrap();
    assert!(!legacy_json.contains("permissions"));
    let mut signed = legacy.clone();
    signed.permissions = Some(unordered);
    let signed_json = serde_json::to_string(&signed).unwrap();
    assert!(signed_json.contains(r#""permissions":{"system":["apps","windows"]"#));
    assert_eq!(
        serde_json::from_str::<IndexVersion>(&signed_json).unwrap(),
        signed
    );
}

#[test]
fn index_version_and_verdict_body_icon_field_is_additive_and_optional() {
    let hash = "c".repeat(64);
    let icon_ref = BlobRef::new("d".repeat(64), 4_096);

    let legacy_version = IndexVersion::new(IndexVersionParts {
        version: "1.0.0".to_owned(),
        build: 1,
        api: "1.0".to_owned(),
        package: BlobRef::new(hash.clone(), 1024),
        source: BlobRef::new(hash.clone(), 512),
        listing: BlobRef::new(hash.clone(), 256),
        network: Vec::new(),
        permissions: None,
        rollout_percent: 100,
        listed_at: 1_764_400_000,
    });
    assert_eq!(legacy_version.icon, None);
    let legacy_version_json = serde_json::to_string(&legacy_version).unwrap();
    assert!(!legacy_version_json.contains("\"icon\""));
    let parsed_legacy_version: IndexVersion = serde_json::from_str(&legacy_version_json).unwrap();
    assert_eq!(parsed_legacy_version.icon, None);
    assert_eq!(parsed_legacy_version, legacy_version);

    let version_with_icon = legacy_version.with_icon(Some(icon_ref.clone()));
    let version_with_icon_json = serde_json::to_string(&version_with_icon).unwrap();
    assert!(version_with_icon_json.contains("\"icon\":{"));
    assert_eq!(
        serde_json::from_str::<IndexVersion>(&version_with_icon_json).unwrap(),
        version_with_icon
    );

    let legacy_verdict = VerdictBody::new(VerdictBodyParts {
        submission: 99,
        plugin: "flash/github".to_owned(),
        version: "1.0.0".to_owned(),
        build: 1,
        outcome: VerdictOutcome::Approved,
        findings: Vec::new(),
        source: BlobRef::new(hash.clone(), 512),
        package: Some(BlobRef::new(hash.clone(), 1024)),
        listing: Some(BlobRef::new(hash.clone(), 256)),
        media: Vec::new(),
        manifest_sha256: Some(hash),
        contacted_hosts: Vec::new(),
        toolchain: ToolchainInfo::new(ToolchainInfoParts {
            flash: "0.3.0".to_owned(),
            cli: "0.3.0".to_owned(),
            node: "24.12.0".to_owned(),
            typescript: "5.8.0".to_owned(),
            jco: "1.11.0".to_owned(),
            image: "sha256:abcd".to_owned(),
        }),
        created_at: 1_764_400_000,
    });
    assert_eq!(legacy_verdict.icon, None);
    let legacy_verdict_json = serde_json::to_string(&legacy_verdict).unwrap();
    assert!(!legacy_verdict_json.contains("\"icon\""));
    let parsed_legacy_verdict: VerdictBody = serde_json::from_str(&legacy_verdict_json).unwrap();
    assert_eq!(parsed_legacy_verdict.icon, None);
    assert_eq!(parsed_legacy_verdict, legacy_verdict);

    let verdict_with_icon = legacy_verdict.with_icon(Some(icon_ref));
    let verdict_with_icon_json = serde_json::to_string(&verdict_with_icon).unwrap();
    assert!(verdict_with_icon_json.contains("\"icon\":{"));
    assert_eq!(
        serde_json::from_str::<VerdictBody>(&verdict_with_icon_json).unwrap(),
        verdict_with_icon
    );
}

#[test]
fn linux_platform_round_trips_and_old_indexes_decode() {
    assert_eq!(Platform::Linux.as_str(), "linux");
    assert_eq!(
        serde_json::to_string(&Platform::Linux).unwrap(),
        "\"linux\""
    );
    assert_eq!(
        serde_json::from_str::<Platform>("\"linux\"").unwrap(),
        Platform::Linux
    );
    let legacy: Vec<Platform> = serde_json::from_str(r#"["macos","windows"]"#).unwrap();
    assert_eq!(legacy, vec![Platform::Macos, Platform::Windows]);
    let future: Vec<Platform> = serde_json::from_str(r#"["linux","freebsd"]"#).unwrap();
    assert_eq!(future, vec![Platform::Linux, Platform::Unknown]);
}
