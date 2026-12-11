//! The ranking service: frecency and query picks for every plugin's items.
//!
//! It is a core service and not a search plugin because it orders the hits of all plugins.
//! It owns migration step 1. The RAM mirror is one arc-swap snapshot, so the search thread reads
//! it without a lock; a pick builds the next snapshot and hands two absolute-stamp writes to
//! the writer thread, never waiting on disk.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::bump;
use flash_store::{RankRows, WriteOp};

/// One plugin's frecency stamps by stable id.
pub(crate) type PluginStamps = HashMap<Arc<str>, f64>;
/// Every pick for one folded query: `(item key, stamp)`.
pub(crate) type QueryPicks = Arc<[(Arc<str>, f64)]>;

/// Maximum recently launched item keys kept in RAM (newest first) for the Home Recent section.
const MAX_RECENT_ITEMS: usize = 32;

/// The RAM mirror of the ranking tables, one immutable version.
#[derive(Debug, Default)]
pub(crate) struct RankSnapshot {
    // +1 per change, so the search thread can tell whether its cached boosts are still current.
    generation: u64,
    // Plugin name -> stable id -> stamp. Partitioned by plugin, so a pick copies one inner map and
    // only bumps reference counts for the others.
    frecency: HashMap<Arc<str>, Arc<PluginStamps>>,
    // Folded query -> [(item key, stamp)].
    picks: HashMap<Arc<str>, QueryPicks>,
    // Most recently activated item keys (`plugin:stable-id`), newest first, deduplicated.
    recent: Vec<Arc<str>>,
}

impl RankSnapshot {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The frecency stamps of `plugin`'s items.
    pub(crate) fn frecency_of(&self, plugin: &str) -> Option<&PluginStamps> {
        self.frecency.get(plugin).map(Arc::as_ref)
    }

    /// Every pick for exactly this folded query.
    pub(crate) fn picks_for(&self, folded_query: &str) -> &[(Arc<str>, f64)] {
        self.picks.get(folded_query).map_or(&[], |p| p)
    }

    /// Most recently launched item keys (`plugin:stable-id`), newest first.
    pub(crate) fn recent(&self) -> &[Arc<str>] {
        &self.recent
    }
}

fn push_recent(current: &[Arc<str>], item_key: &str) -> Vec<Arc<str>> {
    let mut next = Vec::with_capacity((current.len() + 1).min(MAX_RECENT_ITEMS));
    next.push(Arc::from(item_key));
    for existing in current {
        if next.len() >= MAX_RECENT_ITEMS {
            break;
        }
        if &**existing != item_key {
            next.push(Arc::clone(existing));
        }
    }
    next
}

fn rename_recent(current: &[Arc<str>], old_key: &str, new_key: &str) -> Vec<Arc<str>> {
    current
        .iter()
        .map(|key| {
            if &**key == old_key {
                Arc::from(new_key)
            } else {
                Arc::clone(key)
            }
        })
        .collect()
}

// Keys without a ':' cannot belong to any plugin; they are kept under "" so they survive and
// never match.
fn split_key(item_key: &str) -> (&str, &str) {
    item_key.split_once(':').unwrap_or(("", item_key))
}

/// The frecency maps of `current` with `item_key` bumped at `now_days`, and its new stamp. Only
/// the item's own plugin map is copied.
fn bumped_frecency(
    current: &RankSnapshot,
    item_key: &str,
    now_days: f64,
) -> (HashMap<Arc<str>, Arc<PluginStamps>>, f64) {
    let (plugin, id) = split_key(item_key);
    let mut frecency = current.frecency.clone();
    let mut stamps = current
        .frecency
        .get(plugin)
        .map_or_else(PluginStamps::new, |m| PluginStamps::clone(m));
    let stamp = bump(stamps.get(id).copied(), now_days);
    stamps.insert(Arc::from(id), stamp);
    frecency.insert(Arc::from(plugin), Arc::new(stamps));
    (frecency, stamp)
}

/// The ranking service of one core.
pub(crate) struct Ranking {
    current: ArcSwap<RankSnapshot>,
    // Serialises picks; readers never take it.
    write: Mutex<()>,
}

impl Ranking {
    /// Runs `f` while this lock is held, for the key-path independence test.
    #[cfg(test)]
    pub(crate) fn test_while_locked(&self, f: impl FnOnce()) {
        let _held = crate::sync::lock(&self.write);
        f();
    }

    /// The mirror of the rows loaded at start-up. Rows of plugins unknown today stay, because a
    /// later plugin may own them.
    pub(crate) fn from_rows(rows: RankRows) -> Ranking {
        let mut recent_seed: Vec<(f64, Arc<str>)> = Vec::with_capacity(rows.frecency.len());
        let mut frecency: HashMap<Arc<str>, PluginStamps> = HashMap::new();
        for (item_key, stamp) in rows.frecency {
            recent_seed.push((stamp, Arc::from(item_key.as_str())));
            let (plugin, id) = split_key(&item_key);
            frecency
                .entry(Arc::from(plugin))
                .or_default()
                .insert(Arc::from(id), stamp);
        }
        recent_seed.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.as_ref().cmp(b.1.as_ref()))
        });
        let recent: Vec<Arc<str>> = recent_seed
            .into_iter()
            .take(MAX_RECENT_ITEMS)
            .map(|(_, key)| key)
            .collect();
        let mut picks: HashMap<Arc<str>, Vec<(Arc<str>, f64)>> = HashMap::new();
        for (query, item_key, stamp) in rows.picks {
            picks
                .entry(Arc::from(query))
                .or_default()
                .push((Arc::from(item_key), stamp));
        }
        let snapshot = RankSnapshot {
            generation: 0,
            frecency: frecency
                .into_iter()
                .map(|(k, v)| (k, Arc::new(v)))
                .collect(),
            picks: picks.into_iter().map(|(k, v)| (k, Arc::from(v))).collect(),
            recent,
        };
        Ranking {
            current: ArcSwap::from_pointee(snapshot),
            write: Mutex::new(()),
        }
    }

    /// The current mirror; lock-free.
    pub(crate) fn snapshot(&self) -> Arc<RankSnapshot> {
        self.current.load_full()
    }

    /// Forgets every learned row. `commit` writes the delete and runs with the write
    /// lock held, so no pick can land between the disk delete and the RAM swap (lock order
    /// ranking, then writer). On failure RAM stays as it was.
    pub(crate) fn clear(
        &self,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), crate::error::Error>,
    ) -> Result<(), crate::error::Error> {
        let _guard = crate::sync::lock(&self.write);
        commit(vec![WriteOp::RankingClear])?;
        let current = self.current.load_full();
        // A new generation, so every plugin's boost cache rebuilds from the empty maps.
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency: HashMap::new(),
            picks: HashMap::new(),
            recent: Vec::new(),
        }));
        Ok(())
    }

    /// One use of `item_key` picked for `folded_query` at `now_days`: bumps both stamps,
    /// publishes the next snapshot and hands the two absolute writes to `send`.
    ///
    /// `send` runs before the lock is released. Each write carries an absolute stamp, so writes of
    /// two picks of one item must reach the writer in the order the stamps were computed, or the
    /// older stamp lands last and the disk stays one pick behind RAM.
    pub(crate) fn record(
        &self,
        item_key: &str,
        folded_query: &str,
        now_days: f64,
        send: impl FnOnce([WriteOp; 2]),
    ) {
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let (frecency, frecency_stamp) = bumped_frecency(&current, item_key, now_days);

        let mut picks = current.picks.clone();
        let mut entries: Vec<(Arc<str>, f64)> = current
            .picks
            .get(folded_query)
            .map_or_else(Vec::new, |p| p.to_vec());
        let pick_stamp =
            if let Some((_, stamp)) = entries.iter_mut().find(|(key, _)| &**key == item_key) {
                *stamp = bump(Some(*stamp), now_days);
                *stamp
            } else {
                let stamp = bump(None, now_days);
                entries.push((Arc::from(item_key), stamp));
                stamp
            };
        picks.insert(Arc::from(folded_query), Arc::from(entries));

        let recent = push_recent(&current.recent, item_key);
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency,
            picks,
            recent,
        }));
        send([
            WriteOp::Frecency {
                item_key: item_key.to_owned(),
                stamp: frecency_stamp,
            },
            WriteOp::Pick {
                query: folded_query.to_owned(),
                item_key: item_key.to_owned(),
                stamp: pick_stamp,
            },
        ]);
    }

    /// One use of `item_key` with no query behind it (a hotkey launch, or a pick whose row carried
    /// an argument): the frecency half of [`Ranking::record`], with the same lock order and
    /// snapshot rules.
    pub(crate) fn record_use(
        &self,
        item_key: &str,
        now_days: f64,
        send: impl FnOnce([WriteOp; 1]),
    ) {
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let (frecency, stamp) = bumped_frecency(&current, item_key, now_days);
        let recent = push_recent(&current.recent, item_key);
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency,
            picks: current.picks.clone(),
            recent,
        }));
        send([WriteOp::Frecency {
            item_key: item_key.to_owned(),
            stamp,
        }]);
    }

    /// Drops the frecency stamp and every query pick of `item_key`, updating RAM first and
    /// handing the delete ops to `send` under the write lock. Returns `false` and writes nothing
    /// when nothing is learned for `item_key`.
    pub(crate) fn forget(&self, item_key: &str, send: impl FnOnce(Vec<WriteOp>)) -> bool {
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let (plugin, id) = split_key(item_key);
        let mut ops = Vec::new();

        let mut frecency = current.frecency.clone();
        if let Some(map) = current.frecency.get(plugin)
            && map.contains_key(id)
        {
            let mut stamps = PluginStamps::clone(map);
            stamps.remove(id);
            if stamps.is_empty() {
                frecency.remove(plugin);
            } else {
                frecency.insert(Arc::from(plugin), Arc::new(stamps));
            }
            ops.push(WriteOp::FrecencyDelete {
                item_key: item_key.to_owned(),
            });
        }

        let mut picks = current.picks.clone();
        for (query, entries) in &current.picks {
            if !entries.iter().any(|(key, _)| &**key == item_key) {
                continue;
            }
            let next: Vec<(Arc<str>, f64)> = entries
                .iter()
                .filter(|(key, _)| &**key != item_key)
                .map(|(k, s)| (Arc::clone(k), *s))
                .collect();
            if next.is_empty() {
                picks.remove(query);
            } else {
                picks.insert(Arc::clone(query), Arc::from(next));
            }
            ops.push(WriteOp::PickDelete {
                query: query.to_string(),
                item_key: item_key.to_owned(),
            });
        }

        if ops.is_empty() {
            return false;
        }
        let recent: Vec<Arc<str>> = current
            .recent
            .iter()
            .filter(|key| &***key != item_key)
            .cloned()
            .collect();
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency,
            picks,
            recent,
        }));
        send(ops);
        true
    }

    /// Drops every frecency and query-pick row belonging to `plugin` whose stable id starts with
    /// `id_prefix` (for example `"item."` when turning a password manager off).
    pub(crate) fn forget_plugin_prefix(
        &self,
        plugin: &str,
        id_prefix: &str,
        send: impl FnOnce(Vec<WriteOp>),
    ) {
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let full_prefix = format!("{plugin}:{id_prefix}");
        let mut ops = Vec::new();

        let mut frecency = current.frecency.clone();
        if let Some(map) = current.frecency.get(plugin) {
            let mut stamps = PluginStamps::clone(map);
            let matching: Vec<Arc<str>> = stamps
                .keys()
                .filter(|id| id.starts_with(id_prefix))
                .cloned()
                .collect();
            for id in matching {
                stamps.remove(&id);
                ops.push(WriteOp::FrecencyDelete {
                    item_key: format!("{plugin}:{id}"),
                });
            }
            if stamps.is_empty() {
                frecency.remove(plugin);
            } else {
                frecency.insert(Arc::from(plugin), Arc::new(stamps));
            }
        }

        let mut picks = current.picks.clone();
        for (query, entries) in &current.picks {
            if !entries.iter().any(|(key, _)| key.starts_with(&full_prefix)) {
                continue;
            }
            let mut next = Vec::with_capacity(entries.len());
            for (key, score) in entries.iter() {
                if key.starts_with(&full_prefix) {
                    ops.push(WriteOp::PickDelete {
                        query: query.to_string(),
                        item_key: key.to_string(),
                    });
                } else {
                    next.push((Arc::clone(key), *score));
                }
            }
            if next.is_empty() {
                picks.remove(query);
            } else {
                picks.insert(Arc::clone(query), Arc::from(next));
            }
        }

        if ops.is_empty() {
            return;
        }
        let recent: Vec<Arc<str>> = current
            .recent
            .iter()
            .filter(|key| !key.starts_with(&full_prefix))
            .cloned()
            .collect();
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency,
            picks,
            recent,
        }));
        send(ops);
    }

    /// Moves the learned rows of a renamed item to its new key: every frecency and
    /// query-pick row whose key is `old_key`, and with `subtree` every row under `old_key` plus
    /// the OS separator (a renamed folder's files), gets `new_key` plus the rest. Where the new key
    /// already has a row, the larger stamp stays, so a rename never ranks a file lower than either
    /// history. Runs whatever `[core] learning` says, since it records nothing new.
    ///
    /// RAM changes first, then `send` gets one delete per old key and one absolute put per new key,
    /// in that order, before the lock is released. A rename of a key with no rows sends
    /// nothing. Returns the number of rows moved.
    pub(crate) fn rename(
        &self,
        old_key: &str,
        new_key: &str,
        includes_subtree: bool,
        send: impl FnOnce(Vec<WriteOp>),
    ) -> usize {
        if old_key == new_key {
            return 0;
        }
        let renamed = |key: &str| -> Option<String> {
            if key == old_key {
                return Some(new_key.to_owned());
            }
            let rest = key.strip_prefix(old_key)?;
            (includes_subtree && rest.starts_with(std::path::MAIN_SEPARATOR))
                .then(|| format!("{new_key}{rest}"))
        };
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let mut deletes = Vec::new();
        let mut puts = Vec::new();
        let (old_plugin, _) = split_key(old_key);
        let mut frecency = current.frecency.clone();
        let mut moved = 0;
        // Frecency: only the old key's plugin map can hold it; a rename to another plugin is not a
        // thing the index does, so both keys share that map's plugin.
        if let Some(map) = current.frecency.get(old_plugin) {
            let mut moving: Vec<(String, String, f64)> = Vec::new();
            for (id, stamp) in map.iter() {
                let key = format!("{old_plugin}:{id}");
                if let Some(new) = renamed(&key) {
                    moving.push((key, new, *stamp));
                }
            }
            if !moving.is_empty() {
                let mut stamps = PluginStamps::clone(map);
                moving.sort_by(|a, b| a.0.cmp(&b.0));
                for (old, _, _) in &moving {
                    let (_, old_id) = split_key(old);
                    stamps.remove(old_id);
                    deletes.push(WriteOp::FrecencyDelete {
                        item_key: old.clone(),
                    });
                }
                for (_, new, stamp) in moving {
                    let (_, new_id) = split_key(&new);
                    let kept = stamps.get(new_id).map_or(stamp, |s| s.max(stamp));
                    stamps.insert(Arc::from(new_id), kept);
                    puts.push(WriteOp::Frecency {
                        item_key: new,
                        stamp: kept,
                    });
                    moved += 1;
                }
                frecency.insert(Arc::from(old_plugin), Arc::new(stamps));
            }
        }
        let mut picks = current.picks.clone();
        for (query, entries) in &current.picks {
            if !entries.iter().any(|(key, _)| renamed(key).is_some()) {
                continue;
            }
            let mut next: Vec<(Arc<str>, f64)> = Vec::with_capacity(entries.len());
            let mut moving = Vec::new();
            for (key, stamp) in entries.iter() {
                match renamed(key) {
                    Some(new) => {
                        deletes.push(WriteOp::PickDelete {
                            query: query.to_string(),
                            item_key: key.to_string(),
                        });
                        moving.push((new, *stamp));
                    }
                    None => next.push((Arc::clone(key), *stamp)),
                }
            }
            for (new, stamp) in moving {
                let kept = if let Some((_, s)) = next.iter_mut().find(|(k, _)| **k == *new) {
                    *s = s.max(stamp);
                    *s
                } else {
                    next.push((Arc::from(new.as_str()), stamp));
                    stamp
                };
                puts.push(WriteOp::Pick {
                    query: query.to_string(),
                    item_key: new,
                    stamp: kept,
                });
                moved += 1;
            }
            picks.insert(Arc::clone(query), Arc::from(next));
        }
        if moved == 0 {
            return 0;
        }
        let recent = rename_recent(&current.recent, old_key, new_key);
        self.current.store(Arc::new(RankSnapshot {
            generation: current.generation + 1,
            frecency,
            picks,
            recent,
        }));
        deletes.extend(puts);
        send(deletes);
        moved
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use flash_store::{RankRows, WriteOp};

    use super::Ranking;

    const T: f64 = 20_782.0;

    fn rows() -> RankRows {
        RankRows {
            frecency: vec![
                ("apps:com.apple.Safari".into(), T - 3.0),
                ("files:/Users/x/a.txt".into(), T - 1.0),
                ("orphan".into(), T),
            ],
            picks: vec![("s".into(), "apps:com.apple.Safari".into(), T - 3.0)],
            unreadable: 0,
        }
    }

    fn recorded(r: &Ranking, item_key: &str, folded_query: &str, now_days: f64) -> [WriteOp; 2] {
        let mut sent = None;
        r.record(item_key, folded_query, now_days, |ops| sent = Some(ops));
        sent.unwrap()
    }

    #[test]
    fn ops_are_sent_before_the_next_pick_may_compute_its_stamps() {
        let r = Ranking::from_rows(RankRows::default());
        let mut sent = false;
        r.record("apps:a", "a", T, |_| {
            assert!(
                r.write.try_lock().is_err(),
                "sent after the lock was released"
            );
            sent = true;
        });
        assert!(sent);
    }

    #[test]
    fn from_rows_keeps_unknown_plugins_and_bare_keys() {
        let r = Ranking::from_rows(rows());
        let snap = r.snapshot();
        assert_eq!(snap.generation(), 0);
        assert!(
            snap.frecency_of("files")
                .unwrap()
                .contains_key("/Users/x/a.txt")
        );
        assert!(snap.frecency_of("").unwrap().contains_key("orphan"));
        assert_eq!(snap.picks_for("s").len(), 1);
        assert_eq!(snap.picks_for("sa").len(), 0);
    }

    #[test]
    fn record_bumps_both_stamps_and_shares_other_plugins() {
        let r = Ranking::from_rows(rows());
        let before = r.snapshot();
        let ops = recorded(&r, "apps:com.apple.Safari", "s", T);
        let after = r.snapshot();
        assert_eq!(after.generation(), 1);
        let WriteOp::Frecency { stamp: f, .. } = &ops[0] else {
            panic!("first op is frecency")
        };
        let WriteOp::Pick {
            stamp: p,
            query,
            item_key,
        } = &ops[1]
        else {
            panic!("second op is the pick")
        };
        assert_eq!(
            (query.as_str(), item_key.as_str()),
            ("s", "apps:com.apple.Safari")
        );
        let expected = flash_search::bump(Some(T - 3.0), T);
        assert!((f - expected).abs() < 1e-9 && (p - expected).abs() < 1e-9);
        assert!((after.frecency_of("apps").unwrap()["com.apple.Safari"] - expected).abs() < 1e-9);
        assert!((after.picks_for("s")[0].1 - expected).abs() < 1e-9);
        // The files plugin's map was not copied, only shared.
        assert!(Arc::ptr_eq(
            &before.frecency["files"],
            &after.frecency["files"]
        ));
        assert!(!Arc::ptr_eq(
            &before.frecency["apps"],
            &after.frecency["apps"]
        ));
        // The old snapshot is unchanged for whoever still holds it.
        assert!((before.frecency_of("apps").unwrap()["com.apple.Safari"] - (T - 3.0)).abs() < 1e-9);
    }

    #[test]
    fn a_new_query_and_item_start_at_now() {
        let r = Ranking::from_rows(RankRows::default());
        let ops = recorded(&r, "apps:com.tinyspeck.slackmacgap", "sl", T);
        assert_eq!(
            ops[1],
            WriteOp::Pick {
                query: "sl".into(),
                item_key: "apps:com.tinyspeck.slackmacgap".into(),
                stamp: T
            }
        );
        let snap = r.snapshot();
        assert_eq!(snap.picks_for("sl").len(), 1);
        assert_eq!(snap.picks_for("s").len(), 0);
    }

    #[test]
    fn record_use_bumps_frecency_only() {
        let r = Ranking::from_rows(rows());
        let before = r.snapshot();
        let mut sent = None;
        r.record_use("apps:com.apple.Safari", T, |ops| {
            assert!(
                r.write.try_lock().is_err(),
                "sent after the lock was released"
            );
            sent = Some(ops);
        });
        let [op] = sent.unwrap();
        let expected = flash_search::bump(Some(T - 3.0), T);
        let WriteOp::Frecency { item_key, stamp } = &op else {
            panic!("the only op is frecency")
        };
        assert_eq!(item_key, "apps:com.apple.Safari");
        assert!((stamp - expected).abs() < 1e-9);
        let after = r.snapshot();
        assert_eq!(after.generation(), before.generation() + 1);
        assert!((after.frecency_of("apps").unwrap()["com.apple.Safari"] - expected).abs() < 1e-9);
        assert_eq!(after.picks_for("s").len(), 1, "picks untouched");
        assert!(Arc::ptr_eq(&before.picks["s"], &after.picks["s"]));
    }
}

#[cfg(test)]
mod rename_tests {
    use flash_store::{RankRows, WriteOp};

    use super::Ranking;

    const T: f64 = 20_782.0;
    const S: char = std::path::MAIN_SEPARATOR;

    fn key(path: &[&str]) -> String {
        let mut k = "files:".to_owned();
        for p in path {
            k.push(S);
            k.push_str(p);
        }
        k
    }

    fn renamed(r: &Ranking, old: &str, new: &str, subtree: bool) -> Vec<WriteOp> {
        let mut sent = Vec::new();
        r.rename(old, new, subtree, |ops| sent = ops);
        sent
    }

    fn frecency(r: &Ranking, k: &str) -> Option<f64> {
        let (plugin, id) = k.split_once(':').unwrap();
        r.snapshot().frecency_of(plugin)?.get(id).copied()
    }

    #[test]
    fn a_file_rename_moves_frecency_and_picks() {
        let old = key(&["a", "budget.xlsx"]);
        let new = key(&["a", "budget-2026.xlsx"]);
        let r = Ranking::from_rows(RankRows {
            frecency: vec![(old.clone(), T)],
            unreadable: 0,
            picks: vec![("bud".into(), old.clone(), T - 1.0)],
        });
        let ops = renamed(&r, &old, &new, false);
        assert_eq!(frecency(&r, &old), None);
        assert_eq!(frecency(&r, &new), Some(T));
        let snap = r.snapshot();
        assert_eq!(snap.picks_for("bud").len(), 1);
        assert_eq!(&*snap.picks_for("bud")[0].0, new.as_str());
        assert_eq!(snap.generation(), 1);
        // Deletes first, then absolute puts.
        assert!(matches!(&ops[0], WriteOp::FrecencyDelete { item_key } if *item_key == old));
        assert!(
            matches!(&ops[1], WriteOp::PickDelete { query, item_key } if query == "bud" && *item_key == old)
        );
        assert!(
            matches!(&ops[2], WriteOp::Frecency { item_key, stamp } if *item_key == new && (*stamp - T).abs() < 1e-9)
        );
        assert!(matches!(&ops[3], WriteOp::Pick { item_key, .. } if *item_key == new));
        assert_eq!(ops.len(), 4);
    }

    #[test]
    fn a_folder_rename_moves_its_subtree_and_not_a_sibling_with_the_same_prefix() {
        let rows = vec![
            (key(&["a", "b", "x.txt"]), T),
            (key(&["a", "b", "c", "y.txt"]), T - 1.0),
            (key(&["a", "b"]), T - 2.0),
            (key(&["a", "bc", "z.txt"]), T - 3.0),
        ];
        let r = Ranking::from_rows(RankRows {
            unreadable: 0,
            frecency: rows,
            picks: vec![],
        });
        let moved = r.rename(&key(&["a", "b"]), &key(&["a", "B2"]), true, |_| {});
        assert_eq!(moved, 3);
        assert_eq!(frecency(&r, &key(&["a", "B2", "x.txt"])), Some(T));
        assert_eq!(
            frecency(&r, &key(&["a", "B2", "c", "y.txt"])),
            Some(T - 1.0)
        );
        assert_eq!(frecency(&r, &key(&["a", "B2"])), Some(T - 2.0));
        assert_eq!(frecency(&r, &key(&["a", "bc", "z.txt"])), Some(T - 3.0));
        assert_eq!(frecency(&r, &key(&["a", "b", "x.txt"])), None);
        // Without subtree only the key itself moves.
        let r2 = Ranking::from_rows(RankRows {
            frecency: vec![(key(&["d"]), T), (key(&["d", "e"]), T)],
            picks: vec![],
            unreadable: 0,
        });
        assert_eq!(r2.rename(&key(&["d"]), &key(&["f"]), false, |_| {}), 1);
        assert_eq!(frecency(&r2, &key(&["d", "e"])), Some(T));
    }

    #[test]
    fn a_collision_keeps_the_larger_stamp() {
        let old = key(&["old.txt"]);
        let new = key(&["new.txt"]);
        let r = Ranking::from_rows(RankRows {
            frecency: vec![(old.clone(), T - 5.0), (new.clone(), T)],
            picks: vec![
                ("q".into(), old.clone(), T),
                ("q".into(), new.clone(), T - 9.0),
            ],
            unreadable: 0,
        });
        r.rename(&old, &new, false, |_| {});
        assert_eq!(frecency(&r, &new), Some(T));
        let snap = r.snapshot();
        assert_eq!(snap.picks_for("q").len(), 1);
        assert!((snap.picks_for("q")[0].1 - T).abs() < 1e-9);
    }

    #[test]
    fn a_key_with_no_rows_sends_nothing() {
        let r = Ranking::from_rows(RankRows::default());
        let mut called = false;
        assert_eq!(r.rename("files:/a", "files:/b", true, |_| called = true), 0);
        assert!(!called);
        assert_eq!(r.snapshot().generation(), 0);
    }
}
