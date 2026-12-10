//! Concurrent `parallel` step runner and per-thread call dispatch.

use flash_ffi::{FlashCore, FlashKeyKind, FlashStr};

use super::super::bridge::{self, Called, fs, status_name};
use super::super::format::{Expect, Step};
use super::checks::{check_newest_last, decision_matches, eq, key_kind, ok, search_scope};
use super::{FLUSH_TIMEOUT_MS, Out, Player, WAIT};

type ParallelOutcome = (Option<String>, String, Option<u64>);

impl Player<'_> {
    pub(super) fn op_parallel(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)? as usize;
        // The threads skip the per-call guard, so it runs once for all of them.
        self.guard_roots(label)?;
        let threads = step.threads.clone().ok_or("parallel needs threads")?;
        let repeat = step.repeat.unwrap_or(1);
        let this: &Player<'_> = self;
        let mut results: Vec<ParallelOutcome> = Vec::new();
        std::thread::scope(|s| {
            let handles: Vec<_> = threads
                .iter()
                .map(|steps| {
                    s.spawn(move || {
                        let core = core as *mut FlashCore;
                        let mut out = Vec::new();
                        for r in 0..repeat {
                            for st in steps {
                                out.push(this.parallel_call(core, st, r));
                            }
                        }
                        out
                    })
                })
                .collect();
            for h in handles {
                results.extend(h.join().unwrap());
            }
        });
        let e = step.expect.clone().unwrap_or_default();
        self.check_parallel_newest(&results, &e, label)?;
        check_parallel_outcomes(&results, &e)
    }

    fn check_parallel_newest(
        &mut self,
        results: &[ParallelOutcome],
        e: &Expect,
        label: usize,
    ) -> Out {
        // The newest query must deliver last: wait for its block, then nothing after it.
        let newest = results.iter().filter_map(|r| r.2).max();
        let checked = e.final_block_is_newest == Some(true);
        if checked {
            let q = newest.ok_or("final_block_is_newest needs a search")?;
            self.recorders[label]
                .wait(WAIT, |st| {
                    st.blocks.iter().any(|b| b.query_no == q).then_some(())
                })
                .ok_or("the newest query's block did not arrive")?;
        }
        if let Some(q) = newest {
            // Checked and dropped under one lock hold, so no block lands unseen in between.
            let mut st = self.recorders[label].state.lock().unwrap();
            if checked {
                check_newest_last(&st.blocks, q)?;
            }
            st.blocks.retain(|b| b.query_no > q);
            drop(st);
            // Without the wait, an older block may still legally arrive before the newest one.
            if checked {
                self.floor = Some((label, q));
            }
        }
        Ok(())
    }

    /// One call inside a `parallel` thread: `(label, status name or "error: …", query_no)`.
    fn parallel_call(&self, core: *mut FlashCore, st: &Step, rep: u32) -> ParallelOutcome {
        let label = st.label.clone();
        match self.parallel_dispatch(core, st, rep) {
            Ok((s, q)) => (label, s, q),
            Err(e) => (
                label,
                if e.starts_with("error") {
                    e
                } else {
                    format!("error: {e}")
                },
                None,
            ),
        }
    }

    fn parallel_dispatch(
        &self,
        core: *mut FlashCore,
        st: &Step,
        rep: u32,
    ) -> Result<(String, Option<u64>), String> {
        let rep = Some(rep);
        let name = |c: Called| (status_name(c.status).to_owned(), None);
        Ok(match st.op.as_str() {
            "search" => {
                let text = self.field(&st.text, "text", rep)?;
                let (c, q) = bridge::search(core, &text, search_scope(st)?, 0, 0)?;
                (status_name(c.status).to_owned(), ok(&c).then_some(q))
            }
            "keys" => self.parallel_keys(core, st, rep)?,
            "key" => {
                let kind = key_kind(st.kind.as_deref())?;
                let ch = st
                    .ch
                    .as_deref()
                    .and_then(|c| c.chars().next())
                    .map_or(0, u32::from);
                name(bridge::key_typed(core, kind, ch)?.0)
            }
            "copy" => {
                let payload = self.build_clip_item(st, rep)?;
                let item = payload.as_ffi();
                name(bridge::clipboard_changed(core, &item)?.0)
            }
            "setting_get" => name(bridge::setting_get(core, &self.field(&st.key, "key", rep)?)?.0),
            "setting_set" => name(
                bridge::setting_set(
                    core,
                    &self.field(&st.key, "key", rep)?,
                    &self.field(&st.value, "value", rep)?,
                )?
                .0,
            ),
            "shortcuts_dangling" => name(bridge::shortcuts_dangling(core)?.0),
            "index_status" => name(bridge::index_status(core)?.0),
            "flush" => name(bridge::flush(core, st.timeout_ms.unwrap_or(FLUSH_TIMEOUT_MS))?.0),
            "snippet_add" => name(
                bridge::snippet_add(
                    core,
                    &self.field(&st.name, "name", rep)?,
                    &self.field(&st.keyword, "keyword", rep)?,
                    &self.field(&st.text, "text", rep)?,
                )?
                .0,
            ),
            "alias_add" => name(
                bridge::alias_add(
                    core,
                    &self.field(&st.item_key, "item_key", rep)?,
                    &self.field(&st.alias, "alias", rep)?,
                )?
                .0,
            ),
            "apps_sync" => {
                let apps = match (&st.apps, &st.fixture) {
                    (Some(a), None) => a.clone(),
                    (None, Some(f)) => self.fixture_apps(f)?,
                    _ => return Err("error: apps_sync needs apps or fixture".into()),
                };
                let recs = self.app_records(&apps, rep)?;
                name(bridge::apps_sync(core, &recs.records)?.0)
            }
            "apps_changed" => {
                let added = self.app_records(st.added.as_deref().unwrap_or(&[]), rep)?;
                let removed = self.removed_ids(st, rep)?;
                let strs: Vec<FlashStr> = removed.iter().map(|r| fs(r)).collect();
                name(bridge::apps_changed(core, &added.records, &strs)?.0)
            }
            "files_changed" => {
                let buf = self.build_file_batch(st, rep)?;
                let batch = buf.as_ffi();
                name(bridge::files_changed(core, &batch)?.0)
            }
            "index_scan" => name(bridge::index_scan(core)?.0),
            "activate" => {
                let (_, q, blocks) = self.query(st.query.as_deref().unwrap_or("last"))?;
                let b = blocks.last().ok_or("error: no block")?;
                name(bridge::activate(core, q, b.block_no, st.row.unwrap_or(0), 0)?.0)
            }
            other => return Err(format!("error: {other} not allowed in parallel")),
        })
    }

    fn parallel_keys(
        &self,
        core: *mut FlashCore,
        st: &Step,
        rep: Option<u32>,
    ) -> Result<(String, Option<u64>), String> {
        let text = String::from_utf8(self.field(&st.text, "text", rep)?).map_err(|_| "utf8")?;
        let chars: Vec<char> = text.chars().collect();
        let mut last = "ok".to_owned();
        for (i, ch) in chars.iter().enumerate() {
            let (c, d) = bridge::key_typed(core, FlashKeyKind::Char as u32, u32::from(*ch))?;
            if !ok(&c) {
                last = status_name(c.status).to_owned();
                break;
            }
            if let Some(e) = &st.expect {
                if i + 1 == chars.len() {
                    if let Some(w) = &e.last {
                        decision_matches(w, &d).map_err(|m| format!("error: {m}"))?;
                    }
                } else if e.others.is_some() && d.0 != 0 {
                    return Err(format!("error: key {i} expanded"));
                }
            }
        }
        Ok((last, None))
    }
}

fn check_parallel_outcomes(results: &[ParallelOutcome], e: &Expect) -> Out {
    for r in results {
        if r.1.starts_with("error") {
            return Err(r.1.clone());
        }
    }
    if e.all_ok == Some(true)
        && let Some(bad) = results.iter().find(|r| r.1 != "ok")
    {
        return Err(format!("parallel call {:?} returned {}", bad.0, bad.1));
    }
    if let Some(t) = &e.ok_total {
        let mut oks = 0;
        for r in results
            .iter()
            .filter(|r| r.0.as_ref().is_some_and(|l| t.labels.contains(l)))
        {
            match r.1.as_str() {
                "ok" => oks += 1,
                "invalid_argument" => {}
                other => return Err(format!("{:?} returned {other}", r.0)),
            }
        }
        eq("ok_total", &oks, &t.count)?;
    }
    if let Some(allowed) = &e.allowed_statuses {
        for r in results {
            match r.0.as_ref().and_then(|l| allowed.get(l)) {
                Some(set) if !set.contains(&r.1) => {
                    return Err(format!("{:?} returned {}, allowed {set:?}", r.0, r.1));
                }
                Some(_) => {}
                None if e.all_ok.is_none() && r.1 != "ok" => {
                    return Err(format!("{:?} returned {}", r.0, r.1));
                }
                None => {}
            }
        }
    }
    Ok(())
}
