//! The dispatcher refuses methods a channel never serves before any provider sees them.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::service::{
    CapDispatcher, LocalNetworkPolicy, NoopFetch, PluginCapPolicy,
};
use flash_plugin_capabilities::system::{SystemCapContext, SystemCapsProvider};
use flash_plugin_protocol::capability::{CapId, CapMethod, CapResponse, ChannelKind};
use flash_plugin_protocol::manifest::SystemPermission;
use flash_plugin_protocol::message::error_code;
use flash_testkit::Scratch;
use serde_json::{Value, json};

const REPLY_WAIT: Duration = Duration::from_secs(5);

/// Answers every call and remembers which methods reached it.
#[derive(Default)]
struct RecordingProvider {
    calls: Mutex<Vec<CapMethod>>,
}

impl SystemCapsProvider for RecordingProvider {
    fn call(
        &self,
        _ctx: &SystemCapContext<'_>,
        method: CapMethod,
        _params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(method);
        }
        Ok(json!({}))
    }
}

fn open_with(
    channel: ChannelKind,
    scratch: &Scratch,
) -> (Result<CapResponse, mpsc::RecvTimeoutError>, Vec<CapMethod>) {
    let provider = Arc::new(RecordingProvider::default());
    let dispatcher = CapDispatcher::new(Arc::new(NoopFetch));
    dispatcher.set_system_provider(Arc::clone(&provider) as Arc<dyn SystemCapsProvider>);
    dispatcher.register_plugin(PluginCapPolicy {
        id: "acme/opener".to_owned(),
        channel,
        declared_hosts: Vec::new(),
        local_network: LocalNetworkPolicy::default(),
        system_permissions: HashSet::from([SystemPermission::Apps]),
        data_permissions: HashSet::new(),
        allow_measure: false,
        data_dir: scratch.path().join("data"),
        state_dir: scratch.path().join("state"),
    });
    let (tx, rx) = mpsc::channel();
    dispatcher.handle(
        "acme/opener",
        CapId(1),
        CapMethod::AppsOpenWith,
        Some(r#"{"target":"https://example.com/","appId":"com.example.app"}"#.to_owned()),
        Arc::new(move |resp| {
            let _ = tx.send(resp);
        }),
    );
    let resp = rx.recv_timeout(REPLY_WAIT);
    let calls = match provider.calls.lock() {
        Ok(calls) => calls.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    (resp, calls)
}

#[test]
fn box_plugin_apps_open_with_is_refused_before_the_provider() {
    let scratch = Scratch::new("cap", "channel-box-open-with");
    let (resp, calls) = open_with(ChannelKind::Box, &scratch);
    let err = resp.unwrap().error.unwrap();
    assert_eq!(err.code, error_code::DENIED);
    assert_eq!(err.message, "capability not allowed on this channel");
    assert_eq!(calls, Vec::new());
}

#[test]
fn local_plugin_apps_open_with_reaches_the_provider() {
    let scratch = Scratch::new("cap", "channel-local-open-with");
    let (resp, calls) = open_with(ChannelKind::Local, &scratch);
    assert_eq!(resp.unwrap().error, None);
    assert_eq!(calls, vec![CapMethod::AppsOpenWith]);
}

#[test]
fn apps_open_with_is_the_only_apps_method_kept_off_the_box() {
    assert!(!CapMethod::AppsOpenWith.allowed_on(ChannelKind::Box));
    assert!(CapMethod::AppsOpenWith.allowed_on(ChannelKind::Local));
    assert!(CapMethod::AppsList.allowed_on(ChannelKind::Box));
    assert!(CapMethod::FilesPick.allowed_on(ChannelKind::Box));
    assert!(CapMethod::CommandLaunch.allowed_on(ChannelKind::Box));
}
