//! Integration and unit tests for Pack-30 Batch 3 (`PACK30_C`):
//! Offline Markdown Table/TOC/Links Formatter (`Scope::MarkdownTools`) and
//! Offline IPv4/IPv6 CIDR Subnet Calculator (`Scope::SubnetCalc`).

use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::markdown_tools::formatter::{
    extract_links, format_table, generate_toc, github_slug,
};
use crate::plugins::subnet_calc::calc::{SubnetResult, compute_ipv4, compute_ipv6, evaluate_query};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack30_c_core(dir: &Path, enabled: bool) -> (Core, Receiver<Event>) {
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
        pack30_c: enabled,
        ..CoreConfig::default()
    })
    .expect("open core");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    text: &str,
    scope: Scope,
) -> (u64, u64, Vec<Row>) {
    let qno = core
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
            if parsed.query_no == qno {
                return (qno, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for results for query_no={qno}");
}

#[test]
fn markdown_table_toc_and_links_work_offline() {
    // Table formatter: CSV with numeric right alignment.
    let table = format_table("Item,Count,Price\nApple,12,$1.50\nBanana,4,$0.75");
    assert!(table.markdown.contains("| Item   | Count | Price |"));
    assert!(table.markdown.contains("---:"));
    assert_eq!(table.item_count, 3);

    // TOC generator: skips code fences and deduplicates repeated heading slugs.
    let doc = "# Overview\n```md\n# Not A Heading\n```\n## Setup\n## Setup\n### Details";
    let toc = generate_toc(doc);
    assert_eq!(toc.item_count, 4);
    assert!(toc.markdown.contains("- [Overview](#overview)"));
    assert!(toc.markdown.contains("  - [Setup](#setup)"));
    assert!(toc.markdown.contains("  - [Setup](#setup-1)"));
    assert!(!toc.markdown.contains("Not A Heading"));
    assert_eq!(github_slug("Hello, World!"), "hello-world");

    // Link extractor: markdown + bare links, duplicate & unsafe flags.
    let md = "See [Docs](https://example.com) and [Bad](javascript:alert(1)) and https://example.com and https://rust-lang.org.";
    let (links, formatted) = extract_links(md);
    assert_eq!(links.len(), 4);
    assert!(links[1].is_unsafe);
    assert!(links[2].is_duplicate);
    assert!(formatted.markdown.contains("[UNSAFE]"));
    assert!(formatted.markdown.contains("[DUPLICATE]"));
    assert_eq!(formatted.warning_count, 2);
}

#[test]
fn subnet_calc_handles_ipv4_rfc3021_32_ipv6_and_membership() {
    let s24 = compute_ipv4(Ipv4Addr::new(192, 168, 1, 42), 24).expect("v4 /24");
    assert_eq!(s24.network, Ipv4Addr::new(192, 168, 1, 0));
    assert_eq!(s24.broadcast, Ipv4Addr::new(192, 168, 1, 255));
    assert_eq!(s24.subnet_mask, Ipv4Addr::new(255, 255, 255, 0));
    assert_eq!(s24.wildcard_mask, Ipv4Addr::new(0, 0, 0, 255));
    assert_eq!(s24.first_usable, Ipv4Addr::new(192, 168, 1, 1));
    assert_eq!(s24.last_usable, Ipv4Addr::new(192, 168, 1, 254));
    assert_eq!(s24.total_addresses, 256);
    assert_eq!(s24.usable_hosts, 254);
    assert_eq!(s24.scope_label, "RFC-1918 Private");
    assert_eq!(
        s24.split_halves,
        Some(("192.168.1.0/25".to_owned(), "192.168.1.128/25".to_owned()))
    );

    // RFC-3021 /31 point-to-point uses both addresses.
    let s31 = compute_ipv4(Ipv4Addr::new(172, 16, 5, 1), 31).expect("v4 /31");
    assert_eq!(s31.first_usable, Ipv4Addr::new(172, 16, 5, 0));
    assert_eq!(s31.last_usable, Ipv4Addr::new(172, 16, 5, 1));
    assert_eq!(s31.usable_hosts, 2);

    // /32 host route.
    let s32 = compute_ipv4(Ipv4Addr::new(100, 64, 1, 9), 32).expect("v4 /32");
    assert_eq!(s32.usable_hosts, 1);
    assert_eq!(s32.scope_label, "CGNAT 100.64/10");
    assert!(s32.split_halves.is_none());

    // IPv6 Documentation prefix.
    let v6 = compute_ipv6("2001:db8::1".parse::<Ipv6Addr>().unwrap(), 64).expect("v6 /64");
    assert_eq!(v6.network, "2001:db8::".parse::<Ipv6Addr>().unwrap());
    assert_eq!(v6.scope_label, "Documentation");

    // Membership checks.
    let inside = evaluate_query("10.0.4.2 in 10.0.0.0/16").expect("inside");
    assert!(matches!(inside, SubnetResult::Membership(m) if m.inside));
    let outside = evaluate_query("10.1.4.2 in 10.0.0.0/16").expect("outside");
    assert!(matches!(outside, SubnetResult::Membership(m) if !m.inside));
}

#[test]
fn pack30_c_core_roundtrip_actions_and_gating() {
    let dir = temp_dir_in("pack30-c", "core-roundtrip");
    let (core, rx) = open_pack30_c_core(&dir.join("data"), true);

    let (q_md, b_md, md_rows) = search_rows(
        &core,
        &rx,
        "table: Name,Score\\nAlice,98\\nBob,87",
        Scope::MarkdownTools,
    );
    assert!(md_rows.len() >= 3);
    let md_copy = core
        .activate(q_md, b_md, 0, Pick::Primary)
        .expect("copy md");
    assert!(matches!(md_copy, Action::CopyText(s) if s.contains("---:") && s.contains("Alice")));

    let (q_sub, b_sub, sub_rows) = search_rows(&core, &rx, "192.168.1.42/24", Scope::SubnetCalc);
    assert_eq!(sub_rows.len(), 3);
    let sub_report = core
        .activate(q_sub, b_sub, 0, Pick::Primary)
        .expect("report");
    assert!(matches!(sub_report, Action::CopyText(s) if s.contains("192.168.1.0/24")));
    let sub_range = core
        .activate(q_sub, b_sub, 0, Pick::Alternate)
        .expect("range");
    assert_eq!(
        sub_range,
        Action::CopyText("192.168.1.1 - 192.168.1.254".to_owned())
    );
    let sub_cidr = core.activate(q_sub, b_sub, 0, Pick::Action3).expect("cidr");
    assert_eq!(sub_cidr, Action::CopyText("192.168.1.0/24".to_owned()));

    // Gated off when pack30_c is false.
    let (off_core, _off_rx) = open_pack30_c_core(&dir.join("off"), false);
    for scope in [Scope::MarkdownTools, Scope::SubnetCalc] {
        let err = off_core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect_err("gated off");
        assert!(matches!(err, Error::InvalidArgument { .. }));
    }
}
