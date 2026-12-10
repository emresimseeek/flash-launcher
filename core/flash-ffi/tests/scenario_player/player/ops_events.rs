//! Event waiting, ordering, unclaimed-event barriers, and callback hook ops.

use std::time::Duration;

use flash_ffi::FlashKeyKind;

use super::super::bridge::{self, status_name, status_of};
use super::super::format::{Expect, Match, Step};
use super::super::recorder::{Ev, Hook, HookCall};
use super::checks::{STATES, eq, event_kind, flags_of, index_of, ok};
use super::{Bound, HOOK_FLUSH_MS, Out, Player, WAIT};

impl Player<'_> {
    fn event_matches(&self, ev: &Ev, kind: &str, m: Option<&Match>) -> Result<bool, String> {
        if ev.kind != kind {
            return Ok(false);
        }
        let Some(m) = m else { return Ok(true) };
        if let Some(s) = &m.section
            && &ev.section != s
        {
            return Ok(false);
        }
        if let Some(s) = &m.status
            && ev.status != status_of(s)?
        {
            return Ok(false);
        }
        if let Some(s) = &m.message_contains
            && !ev.message.contains(&self.expand(s)?)
        {
            return Ok(false);
        }
        if let Some(s) = &m.details_contains
            && !ev.details.contains(&self.expand(s)?)
        {
            return Ok(false);
        }
        if let Some(s) = &m.state
            && ev.state != index_of(&STATES, s, "index state")?
        {
            return Ok(false);
        }
        if let Some(f) = &m.flags
            && ev.flags != flags_of(f)?
        {
            return Ok(false);
        }
        if let Some(a) = m.aliases
            && ev.aliases != a
        {
            return Ok(false);
        }
        if let Some(h) = m.hotkeys
            && ev.hotkeys != h
        {
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn wait_event(
        &mut self,
        label: usize,
        kind: &str,
        m: Option<&Match>,
        timeout: Duration,
    ) -> Result<usize, String> {
        event_kind(kind)?;
        let from = self.marks[label];
        let mut err = None;
        let found = self.recorders[label].wait(timeout, |st| {
            for (i, ev) in st.events.iter_mut().enumerate().skip(from) {
                if ev.claimed {
                    continue;
                }
                match self.event_matches(ev, kind, m) {
                    Ok(true) => {
                        ev.claimed = true;
                        return Some(i);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        err = Some(e);
                        return Some(usize::MAX);
                    }
                }
            }
            None
        });
        if let Some(e) = err {
            return Err(e);
        }
        found.ok_or_else(|| {
            let seen: Vec<String> = self.recorders[label].state.lock().unwrap().events[from..]
                .iter()
                .map(|e| format!("{}{}", e.kind, if e.claimed { "(claimed)" } else { "" }))
                .collect();
            format!("no {kind} event matching {m:?} within {timeout:?}; since the mark: {seen:?}")
        })
    }

    fn unclaimed(&self, label: usize, kind: &str, m: Option<&Match>) -> Result<Vec<Ev>, String> {
        let st = self.recorders[label].state.lock().unwrap();
        let mut out = Vec::new();
        for ev in &st.events[self.marks[label]..] {
            if !ev.claimed && self.event_matches(ev, kind, m)? {
                out.push(ev.clone());
            }
        }
        Ok(out)
    }

    pub(super) fn op_wait_event(&mut self, step: &Step, label: usize) -> Out {
        let kind = step.kind.as_deref().ok_or("wait_event needs kind")?;
        let timeout = step
            .timeout_ms
            .map_or(WAIT, |ms| Duration::from_millis(u64::from(ms)));
        let at = self.wait_event(label, kind, step.matching.as_ref(), timeout)?;
        self.bind(step, Bound::Pos(at));
        Ok(())
    }

    pub(super) fn op_expect_order(&self, step: &Step) -> Out {
        let mut last = None;
        for name in step.events.iter().flatten() {
            let Some(Bound::Pos(p)) = self.bound.get(name) else {
                return Err(format!("{name:?} is not a bound event"));
            };
            if last.is_some_and(|l| l >= *p) {
                return Err(format!("event {name:?} came before the one bound earlier"));
            }
            last = Some(*p);
        }
        Ok(())
    }

    pub(super) fn op_mark(&mut self, label: usize) {
        self.marks[label] = self.recorders[label].state.lock().unwrap().events.len();
    }

    pub(super) fn op_expect_events(&mut self, step: &Step, label: usize) -> Out {
        let kind = step.kind.as_deref().ok_or("needs kind")?;
        event_kind(kind)?;
        if kind == "index_progress" && step.op == "expect_events" {
            return Err("expect_events is never used for index_progress".into());
        }
        self.barrier(label)?;
        let got = self.unclaimed(label, kind, step.matching.as_ref())?;
        let want = if step.op == "expect_no_event" {
            0
        } else {
            step.count.ok_or("needs count")?
        };
        if got.len() != want as usize {
            return Err(format!(
                "{} unclaimed {kind} events since the mark, expected {want}: {got:?}",
                got.len()
            ));
        }
        Ok(())
    }

    pub(super) fn op_on_next_event(&mut self, step: &Step, label: usize) -> Out {
        let kind = event_kind(step.kind.as_deref().ok_or("on_next_event needs kind")?)?;
        let mut calls = Vec::new();
        for c in step.calls.iter().flatten() {
            calls.push(match c.op.as_str() {
                "search" => HookCall::Search(self.field(&c.text, "text", None)?),
                "activate" => HookCall::ActivateRow0,
                "setting_get" => HookCall::SettingGet(self.field(&c.key, "key", None)?),
                "setting_set" => HookCall::SettingSet(
                    self.field(&c.key, "key", None)?,
                    self.toml_field(&c.value, "value", None)?,
                ),
                "flush" => HookCall::Flush(c.timeout_ms.unwrap_or(HOOK_FLUSH_MS)),
                "key" => HookCall::Key(
                    FlashKeyKind::Char as u32,
                    c.ch.as_deref()
                        .and_then(|s| s.chars().next())
                        .map_or(u32::from('a'), u32::from),
                ),
                "shortcuts_dangling" => HookCall::Dangling,
                "index_status" => HookCall::IndexStatus,
                "index_scan" => HookCall::IndexScan,
                "clip_get" => HookCall::ClipGet(self.clip_id(c)?),
                "poll_search_until_cancelled" => HookCall::PollUntilCancelled,
                other => return Err(format!("{other} is not a hook call")),
            });
        }
        {
            let mut st = self.recorders[label].state.lock().unwrap();
            st.hook = Some(Hook { kind, calls });
            st.hook_started = false;
            st.hook_statuses = None;
        }
        if step.then_free == Some(true) {
            // The event that runs the hook: a search issued right after arming.
            let (c, _) = bridge::search(self.core(label)?, b"zq", 0, 0, 0)?;
            if !ok(&c) {
                return Err(format!("trigger search: {}", status_name(c.status)));
            }
            self.recorders[label]
                .wait(WAIT, |st| st.hook_started.then_some(()))
                .ok_or("the hook did not start within 10 s")?;
            self.free(label)?;
        }
        Ok(())
    }

    pub(super) fn op_wait_hook(&self, e: &Expect, label: usize) -> Out {
        let statuses = self.recorders[label]
            .wait(WAIT, |st| st.hook_statuses.take())
            .ok_or("the hook did not run within 10 s")?;
        if let Some(w) = &e.statuses {
            eq("hook statuses", &statuses, w)?;
        }
        Ok(())
    }
}
