//! Test doubles (fake plugins and views) and thread-aware event capture for search tests.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_search::{Hit, KeySet, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, RecordKind};
use crate::action::Action;
use crate::core::{Core, Event, EventSink};
use crate::error::Error;
use crate::notice::Notice;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::test_support::block::read_block;
use crate::test_support::query::req;
use crate::test_support::wait::{EVENT_WAIT, FLUSH_WAIT, NOTICE_BARRIER_SECTION};

/// What a search-thread test sees of one event, including the thread name that fired it.
#[derive(Debug, Clone)]
pub(crate) enum SearchEvent {
    Results {
        query_no: u64,
        block_no: u64,
        titles: Vec<String>,
        plugins: Vec<u16>,
        thread: String,
    },
    Stale {
        thread: String,
    },
    Settings(&'static str),
    Error,
}

fn thread_name() -> String {
    thread::current().name().unwrap_or("").to_owned()
}

pub(crate) fn search_channel_sink() -> (EventSink, Receiver<SearchEvent>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        let got = match event {
            Event::Results(raw) => {
                let block = read_block(&raw);
                let titles = block.titles();
                let plugins = block.rows.iter().map(|r| r.plugin).collect();
                SearchEvent::Results {
                    query_no: block.query_no,
                    block_no: block.block_no,
                    titles,
                    plugins,
                    thread: thread_name(),
                }
            }
            Event::ResultsStale => SearchEvent::Stale {
                thread: thread_name(),
            },
            Event::SettingsChanged(section) => SearchEvent::Settings(section),
            Event::Error(_) => SearchEvent::Error,
            Event::IndexProgress(_)
            | Event::ShortcutsDanglingChanged(_)
            | Event::PluginAction { .. }
            | Event::PluginsChanged
            | Event::ProgramDone(_)
            | Event::SecretReady(_)
            | Event::VaultState(_)
            | Event::AccountChanged(_)
            | Event::PluginSecretsWanted(_)
            | Event::SyncChanged
            | Event::StoreChanged
            | Event::StoreNotice(_)
            | Event::PageState { .. }
            | Event::PluginImage { .. }
            | Event::PluginMenuChanged(_)
            | Event::OAuthChanged(_)
            | Event::ImageTextWanted(_)
            | Event::CalendarChanged { .. }
            | Event::NotesChanged
            | Event::FocusChanged
            | Event::DictationChanged
            | Event::AiChanged
            | Event::McpChanged
            | Event::BrowserBridgeChanged
            | Event::StudioChanged
            | Event::AgentsChanged
            | Event::PluginHostCall(_)
            | Event::PluginToast(_) => return,
        };
        let _ = tx.lock().unwrap().send(got);
    });
    (sink, rx)
}

/// Waits for the next block of `query_no` and returns its block number, titles and plugin ids.
pub(crate) fn block_for(rx: &Receiver<SearchEvent>, query_no: u64) -> (u64, Vec<String>, Vec<u16>) {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(SearchEvent::Results {
                query_no: n,
                block_no,
                titles,
                plugins,
                ..
            }) if n == query_no => return (block_no, titles, plugins),
            Ok(_) => {}
            Err(e) => panic!("no results for query {query_no}: {e}"),
        }
    }
}

/// Waits for the results of `query_no`, skipping other events.
pub(crate) fn results_for(rx: &Receiver<SearchEvent>, query_no: u64) -> (Vec<String>, Vec<u16>) {
    let (_, titles, plugins) = block_for(rx, query_no);
    (titles, plugins)
}

pub(crate) fn wait_stale(rx: &Receiver<SearchEvent>) -> String {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(SearchEvent::Stale { thread }) => return thread,
            Ok(_) => {}
            Err(e) => panic!("no stale event: {e}"),
        }
    }
}

/// Posts a marker notice after a running query has started and collects events until it arrives.
pub(crate) fn search_notice_barrier(core: &Core, rx: &Receiver<SearchEvent>) -> Vec<SearchEvent> {
    core.test_post(Notice::SettingsChanged(NOTICE_BARRIER_SECTION));
    let deadline = Instant::now() + EVENT_WAIT;
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(SearchEvent::Settings(s)) if s == NOTICE_BARRIER_SECTION => return out,
            Ok(ev) => out.push(ev),
            Err(e) => panic!("notice barrier did not arrive: {e}"),
        }
    }
}

/// Flushes and runs a marker root search, collecting every event that arrived before it.
pub(crate) fn search_query_barrier(core: &Core, rx: &Receiver<SearchEvent>) -> Vec<SearchEvent> {
    core.flush(FLUSH_WAIT).unwrap();
    let n = core.search(&req("zq")).unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(SearchEvent::Results { query_no, .. }) if query_no == n => return out,
            Ok(ev) => out.push(ev),
            Err(e) => panic!("query barrier did not arrive: {e}"),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Behaviour {
    /// The shared ranking loop over its titles.
    Keys,
    /// Pushes item `i` and sleeps `ms` for each of `chunks` "chunks", checking `cancelled` first.
    Sleepy { chunks: usize, ms: u64 },
    /// Pushes its matches, then panics.
    PanicAfterPush,
    /// Searches like `Keys`, but building any of its rows panics.
    PanicInRow,
    /// Its `Plugin::view` panics before any search starts.
    PanicInView,
    /// `FastThenSlow`: the fast half pushes item 0 as Prefix; the slow half pushes item 1 as Exact,
    /// so row 0 differs between the two blocks. With `hold_first`, the first slow half waits
    /// until a newer query supersedes it and pushes nothing.
    TwoPhase { hold_first: bool },
    /// `FastThenSlow` whose slow half panics after pushing item 1.
    PanicInSlowHalf,
}

pub(crate) struct TestPlugin {
    id: u16,
    name: &'static str,
    speed: Speed,
    pub(crate) view: Arc<TestView>,
    view_panics: bool,
    pub(crate) learns: bool,
}

pub(crate) struct TestView {
    id: u16,
    keys: KeySet,
    titles: Vec<String>,
    behaviour: Behaviour,
    pub(crate) running: Arc<AtomicBool>,
    pub(crate) saw_cancel: Arc<AtomicBool>,
    pub(crate) slow_calls: Arc<AtomicUsize>,
}

impl TestPlugin {
    pub(crate) fn new(
        id: u16,
        name: &'static str,
        speed: Speed,
        titles: &[&str],
        behaviour: Behaviour,
    ) -> Arc<TestPlugin> {
        Arc::new(TestPlugin::build(id, name, speed, titles, behaviour))
    }

    pub(crate) fn build(
        id: u16,
        name: &'static str,
        speed: Speed,
        titles: &[&str],
        behaviour: Behaviour,
    ) -> TestPlugin {
        let mut b = KeySet::builder();
        for t in titles {
            b.push_item(t, &[]);
        }
        TestPlugin {
            id,
            name,
            speed,
            view: Arc::new(TestView {
                id,
                keys: b.build(),
                titles: titles.iter().map(|t| (*t).to_owned()).collect(),
                behaviour,
                running: Arc::new(AtomicBool::new(false)),
                saw_cancel: Arc::new(AtomicBool::new(false)),
                slow_calls: Arc::new(AtomicUsize::new(0)),
            }),
            view_panics: matches!(behaviour, Behaviour::PanicInView),
            learns: true,
        }
    }
}

impl Plugin for TestPlugin {
    fn id(&self) -> u16 {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn speed(&self) -> Speed {
        self.speed
    }
    fn view(&self) -> Arc<dyn PluginView> {
        assert!(!self.view_panics, "test plugin view panics on purpose");
        Arc::clone(&self.view) as Arc<dyn PluginView>
    }
    fn activate(&self, stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        Ok(Action::OpenApp(format!("{}/{stable_id}", self.name)))
    }
    fn learns(&self) -> bool {
        self.learns
    }
}

impl TestView {
    fn manual_hit(&self, slot: u32, tier: Tier) -> Hit<'_> {
        Hit {
            tier,
            score: 0,
            title_len: 1,
            key: self.keys.key(slot),
            plugin: self.id,
            slot,
            key_index: slot,
            pick: f64::NEG_INFINITY,
            frecency: f64::NEG_INFINITY,
            exactness: 0,
        }
    }

    fn sleepy<'v>(&'v self, chunks: usize, ms: u64, out: &mut Sink<'v>) {
        self.running.store(true, Ordering::SeqCst);
        for i in 0..chunks {
            if out.cancelled() {
                // Only a newer query counts here; the deadline alone must not satisfy the cancel test.
                if out.superseded() {
                    self.saw_cancel.store(true, Ordering::SeqCst);
                }
                return;
            }
            let slot = u32::try_from(i % self.titles.len()).unwrap();
            out.push(Hit {
                tier: Tier::Exact,
                score: u16::try_from(i).unwrap(),
                title_len: 1,
                key: self.keys.key(slot),
                plugin: self.id,
                slot,
                key_index: slot,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            thread::sleep(Duration::from_millis(ms));
        }
    }
}

impl PluginView for TestView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        match self.behaviour {
            Behaviour::Keys | Behaviour::PanicInRow | Behaviour::PanicInView => {
                search_keys(&self.keys, self.id, q, out);
            }
            Behaviour::Sleepy { chunks, ms } => self.sleepy(chunks, ms, out),
            Behaviour::PanicAfterPush => {
                search_keys(&self.keys, self.id, q, out);
                panic!("test plugin panics on purpose");
            }
            Behaviour::TwoPhase { .. } | Behaviour::PanicInSlowHalf => {
                out.push(self.manual_hit(0, Tier::Prefix));
            }
        }
    }

    fn search_slow<'v>(&'v self, _q: &mut Query<'_>, out: &mut Sink<'v>) {
        match self.behaviour {
            Behaviour::TwoPhase { hold_first } => {
                let call = self.slow_calls.fetch_add(1, Ordering::SeqCst);
                if hold_first && call == 0 {
                    // Waiting on the cut itself, not on a timer, so a loaded machine cannot let
                    // this half finish before the newer query arrives.
                    let give_up = Instant::now() + Duration::from_secs(30);
                    while !out.superseded() {
                        assert!(Instant::now() < give_up, "no newer query cut the slow half");
                        thread::sleep(Duration::from_millis(1));
                    }
                    self.saw_cancel.store(true, Ordering::SeqCst);
                    return;
                }
                out.push(self.manual_hit(1, Tier::Exact));
            }
            Behaviour::PanicInSlowHalf => {
                out.push(self.manual_hit(1, Tier::Exact));
                panic!("test plugin slow half panics on purpose");
            }
            _ => {}
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        assert!(
            !matches!(self.behaviour, Behaviour::PanicInRow),
            "test plugin row panics on purpose"
        );
        let title = self.titles.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::App,
            title,
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: title,
            title_is_key: true,
            arg: "",
        })
    }
}

/// Each row writes its own text into the scratch and echoes its slot as the argument.
pub(crate) struct Echo {
    keys: Arc<EchoView>,
}

struct EchoView {
    keys: KeySet,
}

impl Echo {
    pub(crate) fn new(keys: KeySet) -> Echo {
        Echo {
            keys: Arc::new(EchoView { keys }),
        }
    }
}

impl Plugin for Echo {
    fn id(&self) -> u16 {
        40
    }
    fn name(&self) -> &'static str {
        "echo"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.keys) as Arc<dyn PluginView>
    }
    fn activate(&self, stable_id: &str, arg: &str, _pick: Pick) -> Result<Action, Error> {
        Ok(Action::CopyText(format!("{stable_id}|{arg}")))
    }
}

impl PluginView for EchoView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        search_keys(&self.keys, 40, q, out);
    }
    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        scratch
            .title
            .push_str(if hit.slot == 0 { "first" } else { "second" });
        scratch.arg.push_str(input.raw);
        scratch.arg.push_str(&hit.slot.to_string());
        let RowScratch { title, arg, .. } = scratch;
        Some(Row {
            kind: RecordKind::Command,
            title,
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: if hit.slot == 0 { "a" } else { "b" },
            title_is_key: false,
            arg,
        })
    }
}

/// A plugin whose search for "hold" or "spin" waits until `release` is set (or a newer query cuts
/// it), and which records every query text it ran.
pub(crate) struct HomeGate {
    pub(crate) view: Arc<GateView>,
}

pub(crate) struct GateView {
    keys: KeySet,
    pub(crate) release: Arc<AtomicBool>,
    pub(crate) ran: Arc<Mutex<Vec<String>>>,
    pub(crate) running: Arc<AtomicBool>,
    pub(crate) stopped_by_newer: Arc<AtomicBool>,
}

impl HomeGate {
    pub(crate) fn new() -> Arc<HomeGate> {
        let mut b = KeySet::builder();
        b.push_item("hold", &[]);
        b.push_item("other", &[]);
        Arc::new(HomeGate {
            view: Arc::new(GateView {
                keys: b.build(),
                release: Arc::new(AtomicBool::new(false)),
                ran: Arc::new(Mutex::new(Vec::new())),
                running: Arc::new(AtomicBool::new(false)),
                stopped_by_newer: Arc::new(AtomicBool::new(false)),
            }),
        })
    }
}

impl Plugin for HomeGate {
    fn id(&self) -> u16 {
        0x8001
    }
    fn name(&self) -> &'static str {
        "gate"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.view) as Arc<dyn PluginView>
    }
    fn activate(&self, stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        Ok(Action::OpenApp(stable_id.to_owned()))
    }
}

impl PluginView for GateView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        self.ran.lock().unwrap().push(q.raw.to_owned());
        if q.raw == "hold" || q.raw == "spin" {
            self.running.store(true, Ordering::SeqCst);
            let give_up = Instant::now() + Duration::from_secs(10);
            while !self.release.load(Ordering::SeqCst) && Instant::now() < give_up {
                if q.raw == "spin" && out.superseded() {
                    self.stopped_by_newer.store(true, Ordering::SeqCst);
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
        out.push(Hit {
            tier: Tier::Exact,
            score: 0,
            title_len: 4,
            key: self.keys.key(0),
            plugin: 0x8001,
            slot: 0,
            key_index: 0,
            pick: f64::NEG_INFINITY,
            frecency: f64::NEG_INFINITY,
            exactness: 0,
        });
    }

    fn row<'a>(
        &'a self,
        _hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        Some(Row {
            kind: RecordKind::App,
            title: "hold",
            subtitle: "",
            icon_key: "",
            accessory: "",
            stable_id: "hold",
            title_is_key: true,
            arg: "",
        })
    }
}
