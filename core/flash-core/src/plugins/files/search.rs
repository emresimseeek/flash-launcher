//! File search: the name loop over the index, on the search thread alone or
//! with scoped workers over chunks, narrowed by folders after '/'.

use std::sync::MutexGuard;
use std::sync::atomic::{AtomicUsize, Ordering};

use flash_index::IndexKeys;
use flash_search::{
    CHUNK, Candidate, DefaultMatcher, FoldedQuery, KeySource, Matcher, Query, Sink, SinkStorage,
    push_alias_hits, search_source,
};

use super::{FilesView, PARALLEL_FROM, SearchKit};
use crate::abi::PluginId;

/// What one worker of a parallel search owns, reused across queries.
#[derive(Default)]
pub(crate) struct WorkerKit {
    matcher: DefaultMatcher,
    candidates: Vec<Candidate>,
    storage: SinkStorage,
}

/// The '/' split: the folders before the last '/' and the name after it.
struct Split<'q> {
    name: FoldedQuery,
    segments: Vec<&'q str>,
}

fn split(folded: &FoldedQuery) -> Option<Split<'_>> {
    let text = folded.text();
    let at = text.rfind('/')?;
    let mut name = FoldedQuery::new();
    name.set(&text[at + 1..]);
    let segments = text[..at]
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    Some(Split { name, segments })
}

fn visible_keys<'v, 'q>(
    view: &'v FilesView,
    segments: &'q [&'q str],
    hidden: [u32; 2],
) -> IndexKeys<'v, 'q> {
    view.index
        .keys(segments)
        .hiding_apps_in(hidden)
        .hiding(view.hidden.as_deref())
}

fn run_with_aliases<'v>(
    keys: &IndexKeys<'v, '_>,
    kit: &SearchKit,
    q: &mut Query<'_>,
    out: &mut Sink<'v>,
) {
    run(keys, kit, q, out);
    push_alias_hits(keys, PluginId::FILES, q, out);
}

#[cfg(test)]
fn note_thread(kit: &SearchKit) {
    crate::sync::lock(&kit.threads_seen)
        .push(std::thread::current().name().unwrap_or("worker").to_owned());
}

pub(super) fn search<'v>(
    view: &'v FilesView,
    kit: &SearchKit,
    q: &mut Query<'_>,
    out: &mut Sink<'v>,
) {
    if q.folded.is_empty() || view.index.is_empty() {
        return;
    }
    // Only the root list caps file rows, and the core sets that cap before this search, so a
    // capped search is a root search: there the app list already shows the apps of the two
    // application folders.
    let hidden = if out.plugin_cap().is_some() {
        view.app_dirs
    } else {
        [flash_index::NO_PARENT; 2]
    };
    let Some(slash) = split(q.folded) else {
        let keys = visible_keys(view, &[], hidden);
        run_with_aliases(&keys, kit, q, out);
        return;
    };
    // An empty name part ("projects/") would list folders; browsing is not decided.
    if slash.name.is_empty() {
        return;
    }
    let keys = visible_keys(view, &slash.segments, hidden);
    q.matcher.prepare(&slash.name);
    {
        let mut name_q = Query {
            raw: q.raw,
            folded: &slash.name,
            matcher: &mut *q.matcher,
            candidates: &mut *q.candidates,
            chunk: q.chunk,
            boosts: q.boosts,
        };
        run_with_aliases(&keys, kit, &mut name_q, out);
    }
    // Later plugins and the block's highlights expect the matcher prepared for the whole query.
    q.matcher.prepare(q.folded);
}

fn lock_pool(kit: &SearchKit) -> MutexGuard<'_, Vec<WorkerKit>> {
    crate::sync::lock(&kit.pool)
}

fn run<'v>(keys: &IndexKeys<'v, '_>, kit: &SearchKit, q: &mut Query<'_>, out: &mut Sink<'v>) {
    let total = keys.len_keys();
    let workers = kit.workers;
    if workers <= 1 || total < PARALLEL_FROM {
        #[cfg(test)]
        note_thread(kit);
        search_source(
            keys,
            PluginId::FILES,
            0..u32::try_from(total).unwrap_or(u32::MAX),
            q,
            out,
        );
        return;
    }
    let chunk = q.chunk.clamp(1, CHUNK);
    let chunks = total.div_ceil(chunk);
    let next = AtomicUsize::new(0);
    let mut kits: Vec<WorkerKit> = {
        let mut pool = lock_pool(kit);
        (1..workers)
            .map(|_| pool.pop().unwrap_or_default())
            .collect()
    };
    for k in &mut kits {
        k.matcher.prepare(q.folded);
    }
    let claim = |q: &mut Query<'_>, sink: &mut Sink<'v>| {
        loop {
            let c = next.fetch_add(1, Ordering::Relaxed);
            if c >= chunks || sink.cancelled() {
                break;
            }
            let start = u32::try_from(c * chunk).unwrap_or(u32::MAX);
            let end = u32::try_from(((c + 1) * chunk).min(total)).unwrap_or(u32::MAX);
            #[cfg(test)]
            note_thread(kit);
            search_source(keys, PluginId::FILES, start..end, q, sink);
        }
    };
    let mut forks: Vec<Sink<'v>> = kits
        .iter_mut()
        .map(|k| out.fork(std::mem::take(&mut k.storage)))
        .collect();
    std::thread::scope(|scope| {
        for (k, fork) in kits.iter_mut().zip(forks.iter_mut()) {
            let claim = &claim;
            let folded = q.folded;
            let boosts = q.boosts;
            let raw = q.raw;
            scope.spawn(move || {
                let mut wq = Query {
                    raw,
                    folded,
                    matcher: &mut k.matcher,
                    candidates: &mut k.candidates,
                    chunk,
                    boosts,
                };
                claim(&mut wq, fork);
            });
        }
        claim(q, out);
    });
    for (k, mut fork) in kits.iter_mut().zip(forks) {
        out.absorb(&mut fork);
        k.storage = fork.into_storage();
    }
    lock_pool(kit).extend(kits);
}

#[cfg(test)]
mod tests {
    use flash_search::FoldedQuery;

    use super::split;

    #[test]
    fn a_slash_splits_folders_from_the_name() {
        let mut q = FoldedQuery::new();
        q.set("PROJECTS/bdgt");
        let s = split(&q).unwrap();
        assert_eq!(s.segments, ["projects"]);
        assert_eq!(s.name.text(), "bdgt");
        q.set("a//b/ notes");
        let s = split(&q).unwrap();
        assert_eq!(s.segments, ["a", "b"]);
        assert_eq!(s.name.text(), "notes");
        q.set("projects/");
        assert!(split(&q).unwrap().name.is_empty());
        q.set("bdgt");
        assert!(split(&q).is_none());
    }
}
