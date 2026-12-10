//! Plays one scenario against the C bridge: lifecycle, disk and OS-event ops,
//! every call op with its expectations, the event recorder's waits and the barrier, `parallel`
//! and the callback hook.
#![expect(
    clippy::unwrap_used,
    reason = "player helpers fail the scenario loudly on bad library output"
)]

mod checks;
mod ops_account;
mod ops_disk;
mod ops_events;
mod ops_input;
mod ops_lists;
mod ops_search;
mod ops_sys;
mod ops_windows;
mod parallel;

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flash_ffi::{FlashConfig, FlashCore};
use flash_testkit::Scratch;

pub(crate) use checks::{check_status, eq};

use super::bridge::{self, BLOCKS, Called, ERRORS, LISTS, STRINGS, status_name};
use super::format::{self, Expect, IdRef, Scenario, Step, Text};
use super::recorder::{Block, Recorder, callback, late_older_block};
use checks::{core_label, ok, titles};

pub(super) const WAIT: Duration = Duration::from_secs(10);
const SCENARIO_CAP: Duration = Duration::from_secs(60);
const FREE_BUDGET: Duration = Duration::from_secs(3);
pub(super) const FLUSH_TIMEOUT_MS: u32 = 5_000;
pub(super) const HOOK_FLUSH_MS: u32 = 1_000;
pub(super) const MS_PER_DAY: i64 = 86_400_000;

pub type Out = Result<(), String>;

/// What `as` bound.
#[derive(Debug, Clone)]
pub(super) enum Bound {
    Query {
        core: usize,
        query_no: u64,
        blocks: Vec<Block>,
    },
    Text(String),
    Int(i64),
    Pos(usize),
}

pub(super) struct Live {
    pub(super) ptr: *mut FlashCore,
}

// SAFETY: every bridge function is safe to call from any thread on one handle; the player
// frees it only from its own thread, after `parallel` threads are joined.
unsafe impl Send for Live {}
// SAFETY: as above.
unsafe impl Sync for Live {}

pub struct Player<'a> {
    scenario: &'a Scenario,
    pub(crate) repo: PathBuf,
    scratch: Scratch,
    root: PathBuf,
    pub(super) data_dirs: [PathBuf; 2],
    pub(super) cores: [Option<Live>; 2],
    pub(super) recorders: [Arc<Recorder>; 2],
    pub(super) separator: [Option<String>; 2],
    // The `FlashConfig.flags` and `flags2` each core was started with, which `restart` keeps.
    pub(super) flags: [u64; 2],
    pub(super) flags2: [u64; 2],
    pub(super) random_key: [[u8; 32]; 2],
    host_services_on: [bool; 2],
    host_services: [Arc<ops_account::FakeHostServices>; 2],
    after_free: [Option<u64>; 2],
    pub(super) marks: [usize; 2],
    pub(super) bound: HashMap<String, Bound>,
    pub(super) now0: i64,
    pub(super) clock: i64,
    pub(super) unchecked_query: Option<(usize, u64)>,
    // After a `parallel` step: no block of a query below this one may arrive any more.
    pub(super) floor: Option<(usize, u64)>,
    pub chmods: Vec<(PathBuf, SavedAccess)>,
    pub remembered: Option<Vec<u8>>,
    started: Instant,
}

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

impl<'a> Player<'a> {
    pub fn new(scenario: &'a Scenario, repo: &Path) -> Player<'a> {
        let scratch = Scratch::new("scenarios", &scenario.name.replace('.', "-"));
        let base = scratch.path().to_path_buf();
        Player {
            scenario,
            repo: repo.to_path_buf(),
            root: base.join("root"),
            data_dirs: [base.join("data"), base.join("data_b")],
            scratch,
            cores: [None, None],
            recorders: [Recorder::new(), Recorder::new()],
            separator: [None, None],
            flags: [0, 0],
            flags2: [0, 0],
            random_key: [[0u8; 32]; 2],
            host_services_on: [false, false],
            host_services: [
                Arc::new(ops_account::FakeHostServices::default()),
                Arc::new(ops_account::FakeHostServices::default()),
            ],
            after_free: [None, None],
            marks: [0, 0],
            bound: HashMap::new(),
            now0: now_ms(),
            clock: 0,
            unchecked_query: None,
            floor: None,
            chmods: Vec::new(),
            remembered: None,
            started: Instant::now(),
        }
    }

    pub fn scratch_dir(&self) -> &Path {
        self.scratch.path()
    }

    pub fn data_dir(&self, label: usize) -> &Path {
        &self.data_dirs[label]
    }

    pub fn core_running(&self, label: usize) -> bool {
        self.cores[label].is_some()
    }

    pub fn core_ptr(&self, label: usize) -> Option<*mut FlashCore> {
        self.cores[label].as_ref().map(|l| l.ptr)
    }

    /// Searches the root scope and returns the titles of its one block (for misuse checks).
    pub fn titles_now(&self, label: usize, text: &[u8]) -> Result<Vec<String>, String> {
        let core = self.core(label)?;
        let (c, q) = bridge::search(core, text, 0, 0, 0)?;
        if !ok(&c) {
            return Err(format!("search: {}", status_name(c.status)));
        }
        let blocks = self.take_blocks(label, q, 1)?;
        Ok(titles(&blocks[0]))
    }

    /// The path placeholders; inside TOML text they are escaped for a basic string, where a
    /// Windows path's backslashes would otherwise read as escapes.
    fn vars(&self, toml: bool) -> BTreeMap<&'static str, String> {
        let path = |p: &Path| {
            let s = p.to_string_lossy().into_owned();
            if toml { toml_escape(&s) } else { s }
        };
        let mut v = BTreeMap::new();
        v.insert("data", path(&self.data_dirs[0]));
        v.insert("data_b", path(&self.data_dirs[1]));
        v.insert("root", path(&self.root));
        v.insert("sep", path(Path::new(std::path::MAIN_SEPARATOR_STR)));
        v
    }

    pub fn expand(&self, text: &str) -> Result<String, String> {
        self.expand_rep(text, None, false)
    }

    fn expand_rep(&self, text: &str, rep: Option<u32>, toml: bool) -> Result<String, String> {
        let mut vars = self.vars(toml);
        if let Some(r) = rep {
            vars.insert("rep", r.to_string());
        }
        format::expand(text, &vars, &|name| match self.bound.get(name) {
            Some(Bound::Text(t)) => Some(t.clone()),
            Some(Bound::Int(i)) => Some(i.to_string()),
            _ => None,
        })
    }

    pub(super) fn bytes(&self, t: &Text, rep: Option<u32>) -> Result<Vec<u8>, String> {
        self.bytes_in(t, rep, false)
    }

    fn bytes_in(&self, t: &Text, rep: Option<u32>, toml: bool) -> Result<Vec<u8>, String> {
        match t {
            Text::Utf8(s) => Ok(self.expand_rep(s, rep, toml)?.into_bytes()),
            Text::Hex(h) => format::hex(&h.hex),
            Text::Repeat(r) => Ok(self
                .expand_rep(&r.repeat, rep, toml)?
                .repeat(r.times as usize)
                .into_bytes()),
        }
    }

    pub(crate) fn field(
        &self,
        t: &Option<Text>,
        name: &str,
        rep: Option<u32>,
    ) -> Result<Vec<u8>, String> {
        self.field_in(t, name, rep, false)
    }

    /// A field that is TOML text (a config file or a setting value).
    pub(super) fn toml_field(
        &self,
        t: &Option<Text>,
        name: &str,
        rep: Option<u32>,
    ) -> Result<Vec<u8>, String> {
        self.field_in(t, name, rep, true)
    }

    fn field_in(
        &self,
        t: &Option<Text>,
        name: &str,
        rep: Option<u32>,
        toml: bool,
    ) -> Result<Vec<u8>, String> {
        self.bytes_in(
            t.as_ref()
                .ok_or_else(|| format!("missing field {name:?}"))?,
            rep,
            toml,
        )
    }

    pub(super) fn opt(&self, t: &Option<Text>, rep: Option<u32>) -> Result<Vec<u8>, String> {
        t.as_ref().map_or(Ok(Vec::new()), |t| self.bytes(t, rep))
    }

    /// A path field: absolute after expansion, or relative to `${root}`.
    pub fn path(&self, p: &str) -> Result<PathBuf, String> {
        let e = PathBuf::from(self.expand(p)?);
        Ok(if e.is_absolute() {
            e
        } else {
            self.root.join(e)
        })
    }

    pub(crate) fn core(&self, label: usize) -> Result<*mut FlashCore, String> {
        self.cores[label]
            .as_ref()
            .map(|l| l.ptr)
            .ok_or_else(|| format!("core {} is not running", ["a", "b"][label]))
    }

    pub(super) fn id(&self, id: &Option<IdRef>) -> Result<i64, String> {
        match id {
            Some(IdRef::Number(n)) => Ok(*n),
            Some(IdRef::Name(n)) => match self.bound.get(n.trim_start_matches('$')) {
                Some(Bound::Int(i)) => Ok(*i),
                other => Err(format!("{n:?} is not a bound id: {other:?}")),
            },
            None => Err("missing id".into()),
        }
    }

    pub(super) fn clip_id(&self, step: &Step) -> Result<Vec<u8>, String> {
        match &step.id {
            Some(IdRef::Name(n)) => Ok(self.expand(n)?.into_bytes()),
            _ => Err("clip ids are strings (a bound $name or 64 hex chars)".into()),
        }
    }

    pub(super) fn bind(&mut self, step: &Step, value: Bound) {
        if let Some(name) = &step.bind {
            self.bound.insert(name.clone(), value);
        }
    }

    pub(super) fn bind_query(
        &mut self,
        step: &Step,
        core: usize,
        query_no: u64,
        blocks: Vec<Block>,
    ) {
        let bound = Bound::Query {
            core,
            query_no,
            blocks,
        };
        self.bound.insert("last".into(), bound.clone());
        self.bind(step, bound);
    }

    pub(super) fn query(&self, name: &str) -> Result<(usize, u64, Vec<Block>), String> {
        match self.bound.get(name.trim_start_matches('$')) {
            Some(Bound::Query {
                core,
                query_no,
                blocks,
            }) => Ok((*core, *query_no, blocks.clone())),
            other => Err(format!("{name:?} is not a bound query: {other:?}")),
        }
    }

    /// Plays the whole scenario; the core is freed and every chmod restored afterwards.
    pub fn play(&mut self) -> Out {
        let result = self.play_steps();
        let cleanup = self.cleanup();
        result.and(cleanup)
    }

    fn play_steps(&mut self) -> Out {
        self.lay_out_tree()?;
        let steps = &self.scenario.steps;
        for (i, step) in steps.iter().enumerate() {
            if self.started.elapsed() > SCENARIO_CAP {
                return Err(format!("step {i}: the scenario ran past its 60 s cap"));
            }
            self.step(step, None)
                .map_err(|e| format!("step {i} ({}): {e}", step.op))?;
            self.problems()?;
        }
        self.check_extra_block()?;
        for label in 0..2 {
            self.check_after_free(label)?;
        }
        Ok(())
    }

    // Runs again on drop, so a panic mid-scenario still frees the cores and undoes every chmod
    // before the scratch folder is removed; the second run finds nothing left to do.
    fn release(&mut self) {
        for label in 0..2 {
            if let Some(live) = self.cores[label].take() {
                bridge::core_free(live.ptr);
            }
        }
        for (path, saved) in self.chmods.drain(..).rev() {
            restore_access(&path, saved);
        }
    }

    fn cleanup(&mut self) -> Out {
        let mut result = Ok(());
        self.release();
        for (name, n) in [
            ("blocks", &BLOCKS),
            ("lists", &LISTS),
            ("strings", &STRINGS),
            ("errors", &ERRORS),
        ] {
            let left = n.swap(0, Ordering::SeqCst);
            if left != 0 && result.is_ok() {
                result = Err(format!("{left} {name} were not freed exactly once"));
            }
        }
        result
    }

    fn problems(&self) -> Out {
        for rec in &self.recorders {
            let p = std::mem::take(&mut rec.state.lock().unwrap().problems);
            if let Some(first) = p.first() {
                return Err(first.clone());
            }
        }
        Ok(())
    }

    fn lay_out_tree(&mut self) -> Out {
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.data_dirs[0]).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.data_dirs[1]).map_err(|e| e.to_string())?;
        if let Some(tree) = &self.scenario.tree {
            for f in &tree.files {
                let p = self.root.join(f);
                std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
                std::fs::write(&p, b"").map_err(|e| e.to_string())?;
            }
            for d in &tree.dirs {
                std::fs::create_dir_all(self.root.join(d)).map_err(|e| e.to_string())?;
            }
            for p in &tree.packages {
                let p = self.root.join(p);
                std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
                std::fs::write(p.join("Info.plist"), b"").map_err(|e| e.to_string())?;
            }
            if let Some(g) = &tree.generate {
                for d in 0..g.dirs {
                    let dir = self.root.join(format!("d{d:04}"));
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    for f in 0..g.files_per_dir {
                        std::fs::write(dir.join(format!("f{f:05}.txt")), b"")
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        let config = self.scenario.config_toml.clone().unwrap_or_default();
        self.write_config_b()?;
        self.write_config(&config)
    }

    /// The roots rule: a text without a `[files]` table gets one naming `${root}`, so no scenario
    /// ever indexes a real folder.
    fn with_roots(&self, toml: &str) -> Result<String, String> {
        let mut text = self.expand_rep(toml, None, true)?;
        if !text.lines().any(|l| l.trim_start().starts_with("[files]")) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!(
                "[files]\nroots = [{:?}]\n",
                self.root.to_string_lossy()
            ));
        }
        Ok(text)
    }

    pub(super) fn write_config(&self, toml: &str) -> Out {
        let text = self.with_roots(toml)?;
        write_atomic(&self.data_dirs[0].join("config.toml"), text.as_bytes())
    }

    // Core "b" gets the roots rule too, so no core ever walks a real folder.
    fn write_config_b(&self) -> Out {
        let text = self.with_roots("")?;
        write_atomic(&self.data_dirs[1].join("config.toml"), text.as_bytes())
    }

    /// Ensures every configured file root stays inside the scratch folder before a scan or batch.
    pub(super) fn guard_roots(&self, label: usize) -> Out {
        let core = self.core(label)?;
        let (c, roots) = bridge::setting_get(core, b"files.roots")?;
        if !ok(&c) {
            return Ok(());
        }
        // The value is a TOML fragment, so the scratch path is compared in its escaped form.
        let scratch = toml_escape(&self.scratch.path().to_string_lossy());
        for root in roots.split('"').skip(1).step_by(2) {
            if !root.starts_with(&scratch) {
                return Err(format!("the files roots leave the scratch dir: {roots}"));
            }
        }
        Ok(())
    }

    fn check_after_free(&self, label: usize) -> Out {
        if let Some(n) = self.after_free[label] {
            let now = self.recorders[label].callbacks.load(Ordering::SeqCst);
            if now != n {
                return Err(format!(
                    "{} callbacks arrived after flash_core_free returned",
                    now - n
                ));
            }
        }
        Ok(())
    }

    pub(super) fn start(
        &mut self,
        label: usize,
        sep: Option<String>,
        flags: u64,
        flags2: u64,
        random_key: [u8; 32],
        host_services_on: bool,
    ) -> Result<Called, String> {
        self.check_after_free(label)?;
        self.after_free[label] = None;
        let separator = match sep.as_deref() {
            None => 0,
            Some(".") => u32::from(b'.'),
            Some(",") => u32::from(b','),
            Some(s) => return Err(format!("unknown decimal_separator {s:?}")),
        };
        let dir = self.data_dirs[label].to_string_lossy().into_owned();
        let rec = Arc::clone(&self.recorders[label]);
        let ctx = Arc::as_ptr(&rec).cast_mut().cast::<c_void>();
        let size = u32::try_from(size_of::<FlashConfig>()).unwrap();
        let table = self.host_services[label].table();
        let host_services = if host_services_on {
            &raw const table
        } else {
            std::ptr::null()
        };
        let (c, core) = bridge::core_new(&bridge::CoreStart {
            size,
            dir: dir.as_bytes(),
            callback: Some(callback),
            ctx,
            separator,
            flags,
            flags2,
            random_key,
            host_services,
        })?;
        self.separator[label] = sep;
        self.flags[label] = flags;
        self.flags2[label] = flags2;
        self.random_key[label] = random_key;
        self.host_services_on[label] = host_services_on;
        if ok(&c) {
            rec.core.store(core, Ordering::SeqCst);
            self.cores[label] = Some(Live { ptr: core });
        }
        Ok(c)
    }

    pub(super) fn free(&mut self, label: usize) -> Out {
        let live = self.cores[label].take().ok_or("free: no core")?;
        let started = Instant::now();
        bridge::core_free(live.ptr);
        if started.elapsed() > FREE_BUDGET {
            return Err(format!("flash_core_free took {:?}", started.elapsed()));
        }
        self.recorders[label]
            .core
            .store(std::ptr::null_mut(), Ordering::SeqCst);
        self.after_free[label] = Some(self.recorders[label].callbacks.load(Ordering::SeqCst));
        self.unchecked_query = None;
        self.floor = None;
        Ok(())
    }

    pub(super) fn check_extra_block(&mut self) -> Out {
        if let Some((label, q)) = self.floor.take() {
            let st = self.recorders[label].state.lock().unwrap();
            if let Some(old) = st.blocks.iter().find(|b| b.query_no < q) {
                return Err(format!(
                    "a block of query {} arrived after the newest query {q}'s",
                    old.query_no
                ));
            }
        }
        if let Some((label, q)) = self.unchecked_query.take() {
            let st = self.recorders[label].state.lock().unwrap();
            if st.blocks.iter().any(|b| b.query_no == q) {
                return Err(format!("unexpected block for query {q}"));
            }
            if let Some(old) = st.blocks.iter().find(|b| b.query_no < q) {
                return Err(format!(
                    "a block of the superseded query {} arrived after query {q}'s",
                    old.query_no
                ));
            }
        }
        Ok(())
    }

    /// Waits for `n` blocks of `query_no`, each with a higher `block_no`, then checks that
    /// every queued block of an older query arrived before the first of them and drops those, under
    /// one lock hold so no block can land between the check and the drop.
    pub(super) fn take_blocks(
        &self,
        label: usize,
        query_no: u64,
        n: usize,
    ) -> Result<Vec<Block>, String> {
        let mut out: Vec<Block> = Vec::new();
        while out.len() < n {
            let b = self.recorders[label]
                .wait(WAIT, |st| {
                    let at = st.blocks.iter().position(|b| b.query_no == query_no)?;
                    st.blocks.remove(at)
                })
                .ok_or_else(|| {
                    format!(
                        "block {} of {n} for query {query_no} did not arrive",
                        out.len() + 1
                    )
                })?;
            if out.last().is_some_and(|l| l.block_no >= b.block_no) {
                return Err("block_no did not increase".into());
            }
            out.push(b);
        }
        let mut st = self.recorders[label].state.lock().unwrap();
        if let Some(l) = late_older_block(&st.blocks, query_no, out[0].seq) {
            return Err(format!(
                "a block of the superseded query {} arrived after query {query_no}'s",
                l.query_no
            ));
        }
        st.blocks.retain(|b| b.query_no >= query_no);
        drop(st);
        Ok(out)
    }

    /// The barrier: flush, then one two-character root search waited for.
    pub(super) fn barrier(&mut self, label: usize) -> Out {
        let core = self.core(label)?;
        let (c, ()) = bridge::flush(core, FLUSH_TIMEOUT_MS)?;
        if !ok(&c) {
            return Err(format!("barrier flush: {}", status_name(c.status)));
        }
        self.check_extra_block()?;
        let (c, q) = bridge::search(core, b"zq", 0, 0, 0)?;
        if !ok(&c) {
            return Err(format!("barrier search: {}", status_name(c.status)));
        }
        self.take_blocks(label, q, 1)?;
        self.unchecked_query = Some((label, q));
        Ok(())
    }

    /// Runs one step; `rep` is set inside a `parallel` thread.
    pub fn step(&mut self, step: &Step, rep: Option<u32>) -> Out {
        let label = core_label(step)?;
        let none = Expect::default();
        let e = step.expect.as_ref().unwrap_or(&none);
        match step.op.as_str() {
            "start" => self.op_start(step, label),
            "restart" => self.op_restart(label),
            "free" => self.free(label),
            "flush" => self.op_flush(step, label),
            "set_clock" => self.op_set_clock(step, label),
            "abi" => Self::op_abi(step, e),
            "write_file" => self.op_write_file(step, rep),
            "mkdir" => self.op_mkdir(step),
            "remove_path" => self.op_remove_path(step),
            "rename_path" => self.op_rename_path(step),
            "write_config" => self.op_write_config(step, rep),
            "config_settle" => self.op_config_settle(step, label, rep),
            "config_file" => self.op_config_file(step, e, label),
            "apps_sync" => self.op_apps_sync(step, label, rep),
            "apps_changed" => self.op_apps_changed(step, label, rep),
            "copy" => self.op_copy(step, label, rep),
            "keys" => self.op_keys(step, e, label, rep),
            "key" => self.op_key(step, e, label),
            "files_changed" => self.op_files_changed(step, label, rep),
            "index_scan" => self.op_index_scan(step, label, rep),
            "files_set_blocked" => self.op_files_set_blocked(step, label, rep),
            "index_set_priority" => self.op_index_set_priority(step, label),
            "hotkey_fired" => self.op_hotkey_fired(step, e, label, rep),
            "search" => self.op_search(step, label, rep),
            "activate" => self.op_activate(step, e, label),
            "home" => self.op_home(step, e, label),
            "row_item_key" => self.op_row_item_key(step, e, label),
            "ranking_clear" => self.op_ranking_clear(step, label),
            "clip_get" => self.op_clip_get(step, label),
            "clip_delete" => self.op_clip_delete(step, label),
            "clip_set_pinned" => self.op_clip_set_pinned(step, label),
            "clip_clear" => self.op_clip_clear(step, e, label),
            "clip_mirror_cap" => self.op_clip_mirror_cap(step, label),
            "text_input_set" => self.op_text_input_set(step, label),
            "text_input_clear" => self.op_text_input_clear(step, label),
            "locale_set" => self.op_locale_set(step, label),
            "index_status" => self.op_index_status(step, e, label),
            "wait_event" => self.op_wait_event(step, label),
            "expect_order" => self.op_expect_order(step),
            "mark" => {
                self.op_mark(label);
                Ok(())
            }
            "expect_no_event" | "expect_events" => self.op_expect_events(step, label),
            "parallel" => self.op_parallel(step, label),
            "on_next_event" => self.op_on_next_event(step, label),
            "wait_hook" => self.op_wait_hook(e, label),
            "plugin_install" | "plugin_install_box" | "scripts_install" | "plugin_list"
            | "plugin_set_enabled" | "plugin_remove" => self.plugin_op(step, e, label),
            "misuse" => super::raw::run(self, step, label),
            "fault" => super::faults::run(self, step, label),
            _ => self.step_list_op(step, e, label, rep),
        }
    }

    fn step_list_op(&mut self, step: &Step, e: &Expect, label: usize, rep: Option<u32>) -> Out {
        match step.op.as_str() {
            "setting_get" => self.op_setting_get(step, e, label, rep),
            "setting_set" => self.op_setting_set(step, label, rep),
            "setting_describe" => self.op_setting_describe(step, e, label),
            "quicklink_add" => self.op_quicklink_add(step, e, label, rep),
            "quicklink_update" => self.op_quicklink_update(step, label, rep),
            "quicklink_remove" => self.op_quicklink_remove(step, label),
            "quicklink_list" => self.op_quicklink_list(step, e, label),
            "row_actions" => self.op_row_actions(step, e, label),
            "index_roots" => self.op_index_roots(step, e, label),
            "row_action_shortcuts" => self.op_row_action_shortcuts(step, e, label),
            "fallback_list" => self.op_fallback_list(step, e, label),
            "command_list" => self.op_command_list(step, e, label),
            "fallback_edit" => self.op_fallback_edit(step, label, rep),
            "pin_set" => self.op_pin_set(step, label, rep),
            "pin_remove" => self.op_pin_remove(step, label, rep),
            "pin_list" => self.op_pin_list(step, e, label),
            "suggestion_hide" => self.op_suggestion_hide(step, label, rep),
            "suggestion_unhide_all" => self.op_suggestion_unhide_all(step, label),
            "item_disable" => self.op_item_disable(step, label, rep),
            "item_enable" => self.op_item_enable(step, label, rep),
            "disabled_list" => self.op_disabled_list(step, e, label),
            "root_sources" => self.op_root_sources(step, e, label),
            "query_history" => self.op_query_history(step, e, label),
            "link_parse" => self.op_link_parse(step, e, label, rep),
            "link_item_block" => self.op_link_item_block(step, e, label, rep),
            "link_for" => self.op_link_for(step, e, label, rep),
            "ranking_forget" => self.op_ranking_forget(step, label, rep),
            "alias_add" => self.op_alias_add(step, label, rep),
            "alias_remove" => self.op_alias_remove(step, label, rep),
            "alias_list" | "hotkey_list" => self.op_alias_or_hotkey_list(step, e, label),
            "hotkey_set" => self.op_hotkey_set(step, label, rep),
            "hotkey_remove" => self.op_hotkey_remove(step, label, rep),
            "snippet_add" => self.op_snippet_add(step, e, label, rep),
            "snippet_update" => self.op_snippet_update(step, label, rep),
            "snippet_remove" => self.op_snippet_remove(step, label),
            "snippet_list" => self.op_snippet_list(step, e, label),
            "shortcuts_dangling" => self.op_shortcuts_dangling(step, e, label),
            "processes_set" => self.op_processes_set(step, label),
            "open_windows_set" => self.op_open_windows_set(step, label),
            "contacts_set" => self.op_contacts_set(step, label),
            "reminders_set" => self.op_reminders_set(step, label),
            "app_notes_set" => self.op_app_notes_set(step, label),
            "snippet_render" => self.op_snippet_render(step, e, label, rep),
            "menu_items_set" => self.op_menu_items_set(step, label),
            "lookup_answer" => self.op_lookup_answer(step, label),
            "lookup_clear" => self.op_lookup_clear(step, label),
            "calc_history_delete" => self.op_calc_history_delete(step, label, rep),
            "calc_history_clear" => self.op_calc_history_clear(step, e, label),
            "audio_devices_set" => self.op_audio_devices_set(step, label),
            "timer_list" => self.op_timer_list(step, e, label),
            "timer_edit" => self.op_timer_edit(step, label),
            "window_place" => self.op_window_place(step, e, label),
            "window_command_list" => self.op_window_command_list(step, e, label),
            "window_command_add" => self.op_window_command_add(step, label),
            "window_command_update" => self.op_window_command_update(step, label),
            "window_command_remove" => self.op_window_command_remove(step, label),
            "window_layout_save" => self.op_window_layout_save(step, e, label),
            "window_layout_list" => self.op_window_layout_list(step, e, label),
            "window_layout_remove" => self.op_window_layout_remove(step, label),
            "color_picked" => self.op_color_picked(step, e, label),
            "host_secret_put" => self.op_host_secret_put(step, label, rep),
            "account_get" => self.op_account_get(step, e, label),
            "account_sign_in" => self.op_account_sign_in(step, label),
            "account_sign_out" => self.op_account_sign_out(step, e, label),
            other => Err(format!("unknown op {other:?}")),
        }
    }
}

impl Drop for Player<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

/// What a TOML basic string needs escaped in a path: backslashes (every Windows path) and quotes.
pub fn toml_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// What `lock_access` changed, so `restore_access` can undo it.
#[cfg(unix)]
pub type SavedAccess = std::fs::Permissions;
/// On Windows the deny entry itself is what gets removed again, so nothing needs saving.
#[cfg(not(unix))]
#[derive(Debug, Clone, Copy)]
pub struct SavedAccess;

/// Takes rights away from a path as a fault scenario asks. `read_only` leaves listing and reading
/// but refuses new entries; `no_access` refuses listing too. Unix does it with the mode bits;
/// Windows ignores the read-only attribute on folders, so it adds a deny entry for Everyone to the
/// folder's ACL with the built-in `icacls`, which the owner can always remove again.
pub fn lock_access(path: &Path, mode: &str) -> Result<SavedAccess, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bits = match mode {
            "read_only" => 0o555,
            "no_access" => 0o000,
            m => return Err(format!("unknown access mode {m:?}")),
        };
        let before = std::fs::metadata(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .permissions();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(before)
    }
    #[cfg(not(unix))]
    {
        let rights = match mode {
            "read_only" => "(W)",
            "no_access" => "(RX,W)",
            m => return Err(format!("unknown access mode {m:?}")),
        };
        icacls(path, &["/deny", &format!("*S-1-1-0:{rights}")]).map(|()| SavedAccess)
    }
}

pub fn restore_access(path: &Path, saved: SavedAccess) {
    #[cfg(unix)]
    {
        let _ = std::fs::set_permissions(path, saved);
    }
    #[cfg(not(unix))]
    {
        let SavedAccess = saved;
        let _ = icacls(path, &["/remove:d", "*S-1-1-0"]);
    }
}

#[cfg(not(unix))]
fn icacls(path: &Path, args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("icacls")
        .arg(path)
        .args(args)
        .output()
        .map_err(|e| format!("icacls: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "icacls {} {args:?}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stdout).trim()
        ))
    }
}

/// Temp file, then rename: a reader sees the old file or the new one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Out {
    let tmp = path.with_extension("scenario-tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The smallest valid PNG (1x1, one gray pixel).
pub const PNG_1X1: [u8; 67] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x7e, 0x9b,
    0x55, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x01, 0xe5, 0x27, 0xde, 0xfc, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

#[cfg(test)]
mod tests {
    use super::{Player, lock_access, restore_access};
    use crate::scenario_player::recorder::Block;

    fn queue(p: &Player<'_>, blocks: &[(u64, u64)]) {
        let mut st = p.recorders[0].state.lock().unwrap();
        for &(query_no, seq) in blocks {
            st.blocks.push_back(Block {
                query_no,
                block_no: 1,
                rows: Vec::new(),
                seq,
            });
        }
    }

    #[test]
    fn taking_a_block_fails_on_an_older_one_that_arrived_after_it() {
        let file = super::super::load_area("cancellation").unwrap();
        let p = Player::new(&file.scenarios[0], &super::super::repo());
        // Query 2's block arrived first (seq 1), query 1's after it (seq 2).
        queue(&p, &[(2, 1), (1, 2)]);
        let err = p.take_blocks(0, 2, 1).unwrap_err();
        assert!(err.contains("superseded query 1"), "{err}");
    }

    #[test]
    fn after_parallel_an_older_block_arriving_later_fails_the_next_step() {
        let file = super::super::load_area("cancellation").unwrap();
        let mut p = Player::new(&file.scenarios[0], &super::super::repo());
        p.floor = Some((0, 5));
        queue(&p, &[(4, 9)]);
        let err = p.check_extra_block().unwrap_err();
        assert!(err.contains("query 4"), "{err}");
    }

    #[test]
    fn a_player_dropped_without_cleanup_restores_chmods_so_its_scratch_goes() {
        let file = super::super::load_area("faults").unwrap();
        let mut p = Player::new(&file.scenarios[0], &super::super::repo());
        let locked = p.scratch_dir().join("locked");
        std::fs::create_dir_all(locked.join("inside")).unwrap();
        let saved = lock_access(&locked, "no_access").unwrap();
        p.chmods.push((locked.clone(), saved));
        let scratch = p.scratch_dir().to_path_buf();
        // As on a panic inside play_steps: cleanup() never ran.
        drop(p);
        let left = scratch.exists();
        if left {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                restore_access(&locked, std::fs::Permissions::from_mode(0o755));
            }
            #[cfg(not(unix))]
            restore_access(&locked, super::SavedAccess);
            let _ = std::fs::remove_dir_all(&scratch);
        }
        assert!(!left, "the scratch folder stayed behind");
    }
}
