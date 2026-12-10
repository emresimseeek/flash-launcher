//! `flash-box run`: reads the `.cwasm` preamble, instantiates the component with memory and CPU
//! limits, and bridges protocol v1 NDJSON lines on stdio to the guest `dispatch` / `notify`
//! exports inside a single long-lived `store.run_concurrent` event loop.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

use flash_plugin_protocol::base64;
use flash_plugin_protocol::capability::{CapId, CapResponse};
use flash_plugin_protocol::limits::{
    BOX_CALL_CPU_MS, BOX_CPU_MS, BOX_CWASM_BYTES, BOX_MEMORY_MIB, BOX_SLEEP_MS,
    CAP_REPLY_LINE_BYTES,
};
use flash_plugin_protocol::message::error_code;
use serde_json::{Value, json};
use wasmtime::component::{Accessor, Linker};
use wasmtime::{AsContextMut, Store};

use crate::code::deserialize_component;
use crate::engine::{build_engine, engine_hash};
use crate::limiter::SumMemoryLimiter;
use crate::sleep::{AsyncWaiter, SleepError, SleepScheduler, WaitFuture};
use crate::wasi::add_wasi_subset;
use crate::watchdog::CpuWatchdog;

const PREAMBLE_HEADER: &str = "FLASHBOX 1";
const PREAMBLE_DEADLINE: Duration = Duration::from_secs(2);
const GUEST_LINE_CAP: usize = 1024 * 1024;

wasmtime::component::bindgen!({
    path: "../../sdk/box/plugin.wit",
    world: "plugin",
});

use flash::plugin::host::{Host, HostWithStore, Reply};

/// CLI arguments for `flash-box run`.
#[derive(Debug, Clone)]
pub struct RunArgs {
    /// Linear memory cap in MiB summed across all memories.
    pub memory_mib: usize,
    /// Per-entry guest CPU budget in milliseconds.
    pub cpu_ms: u64,
    /// Per-call cumulative guest CPU budget in milliseconds.
    pub call_cpu_ms: u64,
    /// Expected 16-hex engine compatibility hash from `compiled.key`.
    pub engine: String,
}

impl Default for RunArgs {
    fn default() -> Self {
        RunArgs {
            memory_mib: BOX_MEMORY_MIB,
            cpu_ms: BOX_CPU_MS,
            call_cpu_ms: BOX_CALL_CPU_MS,
            engine: String::new(),
        }
    }
}

/// Parses `--memory-mib`, `--cpu-ms`, `--call-cpu-ms`, and `--engine`.
pub fn parse_run_args(args: &[String]) -> Result<RunArgs, String> {
    let mut out = RunArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--memory-mib" if i + 1 < args.len() => {
                out.memory_mib = args[i + 1].parse().map_err(|_| "bad --memory-mib")?;
                i += 2;
            }
            "--cpu-ms" if i + 1 < args.len() => {
                out.cpu_ms = args[i + 1].parse().map_err(|_| "bad --cpu-ms")?;
                i += 2;
            }
            "--call-cpu-ms" if i + 1 < args.len() => {
                out.call_cpu_ms = args[i + 1].parse().map_err(|_| "bad --call-cpu-ms")?;
                i += 2;
            }
            "--engine" if i + 1 < args.len() => {
                out.engine.clone_from(&args[i + 1]);
                i += 2;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if out.engine.len() != 16 {
        return Err("missing or invalid --engine".to_owned());
    }
    Ok(out)
}

/// Reads a single line into `line`, stopping after `cap + 1` bytes so a newline-free stream
/// cannot allocate unboundedly. Returns `Ok(Some(n))` (`0` on EOF) when within `cap`, or
/// `Ok(None)` when the line exceeds `cap` bytes.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    line: &mut String,
    cap: usize,
) -> io::Result<Option<usize>> {
    line.clear();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    let n = reader.by_ref().take(limit).read_line(line)?;
    if line.len() > cap {
        return Ok(None);
    }
    Ok(Some(n))
}

/// Reads the `FLASHBOX 1\n<len>\n<cwasm>` preamble from `reader`.
pub fn read_preamble<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut header = String::new();
    let Some(_) = read_bounded_line(reader, &mut header, CAP_REPLY_LINE_BYTES)
        .map_err(|_| "preamble header read failed")?
    else {
        return Err("preamble header exceeds size cap".to_owned());
    };
    if header.trim_end_matches(['\r', '\n']) != PREAMBLE_HEADER {
        return Err("bad preamble header".to_owned());
    }
    let mut len_line = String::new();
    let Some(_) = read_bounded_line(reader, &mut len_line, CAP_REPLY_LINE_BYTES)
        .map_err(|_| "preamble length read failed")?
    else {
        return Err("preamble length exceeds size cap".to_owned());
    };
    let len: usize = len_line
        .trim_end_matches(['\r', '\n'])
        .parse()
        .map_err(|_| "bad preamble length")?;
    if len == 0 || len > BOX_CWASM_BYTES {
        return Err("preamble length out of bounds".to_owned());
    }
    let mut cwasm = vec![0u8; len];
    reader
        .read_exact(&mut cwasm)
        .map_err(|_| "preamble payload truncated")?;
    Ok(cwasm)
}

struct ThreadWaker {
    thread: thread::Thread,
}

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.thread.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.thread.unpark();
    }
}

/// Minimal single-thread `block_on` using `std::task::Wake` + `thread::park`.
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker {
        thread: thread::current(),
    }));
    let mut cx = Context::from_waker(&waker);
    let mut pinned = std::pin::pin!(future);
    loop {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => thread::park(),
        }
    }
}

/// Drives the long-lived `store.run_concurrent` future, pausing the CPU watchdog whenever all
/// guest tasks are parked waiting on host capabilities, timers, or stdin.
fn block_on_guest<F: Future>(watchdog: &CpuWatchdog, future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker {
        thread: thread::current(),
    }));
    let mut cx = Context::from_waker(&waker);
    let mut pinned = std::pin::pin!(future);
    loop {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => {
                watchdog.leave_guest();
                thread::park();
                watchdog.enter_guest();
            }
        }
    }
}

/// Zero-dependency async MPSC inbox waking the `store.run_concurrent` event loop from stdin.
struct InboxState<T> {
    items: VecDeque<T>,
    closed: bool,
    waker: Option<Waker>,
}

struct AsyncInbox<T> {
    state: Mutex<InboxState<T>>,
}

impl<T> AsyncInbox<T> {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(InboxState {
                items: VecDeque::new(),
                closed: false,
                waker: None,
            }),
        })
    }

    fn push(&self, item: T) {
        let waker = if let Ok(mut g) = self.state.lock() {
            if g.closed {
                return;
            }
            g.items.push_back(item);
            g.waker.take()
        } else {
            None
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    fn close(&self) {
        let waker = if let Ok(mut g) = self.state.lock() {
            g.closed = true;
            g.waker.take()
        } else {
            None
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    fn recv(self: &Arc<Self>) -> RecvFuture<T> {
        RecvFuture {
            inbox: Arc::clone(self),
        }
    }
}

struct RecvFuture<T> {
    inbox: Arc<AsyncInbox<T>>,
}

impl<T> Future for RecvFuture<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let Ok(mut g) = self.inbox.state.lock() else {
            return Poll::Ready(None);
        };
        if let Some(item) = g.items.pop_front() {
            return Poll::Ready(Some(item));
        }
        if g.closed {
            return Poll::Ready(None);
        }
        g.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

type CapWaiter = AsyncWaiter<Result<Reply, Failure>>;
type PendingCapMap = Mutex<HashMap<CapId, (String, Arc<CapWaiter>)>>;

fn sleep_error_to_failure(err: SleepError) -> Failure {
    match err {
        SleepError::Cancelled => Failure {
            code: -32800,
            message: "cancelled".to_owned(),
        },
        SleepError::TooMany => Failure {
            code: -32004,
            message: "too many concurrent sleeps".to_owned(),
        },
        SleepError::Unavailable => Failure {
            code: -32004,
            message: "sleep unavailable".to_owned(),
        },
    }
}

struct BoxState {
    limiter: SumMemoryLimiter,
    stdout: Arc<Mutex<io::Stdout>>,
    pending_caps: Arc<PendingCapMap>,
    sleeps: Arc<SleepScheduler>,
    next_cap_id: Arc<AtomicU64>,
    next_sleep_id: Arc<AtomicU64>,
    active_calls: Arc<AtomicUsize>,
}

impl BoxState {
    fn write_line(&self, line: &str) {
        write_stdout_line(&self.stdout, line);
    }
}

fn write_stdout_line(stdout: &Mutex<io::Stdout>, line: &str) {
    if line.len() > GUEST_LINE_CAP {
        return;
    }
    if let Ok(mut out) = stdout.lock() {
        let _ = out.write_all(line.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }
}

impl Host for BoxState {
    fn log(&mut self, level: u8, message: String) {
        let level_name = match level {
            0 => "debug",
            2 => "warn",
            3 => "error",
            _ => "info",
        };
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "log",
            "params": { "level": level_name, "message": message }
        });
        if let Ok(line) = serde_json::to_string(&msg) {
            self.write_line(&line);
        }
    }

    fn loading(&mut self, id: String) {
        let id_val = id
            .parse::<u64>()
            .map_or_else(|_| Value::String(id), Value::from);
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "loading",
            "params": { "id": id_val }
        });
        if let Ok(line) = serde_json::to_string(&msg) {
            self.write_line(&line);
        }
    }

    fn update(&mut self, id: u64, payload: String) {
        if payload.len() > GUEST_LINE_CAP {
            return;
        }
        if let Ok(parsed) = serde_json::from_str::<Value>(&payload) {
            let mut params = serde_json::Map::new();
            params.insert("id".to_owned(), Value::from(id));
            params.insert(
                "rows".to_owned(),
                parsed.get("rows").cloned().unwrap_or_else(|| json!([])),
            );
            for key in ["layout", "filter", "emptyView", "pagination"] {
                if let Some(val) = parsed.get(key)
                    && !val.is_null()
                {
                    params.insert(key.to_owned(), val.clone());
                }
            }
            let msg = json!({
                "jsonrpc": "2.0",
                "method": "update",
                "params": params
            });
            if let Ok(line) = serde_json::to_string(&msg) {
                self.write_line(&line);
            }
        }
    }
}

impl HostWithStore<BoxState> for wasmtime::component::HasSelf<BoxState> {
    fn call(
        accessor: &Accessor<BoxState, Self>,
        req_id: String,
        method: String,
        params: String,
        body: Option<Vec<u8>>,
    ) -> impl Future<Output = Result<Reply, Failure>> {
        let (active, cap_id, pending_caps, stdout) = accessor.with(|mut store| {
            let data = store.get();
            let active = data.active_calls.load(Ordering::Relaxed);
            let n = data.next_cap_id.fetch_add(1, Ordering::Relaxed);
            (
                active,
                CapId(n),
                Arc::clone(&data.pending_caps),
                Arc::clone(&data.stdout),
            )
        });
        if active == 0 {
            return WaitFuture::ready(Err(Failure {
                code: -32800,
                message: "cancelled".to_owned(),
            }));
        }
        let mut parsed: Value = serde_json::from_str(&params).unwrap_or_else(|_| json!({}));
        if matches!(method.as_str(), "toast" | "hud") {
            let note = json!({ "jsonrpc": "2.0", "method": method, "params": parsed });
            if let Ok(line) = serde_json::to_string(&note) {
                write_stdout_line(&stdout, &line);
            }
            return WaitFuture::ready(Ok(Reply {
                result: "{}".to_owned(),
                body: None,
            }));
        }
        if let Some(raw_body) = body
            && let Some(obj) = parsed.as_object_mut()
        {
            obj.insert("body".to_owned(), Value::String(base64::encode(&raw_body)));
        }
        let req = json!({
            "jsonrpc": "2.0",
            "id": cap_id.to_string(),
            "method": method,
            "params": parsed,
        });
        let Ok(line) = serde_json::to_string(&req) else {
            return WaitFuture::ready(Err(Failure {
                code: -32603,
                message: "failed to encode capability request".to_owned(),
            }));
        };
        if line.len() > GUEST_LINE_CAP {
            return WaitFuture::ready(Err(Failure {
                code: -32002,
                message: "capability request exceeds size cap".to_owned(),
            }));
        }
        let waiter = CapWaiter::new();
        if let Ok(mut map) = pending_caps.lock() {
            map.insert(cap_id, (req_id, Arc::clone(&waiter)));
        }
        write_stdout_line(&stdout, &line);
        WaitFuture::pending(waiter)
    }

    fn sleep(
        accessor: &Accessor<BoxState, Self>,
        req_id: String,
        ms: u32,
    ) -> impl Future<Output = Result<(), Failure>> {
        let (active, sleep_id, sleeps) = accessor.with(|mut store| {
            let data = store.get();
            let active = data.active_calls.load(Ordering::Relaxed);
            let sid = data.next_sleep_id.fetch_add(1, Ordering::Relaxed);
            (active, sid, Arc::clone(&data.sleeps))
        });
        let fut = if active == 0 {
            WaitFuture::ready(Err(SleepError::Cancelled))
        } else {
            let clamped = Duration::from_millis(u64::from(ms.min(BOX_SLEEP_MS)));
            match sleeps.schedule_tagged(sleep_id, req_id, clamped) {
                Ok(waiter) => WaitFuture::pending(waiter),
                Err(err) => WaitFuture::ready(Err(err)),
            }
        };
        async move { fut.await.map_err(sleep_error_to_failure) }
    }
}

/// Runs `flash-box run` on process stdio.
pub fn run_helper(args: &RunArgs) -> Result<(), String> {
    let preamble_done = Arc::new(AtomicBool::new(false));
    let preamble_done_bg = Arc::clone(&preamble_done);
    thread::spawn(move || {
        thread::sleep(PREAMBLE_DEADLINE);
        if !preamble_done_bg.load(Ordering::Relaxed) {
            std::process::exit(1);
        }
    });

    let mut reader = BufReader::new(io::stdin());
    let cwasm = read_preamble(&mut reader)?;
    preamble_done.store(true, Ordering::Relaxed);

    let engine = build_engine()?;
    let current_hash = engine_hash(&engine);
    if current_hash != args.engine {
        answer_stale_code(&mut reader);
        return Ok(());
    }

    let component = deserialize_component(&engine, &cwasm)?;
    let watchdog = Arc::new(CpuWatchdog::spawn(
        engine.clone(),
        Duration::from_millis(args.cpu_ms),
        Duration::from_millis(args.call_cpu_ms),
    ));
    let stdout = Arc::new(Mutex::new(io::stdout()));
    let pending_caps: Arc<PendingCapMap> = Arc::new(Mutex::new(HashMap::new()));
    let sleeps = Arc::new(SleepScheduler::spawn());
    let active_calls = Arc::new(AtomicUsize::new(0));

    let state = BoxState {
        limiter: SumMemoryLimiter::new(args.memory_mib),
        stdout: Arc::clone(&stdout),
        pending_caps: Arc::clone(&pending_caps),
        sleeps: Arc::clone(&sleeps),
        next_cap_id: Arc::new(AtomicU64::new(1)),
        next_sleep_id: Arc::new(AtomicU64::new(1)),
        active_calls: Arc::clone(&active_calls),
    };
    let mut store = Store::new(&engine, state);
    store.limiter(|s| &mut s.limiter);
    store.set_epoch_deadline(1);
    store.epoch_deadline_trap();

    let mut linker = Linker::<BoxState>::new(&engine);
    add_wasi_subset(&engine, &component, &mut linker)?;
    Plugin::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |s| s)
        .map_err(|e| format!("link host: {e}"))?;

    let instance = Arc::new(
        block_on(Plugin::instantiate_async(&mut store, &component, &linker))
            .map_err(|e| format!("instantiate failed: {e}"))?,
    );

    let inbox = spawn_stdin_reader(reader, Arc::clone(&pending_caps), Arc::clone(&sleeps));

    let wd = Arc::clone(&watchdog);
    let _ = block_on_guest(
        &watchdog,
        store.run_concurrent(async move |acc| {
            run_event_loop(
                acc,
                &instance,
                &inbox,
                &wd,
                &stdout,
                &pending_caps,
                &sleeps,
                &active_calls,
            )
            .await;
        }),
    );
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "long-lived run_concurrent coordinator wiring stdin inbox, guest instance, and host cancellation state"
)]
async fn run_event_loop(
    acc: &Accessor<BoxState>,
    instance: &Arc<Plugin>,
    inbox: &Arc<AsyncInbox<Value>>,
    watchdog: &Arc<CpuWatchdog>,
    stdout: &Arc<Mutex<io::Stdout>>,
    pending_caps: &Arc<PendingCapMap>,
    sleeps: &Arc<SleepScheduler>,
    active_calls: &Arc<AtomicUsize>,
) {
    while let Some(msg) = inbox.recv().await {
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let params_str = serde_json::to_string(&params).unwrap_or_else(|_| "{}".to_owned());

        if method == "shutdown" {
            cancel_all_pending(pending_caps, sleeps);
            acc.with(|mut s| s.as_context_mut().set_epoch_deadline(1));
            let _ = instance
                .call_dispatch(
                    acc,
                    "shutdown".to_owned(),
                    "shutdown".to_owned(),
                    "{}".to_owned(),
                )
                .await;
            break;
        }

        let Some(id_val) = msg.get("id").cloned() else {
            // Notification (`cancel`, `settingsChanged`, `input`, etc.).
            if method == "cancel"
                && let Some(target) = params.get("id").map(value_id_to_string)
                && !target.is_empty()
            {
                cancel_for_req(pending_caps, sleeps, &target);
            }
            watchdog.begin_call();
            acc.with(|mut s| s.as_context_mut().set_epoch_deadline(1));
            if instance.call_notify(acc, method, params_str).await.is_err() {
                std::process::exit(1);
            }
            continue;
        };

        let id_str = value_id_to_string(&id_val);
        if method == "start" {
            // `start` runs to completion before concurrent queries/actions begin.
            let reply = execute_dispatch_call(
                acc,
                instance,
                watchdog,
                active_calls,
                pending_caps,
                sleeps,
                method,
                id_val,
                id_str,
                params_str,
            )
            .await;
            if let Ok(line) = serde_json::to_string(&reply) {
                write_stdout_line(stdout, &line);
            }
            continue;
        }

        // Spawn concurrent guest task so slow `submit` / `query` / `menuBar` requests never block
        // `cancel`, `settingsChanged`, `input`, or sibling requests.
        let inst = Arc::clone(instance);
        let wd = Arc::clone(watchdog);
        let out = Arc::clone(stdout);
        let caps = Arc::clone(pending_caps);
        let slp = Arc::clone(sleeps);
        let active = Arc::clone(active_calls);
        let _ = acc.spawn(async move |task_acc: &Accessor<BoxState>| {
            let reply = execute_dispatch_call(
                task_acc, &inst, &wd, &active, &caps, &slp, method, id_val, id_str, params_str,
            )
            .await;
            if let Ok(line) = serde_json::to_string(&reply) {
                write_stdout_line(&out, &line);
            }
            Ok(())
        });
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "executes one guest dispatch call with full watchdog, cancellation, and reply formatting"
)]
async fn execute_dispatch_call(
    acc: &Accessor<BoxState>,
    instance: &Plugin,
    watchdog: &CpuWatchdog,
    active_calls: &AtomicUsize,
    pending_caps: &PendingCapMap,
    sleeps: &SleepScheduler,
    method: String,
    id_val: Value,
    id_str: String,
    params_str: String,
) -> Value {
    active_calls.fetch_add(1, Ordering::Relaxed);
    watchdog.begin_call();
    acc.with(|mut s| s.as_context_mut().set_epoch_deadline(1));

    let res = instance
        .call_dispatch(acc, method, id_str.clone(), params_str)
        .await;

    cancel_for_req(pending_caps, sleeps, &id_str);
    active_calls.fetch_sub(1, Ordering::Relaxed);

    format_dispatch_reply(&id_val, res)
}

fn format_dispatch_reply(id_val: &Value, res: wasmtime::Result<Result<String, Failure>>) -> Value {
    match res {
        Ok(Ok(json_str)) => {
            if json_str.len() > GUEST_LINE_CAP {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "error": { "code": error_code::INTERNAL, "message": "guest response exceeds size cap" }
                });
            }
            let result_val: Value = serde_json::from_str(&json_str).unwrap_or_else(|_| json!({}));
            json!({ "jsonrpc": "2.0", "id": id_val, "result": result_val })
        }
        Ok(Err(f)) => {
            let code = if error_code::name(i64::from(f.code)).is_some() {
                i64::from(f.code)
            } else {
                error_code::INTERNAL
            };
            json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": { "code": code, "message": f.message }
            })
        }
        Err(_) => {
            // Guest trapped (CPU epoch, memory cap, or WASI trap): report error and exit non-zero.
            let msg = json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": { "code": error_code::INTERNAL, "message": "guest trapped" }
            });
            if let Ok(line) = serde_json::to_string(&msg) {
                println!("{line}");
            }
            std::process::exit(1);
        }
    }
}

fn value_id_to_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn spawn_stdin_reader(
    mut reader: BufReader<io::Stdin>,
    pending_caps: Arc<PendingCapMap>,
    sleeps: Arc<SleepScheduler>,
) -> Arc<AsyncInbox<Value>> {
    let inbox = AsyncInbox::new();
    let inbox_bg = Arc::clone(&inbox);
    thread::spawn(move || {
        let mut line = String::new();
        while let Ok(Some(n)) = read_bounded_line(&mut reader, &mut line, CAP_REPLY_LINE_BYTES) {
            if n == 0 {
                break;
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if is_cap_reply(&val) {
                route_cap_reply(&pending_caps, &val);
                continue;
            }
            let method = val.get("method").and_then(Value::as_str).unwrap_or("");
            if method == "cancel"
                && let Some(target) = val
                    .get("params")
                    .and_then(|p| p.get("id"))
                    .map(value_id_to_string)
                && !target.is_empty()
            {
                // Wake blocked capability/sleep immediately, then deliver `notify("cancel")` to guest.
                cancel_for_req(&pending_caps, &sleeps, &target);
            }
            if method == "shutdown" {
                cancel_all_pending(&pending_caps, &sleeps);
                inbox_bg.push(val);
                break;
            }
            inbox_bg.push(val);
        }
        cancel_all_pending(&pending_caps, &sleeps);
        inbox_bg.close();
    });
    inbox
}

fn is_cap_reply(val: &Value) -> bool {
    val.get("method").is_none()
        && val
            .get("id")
            .and_then(Value::as_str)
            .and_then(CapId::parse)
            .is_some()
}

fn route_cap_reply(pending: &PendingCapMap, val: &Value) {
    let Ok(resp) = serde_json::from_value::<CapResponse>(val.clone()) else {
        return;
    };
    let waiter = pending
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&resp.id).map(|(_, w)| w));
    let Some(waiter) = waiter else {
        return;
    };
    if let Some(err) = resp.error {
        waiter.complete(Err(Failure {
            code: i32::try_from(err.code).unwrap_or(-32603),
            message: err.message,
        }));
        return;
    }
    let mut res = resp.result.unwrap_or_else(|| json!({}));
    let body = res
        .as_object_mut()
        .and_then(|obj| obj.remove("body"))
        .and_then(|v| v.as_str().map(str::to_owned))
        .and_then(|b64| base64::decode(&b64).ok());
    let result_str = serde_json::to_string(&res).unwrap_or_else(|_| "{}".to_owned());
    waiter.complete(Ok(Reply {
        result: result_str,
        body,
    }));
}

fn cancel_for_req(pending_caps: &PendingCapMap, sleeps: &SleepScheduler, req_id: &str) {
    let mut matched = Vec::new();
    if let Ok(mut map) = pending_caps.lock() {
        map.retain(|_, (tag, waiter)| {
            if tag == req_id {
                matched.push(Arc::clone(waiter));
                false
            } else {
                true
            }
        });
    }
    for waiter in matched {
        waiter.complete(Err(Failure {
            code: -32800,
            message: "cancelled".to_owned(),
        }));
    }
    sleeps.cancel_tag(req_id);
}

fn cancel_all_pending(pending_caps: &PendingCapMap, sleeps: &SleepScheduler) {
    if let Ok(mut map) = pending_caps.lock() {
        for (_, (_, waiter)) in map.drain() {
            waiter.complete(Err(Failure {
                code: -32800,
                message: "cancelled".to_owned(),
            }));
        }
    }
    sleeps.cancel_all();
}

fn answer_stale_code<R: BufRead>(reader: &mut R) {
    let mut line = String::new();
    let _ = read_bounded_line(reader, &mut line, CAP_REPLY_LINE_BYTES);
    let reply = json!({
        "jsonrpc": "2.0",
        "id": "start",
        "error": { "code": error_code::STALE_CODE, "message": "engine hash mismatch" }
    });
    if let Ok(text) = serde_json::to_string(&reply) {
        println!("{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CountingReader {
        remaining: usize,
        bytes_read: usize,
    }

    impl Read for CountingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let take = buf.len().min(self.remaining);
            buf[..take].fill(b'a');
            self.remaining -= take;
            self.bytes_read += take;
            Ok(take)
        }
    }

    #[test]
    fn cancel_for_req_cancels_only_matching_request() {
        let pending_caps: Arc<PendingCapMap> = Arc::new(Mutex::new(HashMap::new()));
        let sleeps = Arc::new(SleepScheduler::spawn());

        let cap_q = CapWaiter::new();
        let cap_s = CapWaiter::new();
        pending_caps
            .lock()
            .unwrap()
            .insert(CapId(1), ("42".to_owned(), Arc::clone(&cap_q)));
        pending_caps
            .lock()
            .unwrap()
            .insert(CapId(2), ("s1".to_owned(), Arc::clone(&cap_s)));

        let slp_q = sleeps
            .schedule_tagged(1, "42".to_owned(), Duration::from_secs(30))
            .unwrap();
        let slp_s = sleeps
            .schedule_tagged(2, "s1".to_owned(), Duration::from_millis(25))
            .unwrap();

        cancel_for_req(&pending_caps, &sleeps, "42");

        // Request "42" is cancelled immediately; "s1" remains live and completes normally.
        assert_eq!(
            block_on(WaitFuture::pending(cap_q)).unwrap_err().code,
            -32800
        );
        assert_eq!(
            block_on(WaitFuture::pending(slp_q)),
            Err(SleepError::Cancelled)
        );
        assert!(pending_caps.lock().unwrap().contains_key(&CapId(2)));
        assert_eq!(block_on(WaitFuture::pending(slp_s)), Ok(()));
        cancel_all_pending(&pending_caps, &sleeps);
    }

    #[test]
    fn cancel_all_pending_wakes_async_waiters_immediately() {
        let pending_caps: Arc<PendingCapMap> = Arc::new(Mutex::new(HashMap::new()));
        let sleeps = Arc::new(SleepScheduler::spawn());

        let cap_waiter = CapWaiter::new();
        let sleep_waiter = sleeps.schedule(1, Duration::from_secs(30)).unwrap();
        pending_caps
            .lock()
            .unwrap()
            .insert(CapId(1), ("1".to_owned(), Arc::clone(&cap_waiter)));

        let caps_bg = Arc::clone(&pending_caps);
        let sleeps_bg = Arc::clone(&sleeps);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancel_all_pending(&caps_bg, &sleeps_bg);
        });

        let cap_res = block_on(WaitFuture::pending(cap_waiter));
        assert_eq!(cap_res.unwrap_err().code, -32800);
        let sleep_res = block_on(WaitFuture::pending(sleep_waiter));
        assert_eq!(sleep_res, Err(SleepError::Cancelled));
    }

    #[test]
    fn bounded_line_reader_caps_newline_free_stream() {
        let mut reader = BufReader::with_capacity(
            1024,
            CountingReader {
                remaining: CAP_REPLY_LINE_BYTES * 4,
                bytes_read: 0,
            },
        );
        let mut line = String::new();
        let res = read_bounded_line(&mut reader, &mut line, CAP_REPLY_LINE_BYTES).unwrap();
        assert_eq!(res, None);
        assert_eq!(line.len(), CAP_REPLY_LINE_BYTES + 1);
        assert!(reader.get_ref().bytes_read <= CAP_REPLY_LINE_BYTES + 1024);
    }

    #[test]
    fn read_preamble_rejects_oversized_header_without_unbounded_read() {
        let mut reader = BufReader::with_capacity(
            1024,
            CountingReader {
                remaining: CAP_REPLY_LINE_BYTES * 4,
                bytes_read: 0,
            },
        );
        let err = read_preamble(&mut reader).unwrap_err();
        assert!(err.contains("size cap"));
        assert!(reader.get_ref().bytes_read <= CAP_REPLY_LINE_BYTES + 1024);
    }
}
