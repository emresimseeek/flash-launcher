//! Which quicklink targets a sandboxed plugin may set through `quicklinks.add` and
//! `quicklinks.update`, against the same calls from a local plugin.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use flash_plugin_capabilities::system::{HandleTable, SystemCapContext};
use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use flash_plugin_protocol::message::error_code;

use super::data_caps::{DataCapsRefs, call_data_cap};
use super::data_caps_tests::make_test_refs;
use super::host_rpc::PluginHostRpc;
use crate::abi::QUICKLINK_OPENS_IN_DEFAULT;
use crate::clock::CoreClock;
use crate::plugins::quicklinks::QuicklinkInput;

const NON_HTTPS_TEMPLATES: [&str; 5] = [
    "file:///C:/x.bat",
    "C:/x.bat",
    "search-ms:query=x",
    "http://example.com/{query}",
    "https:",
];

struct Fixture {
    refs: DataCapsRefs,
    rpc: PluginHostRpc,
    handles: Arc<HandleTable>,
    dir: std::path::PathBuf,
    marks: Arc<AtomicUsize>,
}

impl Fixture {
    fn new() -> Self {
        let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
        let marks = Arc::new(AtomicUsize::new(0));
        let refs = make_test_refs(Arc::clone(&clock), &marks);
        let rpc = PluginHostRpc::new(Arc::clone(&refs.search), clock);
        Self {
            refs,
            rpc,
            handles: Arc::new(HandleTable::new()),
            dir: std::env::temp_dir(),
            marks,
        }
    }

    fn call(
        &self,
        channel: ChannelKind,
        method: CapMethod,
        params: &str,
    ) -> Result<serde_json::Value, flash_plugin_capabilities::CapError> {
        let ctx = SystemCapContext {
            plugin_id: "me/quicklinks",
            channel,
            data_dir: &self.dir,
            handles: &self.handles,
            can_launch_external: false,
        };
        call_data_cap(&self.refs, &self.rpc, &ctx, method, Some(params))
    }

    fn templates(&self) -> Vec<String> {
        self.refs
            .quicklinks
            .as_deref()
            .expect("quicklinks plugin")
            .list()
            .into_iter()
            .map(|q| q.url_template)
            .collect()
    }

    fn seed(&self, link: &str, open_with: &str) -> i64 {
        self.refs
            .quicklinks
            .as_deref()
            .expect("quicklinks plugin")
            .put(
                QuicklinkInput {
                    id: 0,
                    name: "Seeded",
                    link,
                    open_with,
                    tags: "",
                    opens_in: QUICKLINK_OPENS_IN_DEFAULT,
                    prefer_existing_tab: false,
                },
                std::iter::empty(),
                |_ops| Ok(()),
            )
            .expect("seed quicklink")
    }
}

fn add_params(template: &str) -> String {
    serde_json::json!({ "name": "Link", "urlTemplate": template }).to_string()
}

fn update_params(id: i64, template: &str) -> String {
    serde_json::json!({ "id": id, "name": "Link", "urlTemplate": template }).to_string()
}

#[test]
fn box_quicklinks_add_refuses_every_non_https_template_before_any_write() {
    let fx = Fixture::new();
    for template in NON_HTTPS_TEMPLATES {
        let err = fx
            .call(
                ChannelKind::Box,
                CapMethod::QuicklinksAdd,
                &add_params(template),
            )
            .expect_err(template);
        assert_eq!(err.code, error_code::DENIED, "{template}");
    }
    assert_eq!(fx.marks.load(Ordering::Relaxed), 0);
    assert_eq!(fx.templates(), Vec::<String>::new());
}

#[test]
fn box_quicklinks_add_keeps_an_https_template() {
    let fx = Fixture::new();
    let added = fx
        .call(
            ChannelKind::Box,
            CapMethod::QuicklinksAdd,
            &add_params("HTTPS://example.com/{query}"),
        )
        .expect("https add");
    assert_eq!(added["id"], 1);
    assert_eq!(fx.templates(), vec!["HTTPS://example.com/{query}"]);
}

#[test]
fn local_quicklinks_add_still_takes_other_schemes() {
    let fx = Fixture::new();
    fx.call(
        ChannelKind::Local,
        CapMethod::QuicklinksAdd,
        &add_params("file:///C:/x.bat"),
    )
    .expect("local file add");
    assert_eq!(fx.templates(), vec!["file:///C:/x.bat"]);
}

#[test]
fn box_quicklinks_update_refuses_a_non_https_template() {
    let fx = Fixture::new();
    let id = fx.seed("https://github.com/{query}", "");
    for template in NON_HTTPS_TEMPLATES {
        let err = fx
            .call(
                ChannelKind::Box,
                CapMethod::QuicklinksUpdate,
                &update_params(id, template),
            )
            .expect_err(template);
        assert_eq!(err.code, error_code::DENIED, "{template}");
    }
    assert_eq!(fx.marks.load(Ordering::Relaxed), 0);
    assert_eq!(fx.templates(), vec!["https://github.com/{query}"]);
}

#[test]
fn box_quicklinks_update_refuses_a_link_that_opens_with_an_app() {
    let fx = Fixture::new();
    let id = fx.seed("https://github.com/{query}", "com.example.terminal");
    let err = fx
        .call(
            ChannelKind::Box,
            CapMethod::QuicklinksUpdate,
            &update_params(id, "https://example.com/{query}"),
        )
        .expect_err("open-with retarget");
    assert_eq!(err.code, error_code::DENIED);
    assert_eq!(fx.marks.load(Ordering::Relaxed), 0);
    assert_eq!(fx.templates(), vec!["https://github.com/{query}"]);
}

#[test]
fn box_quicklinks_update_retargets_a_plain_link_to_https() {
    let fx = Fixture::new();
    let id = fx.seed("https://github.com/{query}", "");
    fx.call(
        ChannelKind::Box,
        CapMethod::QuicklinksUpdate,
        &update_params(id, "https://example.com/{query}"),
    )
    .expect("https update");
    assert_eq!(fx.marks.load(Ordering::Relaxed), 1);
    assert_eq!(fx.templates(), vec!["https://example.com/{query}"]);
}

#[test]
fn local_quicklinks_update_still_retargets_a_link_that_opens_with_an_app() {
    let fx = Fixture::new();
    let id = fx.seed("https://github.com/{query}", "com.example.terminal");
    fx.call(
        ChannelKind::Local,
        CapMethod::QuicklinksUpdate,
        &update_params(id, "file:///C:/x.bat"),
    )
    .expect("local update");
    assert_eq!(fx.templates(), vec!["file:///C:/x.bat"]);
}
