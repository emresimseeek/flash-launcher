//! The search worker thread: waits on the shared slot, runs plugin phases and delivers blocks.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use flash_search::{
    Boosts, CHUNK, Cancel, Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, Query, Sink,
    SinkStorage, Tier,
};
use tracing::{error, warn};

use super::deliver::{Deliver, Output};
use super::{Pending, SearchStart, Shared};
use crate::abi::{MAX_QUERY_BYTES, Scope};
use crate::core::{Event, EventSink};
use crate::notice::Notice;
use crate::plugin::{FAST_BUDGET, Plugin, PluginView, SLOW_BUDGET, Speed};
use crate::plugins::fallbacks::MAX_FALLBACK_ROWS;
use crate::ranking::{RankSnapshot, Ranking};
use crate::root::{RootRules, RootRulesHolder};
use crate::shortcuts::{Shortcuts, ShortcutsSnapshot};
use crate::sync::lock;

/// Starts the core's search thread; owns only shared state so it can outlive a core freed in a callback.
pub(crate) fn spawn(start: SearchStart) -> std::io::Result<JoinHandle<()>> {
    let plugin_count = start.plugins.len();
    let boosts = (0..plugin_count).map(|_| BoostCache::default()).collect();
    let by_scope = index_by_scope(&start.plugins);
    let id_to_index = index_by_id(&start.plugins);
    let worker = Worker {
        shared: start.shared,
        plugins: start.plugins,
        by_scope,
        id_to_index,
        ranking: start.ranking,
        shortcuts: start.shortcuts,
        root_rules: start.root_rules,
        passwords: start.passwords,
        last_scope: Scope::Root,
        events: start.events,
        core_id: start.core_id,
        aliases: Aliases::default(),
        matcher: DefaultMatcher::new(),
        folded: FoldedQuery::new(),
        candidates: Vec::new(),
        views: vec![None; plugin_count],
        active: Vec::with_capacity(plugin_count),
        alias_only: vec![false; plugin_count],
        boosts,
        storage: SinkStorage::default(),
        tail_storage: SinkStorage::default(),
        notices: VecDeque::new(),
        out: Output::default(),
    };
    thread::Builder::new()
        .name("flash-search".to_owned())
        .spawn(move || worker.run())
}

/// Precomputes the plugin indices that answer in each [`Scope`], once at worker startup.
fn index_by_scope(plugins: &[Arc<dyn Plugin>]) -> Vec<Vec<usize>> {
    let mut table = Vec::with_capacity(Scope::MAX_CODE as usize + 1);
    for code in 0..=Scope::MAX_CODE {
        let indices = match Scope::from_u32(code) {
            Some(scope) => plugins
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.answers_in(scope).then_some(i))
                .collect(),
            None => Vec::new(),
        };
        table.push(indices);
    }
    table
}

/// Precomputes `plugin.id() -> registry index` for O(1) row formatting during block delivery.
fn index_by_id(plugins: &[Arc<dyn Plugin>]) -> Vec<Option<usize>> {
    let max_id = plugins
        .iter()
        .map(|p| usize::from(p.id()))
        .max()
        .unwrap_or(0);
    let mut table = vec![None; max_id + 1];
    for (i, p) in plugins.iter().enumerate() {
        table[usize::from(p.id())].get_or_insert(i);
    }
    table
}

/// This query's alias matches, filled once per query into reused buffers; item keys
/// are reference-count clones, so nothing is allocated per query once warm.
#[derive(Default)]
struct Aliases {
    matches: Vec<(Arc<str>, Tier)>,
    keyword: Option<Arc<str>>,
    // The item the query's first word names exactly, whatever the word count: a tail plugin leaves
    // that item out, since its own row (with or without an argument) already leads.
    first_exact: Option<Arc<str>>,
}

impl Aliases {
    fn fill(&mut self, snapshot: &ShortcutsSnapshot, folded: &FoldedQuery) {
        self.matches.clear();
        self.keyword = None;
        self.first_exact = None;
        if !snapshot.has_aliases() {
            return;
        }
        snapshot.alias_matches(folded.text(), &mut self.matches);
        self.first_exact = folded
            .atoms()
            .next()
            .and_then(|first| snapshot.alias_exact(first))
            .cloned();
        if folded.atom_count() >= 2 {
            self.keyword.clone_from(&self.first_exact);
        }
    }

    /// True when this query has an exact alias or keyword alias targeting plugin `name`.
    fn has_exact_for(&self, name: &str) -> bool {
        let targets = |key: &str| {
            key.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with(':'))
        };
        self.matches
            .iter()
            .any(|(key, tier)| *tier >= Tier::Alias && targets(key))
            || self.keyword.as_deref().is_some_and(targets)
    }
}

// The slot of `item_key` when it names an item of the plugin called `name`.
fn slot_in(name: &str, view: &Arc<dyn PluginView>, item_key: &str) -> Option<u32> {
    let (plugin, id) = item_key.split_once(':')?;
    (plugin == name).then(|| view.slot_of(id)).flatten()
}

/// One plugin's ranking inputs, kept across queries. Frecency is rebuilt only when the
/// plugin's view or the ranking snapshot changed; holding the view's `Arc` keeps its address from
/// being reused while it is compared.
#[derive(Default)]
struct BoostCache {
    view: Option<Arc<dyn PluginView>>,
    generation: u64,
    disabled_gen: u64,
    disabled_slots: Vec<u32>,
    boosts: Boosts,
}

struct RefreshInputs<'a> {
    snap: &'a RankSnapshot,
    rules: &'a RootRules,
    folded: &'a str,
    aliases: &'a Aliases,
}

impl BoostCache {
    fn refresh(
        &mut self,
        index: usize,
        name: &str,
        view: &Arc<dyn PluginView>,
        inputs: &RefreshInputs<'_>,
    ) {
        let same_view = self.view.as_ref().is_some_and(|v| Arc::ptr_eq(v, view));
        if !same_view || self.generation != inputs.snap.generation() {
            self.boosts.clear_frecency();
            if let Some(stamps) = inputs.snap.frecency_of(name) {
                for (id, stamp) in stamps {
                    if let Some(slot) = view.slot_of(id) {
                        self.boosts.push_frecency(slot, *stamp);
                    }
                }
            }
            self.generation = inputs.snap.generation();
        }
        if !same_view || self.disabled_gen != inputs.rules.generation() {
            self.disabled_slots.clear();
            for id in inputs.rules.disabled_ids(index) {
                if let Some(slot) = view.slot_of(id) {
                    self.disabled_slots.push(slot);
                }
            }
            self.disabled_slots.sort_unstable();
            self.disabled_slots.dedup();
            self.disabled_gen = inputs.rules.generation();
        }
        if !same_view {
            self.view = Some(Arc::clone(view));
        }
        self.boosts.clear_picks();
        for (item_key, stamp) in inputs.snap.picks_for(inputs.folded) {
            if let Some(slot) = slot_in(name, view, item_key) {
                self.boosts.push_picks(slot, *stamp);
            }
        }
        // Cleared every query, so an alias removed since the last one cannot linger.
        self.boosts.clear_aliases();
        self.boosts.set_keyword(None);
        for (item_key, tier) in &inputs.aliases.matches {
            if let Some(slot) = slot_in(name, view, item_key) {
                self.boosts.push_alias(slot, *tier);
            }
        }
        if let Some(item_key) = &inputs.aliases.keyword {
            self.boosts.set_keyword(slot_in(name, view, item_key));
        }
        self.boosts.finish();
    }
}

struct Worker {
    shared: Arc<Shared>,
    plugins: Arc<[Arc<dyn Plugin>]>,
    // Indexed by `scope as usize`: plugin indices whose `answers_in(scope)` is true.
    by_scope: Vec<Vec<usize>>,
    // Indexed by `plugin.id() as usize`: registry index of that plugin id.
    id_to_index: Vec<Option<usize>>,
    ranking: Arc<Ranking>,
    shortcuts: Arc<Shortcuts>,
    root_rules: Arc<RootRulesHolder>,
    passwords: Option<Arc<crate::plugins::passwords::Passwords>>,
    last_scope: Scope,
    aliases: Aliases,
    events: Option<EventSink>,
    core_id: u64,
    matcher: DefaultMatcher,
    folded: FoldedQuery,
    candidates: Vec<Candidate>,
    // Fixed-length and index-aligned with `plugins`; only indices in `active` are `Some`.
    views: Vec<Option<Arc<dyn PluginView>>>,
    // Registry indices of plugins with a pinned view for the current query.
    active: Vec<usize>,
    // Fixed-length and index-aligned with `plugins`: off root source running solely for an exact alias match.
    alias_only: Vec<bool>,
    // Index-aligned with `plugins`.
    boosts: Vec<BoostCache>,
    storage: SinkStorage,
    // The tail plugins' sink buffers, kept across queries like `storage`.
    tail_storage: SinkStorage,
    // Swapped with the slot's queue, so firing reuses one buffer and holds no lock.
    notices: VecDeque<Notice>,
    out: Output,
}

impl Worker {
    fn run(mut self) {
        loop {
            match catch_unwind(AssertUnwindSafe(|| self.step())) {
                Ok(true) => {}
                Ok(false) => return,
                Err(_) => {
                    // The core must not go deaf: log and keep serving the next query.
                    self.views.fill(None);
                    self.active.clear();
                    self.notices.clear();
                    error!(target: "flash::core", core_id = self.core_id, "the search thread caught a panic");
                }
            }
        }
    }

    /// Waits for work and does it; false once the core is closing.
    fn step(&mut self) -> bool {
        let (job, is_stale) = {
            let mut slot = lock(&self.shared.slot);
            while slot.pending.is_none()
                && !slot.is_stale
                && slot.notices.is_empty()
                && slot.dangling.is_none()
                && !slot.is_closing
            {
                slot = self
                    .shared
                    .wake
                    .wait(slot)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if slot.is_closing {
                return false;
            }
            std::mem::swap(&mut slot.notices, &mut self.notices);
            (slot.pending.take(), std::mem::take(&mut slot.is_stale))
        };
        // Notices first, then the dangling pair, then the stale event, then the query, so
        // the app sees each state before the rows that depend on it.
        let dangling = loop {
            self.fire_notices();
            let mut slot = lock(&self.shared.slot);
            if slot.is_closing {
                return false;
            }
            if !slot.notices.is_empty() {
                // Posted while the others fired: they go out before the pair, which may have been
                // stored after them (a commands change posts SETTINGS_CHANGED, then recounts).
                std::mem::swap(&mut slot.notices, &mut self.notices);
                continue;
            }
            // Taken and compared in one critical section, so a change and its undo that both
            // landed before this point send nothing.
            break match slot.dangling.take() {
                Some(pair) if slot.last_fired != Some(pair) => {
                    slot.last_fired = Some(pair);
                    Some(pair)
                }
                _ => None,
            };
        };
        if let Some(pair) = dangling
            && let Some(events) = &self.events
        {
            events(Event::ShortcutsDanglingChanged(pair));
        }
        if is_stale && let Some(events) = &self.events {
            events(Event::ResultsStale);
        }
        if let Some(job) = job {
            self.query(&job);
        }
        true
    }

    fn fire_notices(&mut self) {
        while let Some(notice) = self.notices.pop_front() {
            if let Some(events) = &self.events {
                events(match notice {
                    Notice::SettingsChanged(section) => Event::SettingsChanged(section),
                    Notice::Error(err) => Event::Error(err),
                    Notice::IndexProgress(status) => Event::IndexProgress(status),
                    Notice::PluginAction {
                        plugin,
                        action,
                        origin,
                    } => Event::PluginAction {
                        plugin,
                        action,
                        origin,
                    },
                    Notice::PluginsChanged => Event::PluginsChanged,
                    Notice::ProgramDone(done) => Event::ProgramDone(done),
                    Notice::SecretReady(ready) => Event::SecretReady(ready),
                    Notice::VaultState(state) => Event::VaultState(state),
                    Notice::PluginSecretsWanted(plugin) => Event::PluginSecretsWanted(plugin),
                    Notice::StoreChanged => Event::StoreChanged,
                    Notice::StoreAlert(event) => Event::StoreNotice(event),
                    Notice::PageState { plugin, page_no } => Event::PageState { plugin, page_no },
                    Notice::PluginImage { plugin, image_ref } => {
                        Event::PluginImage { plugin, image_ref }
                    }
                    Notice::PluginMenuChanged(plugin) => Event::PluginMenuChanged(plugin),
                    Notice::OAuthChanged(plugin) => Event::OAuthChanged(plugin),
                    Notice::ImageTextWanted(req) => Event::ImageTextWanted(req),
                    Notice::CalendarChanged { notices } => Event::CalendarChanged { notices },
                    Notice::NotesChanged => Event::NotesChanged,
                    Notice::FocusChanged => Event::FocusChanged,
                    Notice::DictationChanged => Event::DictationChanged,
                    Notice::AiChanged => Event::AiChanged,
                    Notice::McpChanged => Event::McpChanged,
                    Notice::BrowserBridgeChanged => Event::BrowserBridgeChanged,
                    Notice::StudioChanged => Event::StudioChanged,
                    Notice::AgentsChanged => Event::AgentsChanged,
                    Notice::TimersChanged => Event::PluginAction {
                        plugin: String::new(),
                        action: crate::action::Action::TimersChanged,
                        origin: crate::abi::PLUGIN_ACTION_ORIGIN_MENU,
                    },
                    Notice::PluginHostCall(req) => Event::PluginHostCall(req),
                    Notice::PluginToast(toast) => Event::PluginToast(toast),
                });
            }
        }
    }

    fn track_scope_transition(&mut self, scope: Scope) {
        if scope == self.last_scope {
            return;
        }
        if let (Some(passwords), Some(prev)) = (
            &self.passwords,
            crate::plugins::passwords::Provider::from_scope(self.last_scope),
        ) {
            passwords.on_scope_left(prev);
        }
        self.last_scope = scope;
    }

    fn query(&mut self, job: &Pending) {
        self.track_scope_transition(job.scope);
        // A multiline plugin scope's text may run past MAX_QUERY_BYTES, but only the plugin needs
        // those bytes: folding and frizbee, whose matrices grow with every needle byte, keep the
        // same bound in every scope.
        let fold_end = job.text.floor_char_boundary(MAX_QUERY_BYTES);
        self.folded.set(job.text.get(..fold_end).unwrap_or(""));
        let browse = self.folded.is_empty();
        let is_root = job.scope == Scope::Root;
        if browse && is_root {
            // The empty root query still gets its (empty) block, from this thread like every
            // other.
            let ctx = Deliver {
                shared: &self.shared,
                events: self.events.as_ref(),
                plugins: &self.plugins,
                id_to_index: &self.id_to_index,
                core_id: self.core_id,
                job,
            };
            ctx.deliver(
                &mut self.out,
                &self.folded,
                &mut self.matcher,
                &[],
                &[],
                &[],
            );
            return;
        }
        if !browse {
            self.matcher.prepare(&self.folded);
        }
        let mut rules = is_root.then(|| self.root_rules.load());
        // Loaded before `pin_views` in root so off root sources can still answer exact aliases.
        if is_root {
            self.aliases.fill(&self.shortcuts.snapshot(), &self.folded);
        }
        let plan = self.pin_for_query(job, browse, rules.as_deref().map(Arc::as_ref));
        if plan.any_learns() && rules.is_none() {
            rules = Some(self.root_rules.load());
        }
        let rules_ref = rules.as_deref().map(Arc::as_ref);
        self.prepare_boosts(is_root, plan, rules_ref);
        let cancel = Cancel {
            latest: &self.shared.latest,
            own: job.query_no,
            closing: &self.shared.is_closing,
        };
        let mut sink = Sink::from_storage(
            std::mem::take(&mut self.storage),
            (job.offset + job.limit) as usize,
            Some(cancel),
        );
        let mut tail = Sink::from_storage(
            std::mem::take(&mut self.tail_storage),
            MAX_FALLBACK_ROWS,
            Some(cancel),
        );
        let ctx = Deliver {
            shared: &self.shared,
            events: self.events.as_ref(),
            plugins: &self.plugins,
            id_to_index: &self.id_to_index,
            core_id: self.core_id,
            job,
        };
        let mut group = Group {
            folded: &self.folded,
            matcher: &mut self.matcher,
            candidates: &mut self.candidates,
            boosts: &self.boosts,
            rules: rules_ref,
            alias_only: &self.alias_only,
            active: &self.active,
        };
        execute_phases(
            &ctx,
            &self.views,
            &mut group,
            &mut sink,
            &mut tail,
            plan,
            &mut self.out,
        );
        let storage = sink.into_storage();
        let tail_storage = tail.into_storage();
        self.finish_query(job.scope, storage, tail_storage);
    }

    fn pin_for_query(
        &mut self,
        job: &Pending,
        browse: bool,
        rules: Option<&RootRules>,
    ) -> QueryPlan {
        let scope_plugins = self
            .by_scope
            .get(job.scope as usize)
            .map_or(&[][..], Vec::as_slice);
        let shape = QueryShape {
            scope: job.scope,
            is_browse: browse,
            folded: &self.folded,
            core_id: self.core_id,
            plugin: &job.plugin,
            clip_kinds: job.clip_kinds,
            tag: &job.tag,
            query_no: job.query_no,
            scope_plugins,
        };
        pin_views(
            &self.plugins,
            shape,
            rules,
            &self.aliases,
            &mut self.alias_only,
            &mut self.active,
            &mut self.views,
        )
    }

    fn prepare_boosts(&mut self, is_root: bool, plan: QueryPlan, rules: Option<&RootRules>) {
        if !plan.needs_boosts() {
            return;
        }
        if !is_root {
            self.aliases.fill(&self.shortcuts.snapshot(), &self.folded);
        }
        refresh_boosts(
            &self.plugins,
            &self.active,
            &self.views,
            &mut self.boosts,
            BoostInputs {
                ranking: &self.ranking,
                rules,
                folded: &self.folded,
                aliases: &self.aliases,
                any_learns: plan.any_learns(),
            },
        );
    }

    fn finish_query(&mut self, scope: Scope, storage: SinkStorage, tail_storage: SinkStorage) {
        self.storage = storage;
        self.tail_storage = tail_storage;
        // Dropping the pins here lets an old snapshot go as soon as a newer one replaced it.
        for &index in &self.active {
            self.views[index] = None;
        }
        self.active.clear();
        if let (Some(passwords), Some(provider)) = (
            self.passwords.as_ref(),
            crate::plugins::passwords::Provider::from_scope(scope),
        ) {
            passwords.on_scope_entered(provider, false);
        }
    }
}

/// Phase and boost flags computed while pinning the participating plugins for one query.
#[derive(Clone, Copy, Default)]
struct QueryPlan(u8);

impl QueryPlan {
    const HAS_FAST: u8 = 1 << 0;
    const HAS_SLOW: u8 = 1 << 1;
    const ANY_LEARNS: u8 = 1 << 2;
    const ANY_TAIL: u8 = 1 << 3;

    fn set(&mut self, flag: u8, on: bool) {
        if on {
            self.0 |= flag;
        }
    }

    fn has_fast(self) -> bool {
        self.0 & Self::HAS_FAST != 0
    }

    fn has_slow(self) -> bool {
        self.0 & Self::HAS_SLOW != 0
    }

    fn any_learns(self) -> bool {
        self.0 & Self::ANY_LEARNS != 0
    }

    fn any_tail(self) -> bool {
        self.0 & Self::ANY_TAIL != 0
    }

    fn needs_boosts(self) -> bool {
        self.0 & (Self::ANY_LEARNS | Self::ANY_TAIL) != 0
    }
}

/// Runs the tail, fast, and optional slow search phases and delivers their blocks.
fn execute_phases<'v>(
    ctx: &Deliver<'_>,
    views: &'v [Option<Arc<dyn PluginView>>],
    group: &mut Group<'v>,
    sink: &mut Sink<'v>,
    tail: &mut Sink<'v>,
    plan: QueryPlan,
    out: &mut Output,
) {
    if plan.any_tail() {
        run_tails(ctx, views, group, tail);
    }
    let tail_hits: &[Hit<'_>] = tail.finish();
    run_group(ctx, Phase::Fast, views, group, sink);
    if !sink.superseded() {
        let deliver = |out: &mut Output, group: &mut Group<'_>, sink: &mut Sink<'_>| {
            ctx.deliver(
                out,
                group.folded,
                group.matcher,
                sink.finish(),
                tail_hits,
                views,
            );
        };
        if plan.has_slow() && plan.has_fast() {
            deliver(out, group, sink);
        }
        let slow_panicked = plan.has_slow() && run_group(ctx, Phase::Slow, views, group, sink);
        if !sink.superseded() && !slow_panicked {
            deliver(out, group, sink);
        }
    }
}

/// What decides which plugins take part in one query.
#[derive(Clone, Copy)]
struct QueryShape<'q> {
    scope: Scope,
    /// The query is empty: the scope's plugins list their items instead of matching.
    is_browse: bool,
    folded: &'q FoldedQuery,
    core_id: u64,
    /// The installed plugin a plugin-scope query asks; empty otherwise.
    plugin: &'q str,
    clip_kinds: u32,
    tag: &'q str,
    query_no: u64,
    /// Registry indices eligible for `scope`.
    scope_plugins: &'q [usize],
}

/// Decides once per query which scope-eligible plugins take part, pins their views, and records
/// whether fast/slow phases, ranking boosts, or tail plugins apply. A slow plugin whose view
/// panicked still sets `has_slow` so the caller delivers the expected block.
fn pin_views(
    plugins: &[Arc<dyn Plugin>],
    shape: QueryShape<'_>,
    rules: Option<&RootRules>,
    aliases: &Aliases,
    alias_only: &mut [bool],
    active: &mut Vec<usize>,
    views: &mut [Option<Arc<dyn PluginView>>],
) -> QueryPlan {
    let QueryShape {
        scope,
        is_browse: browse,
        folded,
        scope_plugins,
        ..
    } = shape;
    let is_root = scope == Scope::Root;
    active.clear();
    let mut plan = QueryPlan::default();
    for &index in scope_plugins {
        let p = &plugins[index];
        let runs = if is_root {
            let off = rules.is_some_and(|r| r.is_source_off(index));
            if off {
                let exact_alias = !browse && aliases.has_exact_for(p.name());
                alias_only[index] = exact_alias;
                exact_alias
            } else {
                alias_only[index] = false;
                browse || p.runs_for(scope, folded)
            }
        } else {
            browse || p.runs_for(scope, folded)
        };
        if !runs {
            continue;
        }
        let is_tail = p.tail();
        if !is_tail {
            let speed = p.speed();
            plan.set(
                QueryPlan::HAS_SLOW,
                Phase::Slow.includes(speed) && (!browse || p.slow_on_browse()),
            );
            plan.set(QueryPlan::HAS_FAST, Phase::Fast.includes(speed));
        }
        if let Some(view) = pin_view(p.as_ref(), shape) {
            views[index] = Some(view);
            active.push(index);
            plan.set(QueryPlan::ANY_LEARNS, p.learns());
            plan.set(QueryPlan::ANY_TAIL, is_tail);
        }
    }
    plan
}

/// Query-wide inputs shared across active plugins when refreshing ranking boosts.
#[derive(Clone, Copy)]
struct BoostInputs<'a> {
    ranking: &'a Ranking,
    rules: Option<&'a RootRules>,
    folded: &'a FoldedQuery,
    aliases: &'a Aliases,
    any_learns: bool,
}

/// Refreshes every active learning or tail plugin's ranking inputs for this query.
fn refresh_boosts(
    plugins: &[Arc<dyn Plugin>],
    active: &[usize],
    views: &[Option<Arc<dyn PluginView>>],
    boosts: &mut [BoostCache],
    ctx: BoostInputs<'_>,
) {
    // One lock-free load per query when at least one active plugin learns.
    let snapshot = ctx.any_learns.then(|| ctx.ranking.snapshot());
    for &index in active {
        let Some(view) = &views[index] else {
            continue;
        };
        let plugin = &plugins[index];
        let cache = &mut boosts[index];
        // A plugin that does not learn has no ranking data or disabled slots, and caching its view
        // would keep an old snapshot alive between its queries.
        if plugin.learns()
            && let (Some(snap), Some(rules)) = (snapshot.as_ref(), ctx.rules)
        {
            let inputs = RefreshInputs {
                snap,
                rules,
                folded: ctx.folded.text(),
                aliases: ctx.aliases,
            };
            cache.refresh(index, plugin.name(), view, &inputs);
        } else if plugin.tail() {
            // A tail plugin's stable ids are the item keys it points at, so its own slot of the
            // first word's alias target is a lookup, with nothing kept between queries.
            cache.boosts.clear_aliases();
            cache.boosts.set_keyword(
                ctx.aliases
                    .first_exact
                    .as_deref()
                    .and_then(|key| view.slot_of(key)),
            );
        }
    }
    drop(snapshot);
}

/// Pins one plugin's view for this query; a panic leaves that plugin out instead of the query.
fn pin_view(plugin: &dyn Plugin, shape: QueryShape<'_>) -> Option<Arc<dyn PluginView>> {
    let pinned = catch_unwind(AssertUnwindSafe(|| {
        plugin.view_in(
            shape.scope,
            shape.plugin,
            shape.clip_kinds,
            shape.tag,
            shape.query_no,
        )
    }));
    if pinned.is_err() {
        error!(target: "flash::core", core_id = shape.core_id, plugin = plugin.name(), "plugin view panicked");
    }
    pinned.ok()
}

/// What every plugin of one query borrows in turn.
struct Group<'a> {
    folded: &'a FoldedQuery,
    matcher: &'a mut DefaultMatcher,
    candidates: &'a mut Vec<Candidate>,
    // Index-aligned with the plugins.
    boosts: &'a [BoostCache],
    rules: Option<&'a RootRules>,
    alias_only: &'a [bool],
    active: &'a [usize],
}

/// The two phases of a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// `Fast` plugins and the RAM half of `FastThenSlow` ones; its rows go out first.
    Fast,
    /// `Slow` plugins and the disk half of `FastThenSlow` ones; its block replaces the first.
    Slow,
}

impl Phase {
    fn includes(self, speed: Speed) -> bool {
        match self {
            Phase::Fast => speed != Speed::Slow,
            Phase::Slow => speed.has_slow_phase(),
        }
    }
}

/// Lets every tail plugin of the query push its rows into `tail`, in registry order. A panic drops
/// that plugin's rows only.
fn run_tails<'v>(
    ctx: &Deliver<'_>,
    views: &'v [Option<Arc<dyn PluginView>>],
    group: &mut Group<'_>,
    tail: &mut Sink<'v>,
) {
    for &index in group.active {
        let Some(view) = &views[index] else {
            continue;
        };
        let plugin = &ctx.plugins[index];
        if !plugin.tail() || tail.superseded() {
            continue;
        }
        let cache = &group.boosts[index];
        let mut q = Query {
            raw: &ctx.job.text,
            folded: group.folded,
            matcher: &mut *group.matcher,
            candidates: &mut *group.candidates,
            chunk: CHUNK,
            boosts: &cache.boosts,
        };
        if catch_unwind(AssertUnwindSafe(|| view.search(&mut q, tail))).is_err() {
            tail.remove_plugin(plugin.id());
            error!(target: "flash::core", core_id = ctx.core_id, plugin = plugin.name(), "plugin search panicked");
        }
    }
}

/// Runs every plugin of `phase` in registry order. True when a `FastThenSlow` plugin's slow half
/// panicked, so the caller keeps the first block.
fn run_group<'v>(
    ctx: &Deliver<'_>,
    phase: Phase,
    views: &'v [Option<Arc<dyn PluginView>>],
    group: &mut Group<'v>,
    sink: &mut Sink<'v>,
) -> bool {
    let mut slow_half_panicked = false;
    let is_root = ctx.job.scope == Scope::Root;
    for &index in group.active {
        let Some(view) = &views[index] else {
            continue;
        };
        let plugin = &ctx.plugins[index];
        if plugin.tail() {
            continue;
        }
        let speed = plugin.speed();
        if !phase.includes(speed) {
            continue;
        }
        if sink.superseded() {
            return slow_half_panicked;
        }
        let cache = &group.boosts[index];
        let second_half = phase == Phase::Slow && speed == Speed::FastThenSlow;
        let started = Instant::now();
        let budget = match phase {
            Phase::Fast => FAST_BUDGET,
            Phase::Slow => SLOW_BUDGET,
        };
        sink.set_deadline(Some(started + budget));
        sink.set_plugin_cap(plugin.row_cap(ctx.job.scope).map(|cap| (plugin.id(), cap)));
        let floor = if is_root {
            let alias_floor = group
                .alias_only
                .get(index)
                .copied()
                .unwrap_or(false)
                .then_some(Tier::Alias);
            plugin
                .min_tier(ctx.job.scope)
                .into_iter()
                .chain(group.rules.and_then(RootRules::floor))
                .chain(alias_floor)
                .max()
        } else {
            plugin.min_tier(ctx.job.scope)
        };
        sink.set_floor(floor);
        sink.set_excluded(is_root.then_some(cache.disabled_slots.as_slice()));
        let mut q = Query {
            raw: &ctx.job.text,
            folded: group.folded,
            matcher: &mut *group.matcher,
            candidates: &mut *group.candidates,
            chunk: CHUNK,
            boosts: &cache.boosts,
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            if second_half {
                view.search_slow(&mut q, sink);
            } else {
                view.search(&mut q, sink);
            }
        }));
        sink.set_deadline(None);
        sink.set_plugin_cap(None);
        sink.set_floor(None);
        sink.set_excluded(None);
        let elapsed = started.elapsed();
        if outcome.is_err() {
            // One bad plugin must not blank the list: drop its rows, keep the others.
            sink.remove_plugin(plugin.id());
            slow_half_panicked |= second_half;
            error!(target: "flash::core", core_id = ctx.core_id, plugin = plugin.name(), "plugin search panicked");
        } else if elapsed >= budget && !sink.superseded() {
            warn!(
                target: "flash::core",
                core_id = ctx.core_id,
                plugin = plugin.name(),
                elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                kind = "Timeout",
                "plugin search cut at its time budget"
            );
        }
    }
    slow_half_panicked
}
