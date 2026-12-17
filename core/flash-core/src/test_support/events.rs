//! What a test sees of the core's events: the `Got` view, the sinks that deliver it, and the gate
//! that can hold the search thread inside a callback.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};

use crate::abi::Scope;
use crate::core::{Core, Event, EventSink};
use crate::dangling::DanglingShortcuts;
use crate::error::ErrorKind;
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::wait::EVENT_WAIT;

/// What a test sees of one event.
#[derive(Debug, Clone)]
pub(crate) enum Got {
    Results {
        query_no: u64,
        block_no: u64,
        titles: Vec<String>,
        rows: Vec<Row>,
    },
    Stale,
    Settings(&'static str),
    Error {
        kind: ErrorKind,
        message: String,
        details: String,
    },
    Dangling(crate::DanglingShortcuts),
    PluginAction {
        plugin: String,
        action: crate::action::Action,
    },
    PluginsChanged,
    ProgramDone(crate::abi::ProgramDone),
    SecretReady {
        outcome: crate::abi::SecretOutcome,
        run_id: u64,
        secret: String,
        #[expect(dead_code, reason = "retained for tests inspecting failure messages")]
        message: String,
        kind: crate::abi::SecretKind,
        clear_after_ms: u32,
    },
    VaultState(crate::abi::VaultState),
    #[expect(dead_code, reason = "account events are asserted by cloud tests")]
    AccountChanged(crate::cloud::AccountChange),
    #[expect(
        dead_code,
        reason = "matched in tests that inspect plugin secrets requests"
    )]
    PluginSecretsWanted(String),
    SyncChanged,
    #[expect(dead_code, reason = "matched in tests that inspect form page state")]
    PageState {
        plugin: String,
        page_no: u32,
    },
    #[expect(dead_code, reason = "matched in tests that inspect plugin images")]
    PluginImage {
        plugin: String,
        image_ref: String,
    },
    #[expect(dead_code, reason = "matched in tests that inspect plugin menus")]
    PluginMenuChanged(String),
    #[expect(
        dead_code,
        reason = "OAuth event payload retained for future event assertions"
    )]
    OAuthChanged(String),
    ImageTextWanted(crate::abi::ImageTextRequest),
    CalendarChanged(u32),
    NotesChanged,
    FocusChanged,
    DictationChanged,
    AiChanged,
    McpChanged,
    BrowserBridgeChanged,
    StudioChanged,
    AgentsChanged,
    #[expect(
        dead_code,
        reason = "matched in tests that inspect plugin host RPC calls"
    )]
    PluginHostCall(crate::abi::PluginHostCallRequest),
    #[expect(dead_code, reason = "matched in tests that inspect plugin toasts")]
    PluginToast(crate::core::PluginToastPayload),
}

pub(crate) fn got(event: Event) -> Got {
    match event {
        Event::Results(raw) => {
            let block = read_block(&raw);
            let titles = block.titles();
            Got::Results {
                query_no: block.query_no,
                block_no: block.block_no,
                titles,
                rows: block.rows,
            }
        }
        Event::ResultsStale => Got::Stale,
        Event::SettingsChanged(section) => Got::Settings(section),
        Event::Error(err) => Got::Error {
            kind: err.kind(),
            message: err.to_string(),
            details: err.details(),
        },
        Event::IndexProgress(_) | Event::StoreChanged | Event::StoreNotice(_) => {
            unreachable!("filtered by the sink")
        }
        Event::ShortcutsDanglingChanged(pair) => Got::Dangling(pair),
        Event::PluginAction { plugin, action, .. } => Got::PluginAction { plugin, action },
        Event::PluginsChanged => Got::PluginsChanged,
        Event::ProgramDone(done) => Got::ProgramDone(done),
        Event::SecretReady(ready) => Got::SecretReady {
            outcome: ready.outcome,
            run_id: ready.run_id,
            secret: String::from_utf8_lossy(ready.secret.as_bytes()).into_owned(),
            message: ready.message,
            kind: ready.kind,
            clear_after_ms: ready.clear_after_ms,
        },
        Event::VaultState(state) => Got::VaultState(state),
        Event::AccountChanged(change) => Got::AccountChanged(change),
        Event::PluginSecretsWanted(plugin) => Got::PluginSecretsWanted(plugin),
        Event::SyncChanged => Got::SyncChanged,
        Event::PageState { plugin, page_no } => Got::PageState { plugin, page_no },
        Event::PluginImage { plugin, image_ref } => Got::PluginImage { plugin, image_ref },
        Event::PluginMenuChanged(plugin) => Got::PluginMenuChanged(plugin),
        Event::OAuthChanged(plugin) => Got::OAuthChanged(plugin),
        Event::ImageTextWanted(req) => Got::ImageTextWanted(req),
        Event::CalendarChanged { notices } => Got::CalendarChanged(notices),
        Event::NotesChanged => Got::NotesChanged,
        Event::FocusChanged => Got::FocusChanged,
        Event::DictationChanged => Got::DictationChanged,
        Event::AiChanged => Got::AiChanged,
        Event::McpChanged => Got::McpChanged,
        Event::BrowserBridgeChanged => Got::BrowserBridgeChanged,
        Event::StudioChanged => Got::StudioChanged,
        Event::AgentsChanged => Got::AgentsChanged,
        Event::PluginHostCall(req) => Got::PluginHostCall(req),
        Event::PluginToast(t) => Got::PluginToast(t),
    }
}

pub(crate) fn channel_sink() -> (EventSink, Receiver<Got>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        // The index's start-up progress notice is not what these tests watch; the files tests read it through their own sink.
        if matches!(
            event,
            Event::IndexProgress(_) | Event::StoreChanged | Event::StoreNotice(_)
        ) {
            return;
        }
        let _ = tx.lock().unwrap().send(got(event));
    });
    (sink, rx)
}

/// A sink that records every event and can hold the search thread inside the callback, so
/// notices and pairs pile up behind it.
pub(crate) struct Gate {
    hold: Mutex<bool>,
    released: Condvar,
    // A held callback reports here once it is blocked.
    entered: Mutex<Option<mpsc::Sender<()>>>,
    // A SettingsChanged of this section panics inside the callback (the caught-panic path).
    pub(crate) panic_on: Mutex<Option<&'static str>>,
}

impl Gate {
    fn wait_while_held(&self) {
        let mut is_held = self.hold.lock().unwrap();
        if !*is_held {
            return;
        }
        if let Some(tx) = self.entered.lock().unwrap().take() {
            let _ = tx.send(());
        }
        while *is_held {
            is_held = self.released.wait(is_held).unwrap();
        }
    }
}

pub(crate) fn gated_sink() -> (EventSink, Receiver<Got>, Arc<Gate>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let gate = Arc::new(Gate {
        hold: Mutex::new(false),
        released: Condvar::new(),
        entered: Mutex::new(None),
        panic_on: Mutex::new(None),
    });
    let g = Arc::clone(&gate);
    let sink: EventSink = Arc::new(move |event: Event| {
        if matches!(
            event,
            Event::IndexProgress(_) | Event::StoreChanged | Event::StoreNotice(_)
        ) {
            return;
        }
        match &event {
            Event::Results(_) => g.wait_while_held(),
            Event::SettingsChanged(section) => {
                assert!(
                    *g.panic_on.lock().unwrap() != Some(*section),
                    "test: a callback panic on the search thread"
                );
            }
            _ => {}
        }
        let _ = tx.lock().unwrap().send(got(event));
    });
    (sink, rx, gate)
}

pub(crate) fn danglings(events: &[Got]) -> Vec<DanglingShortcuts> {
    events
        .iter()
        .filter_map(|g| match g {
            Got::Dangling(p) => Some(*p),
            _ => None,
        })
        .collect()
}

/// Holds the search thread inside a results callback until the returned guard's `release`.
pub(crate) fn hold_search_thread(core: &Core, gate: &Arc<Gate>) {
    let (tx, entered) = mpsc::channel();
    *gate.entered.lock().unwrap() = Some(tx);
    *gate.hold.lock().unwrap() = true;
    core.search(&SearchRequest {
        text: "hold",
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    })
    .unwrap();
    entered
        .recv_timeout(EVENT_WAIT)
        .expect("the search thread entered the held callback");
}

pub(crate) fn release(gate: &Arc<Gate>) {
    *gate.hold.lock().unwrap() = false;
    gate.released.notify_all();
}
