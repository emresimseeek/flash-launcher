//! Running processes and their listening TCP ports, held in RAM only while the Kill Process scope
//! is open. The app feeds a snapshot at scope entry and sends an empty list when the scope closes.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
    shortcuts_of_actions,
};

/// Most process records accepted in one feed: bounds one snapshot copy well above a normal session.
pub const MAX_PROCESSES: usize = 4096;
/// Most listening TCP ports kept per process record: more listeners than a single row can display.
pub const MAX_PROCESS_PORTS: usize = 32;
/// Smallest valid pid: 0 targets the caller's process group, 1 is launchd / init.
pub const MIN_PID: u32 = 2;
/// Largest valid pid: matches signed `pid_t` so negative signal targets are never constructed.
pub const MAX_PID: u32 = i32::MAX as u32;

const CHUNK_CHECK: usize = 512;
const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const GIB: u64 = 1024 * MIB;

const QUIT_PROCESS: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Quit Process", "Quit Process");
const FORCE_QUIT_PROCESS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Force Quit Process",
    "Force Quit Process",
)
.with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);
const PROCESS_ACTIONS: [RowAction; 2] = [QUIT_PROCESS, FORCE_QUIT_PROCESS];

/// One running process fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRecord {
    /// Operating system process id, in `MIN_PID..=MAX_PID`.
    pub pid: u32,
    /// Process start time in microseconds since the Unix epoch; paired with `pid` as identity.
    pub start_us: u64,
    /// Physical memory footprint in bytes.
    pub footprint_bytes: u64,
    /// Display name: the application's localized name when bundled, otherwise the process name.
    pub name: String,
    /// Bundle id (macOS) or AUMID; empty for unbundled processes.
    pub icon_key: String,
    /// Listening TCP ports, deduplicated and sorted ascending, at most [`MAX_PROCESS_PORTS`].
    pub ports: Vec<u16>,
}

/// Formats a byte footprint in binary units (`"312 MB"`, `"1.4 GB"`, `"512 KB"`).
#[must_use]
pub fn format_memory_bytes(bytes: u64) -> String {
    if bytes >= GIB {
        let tenths = bytes.saturating_mul(10) / GIB;
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole} GB")
        } else {
            format!("{whole}.{frac} GB")
        }
    } else if bytes >= MIB {
        let mib = (bytes + MIB / 2) / MIB;
        format!("{mib} MB")
    } else if bytes >= KIB {
        let kib = (bytes + KIB / 2) / KIB;
        format!("{kib} KB")
    } else {
        format!("{bytes} B")
    }
}

/// Formats listening TCP ports as `":3000 · :5173"`, or empty when there are none.
#[must_use]
pub fn format_ports(ports: &[u16]) -> String {
    let mut out = String::new();
    for (idx, port) in ports.iter().enumerate() {
        if idx > 0 {
            out.push_str(" \u{00b7} ");
        }
        let _ = write!(out, ":{port}");
    }
    out
}

#[derive(Debug)]
struct ProcessEntry {
    stable_id: String,
    name: String,
    subtitle: String,
    accessory: String,
    icon_key: String,
}

#[derive(Debug, Default)]
struct ProcessesView {
    entries: Vec<ProcessEntry>,
    keys: KeySet,
    by_id: HashMap<Box<str>, u32>,
}

impl ProcessesView {
    fn build(mut records: Vec<ProcessRecord>) -> ProcessesView {
        for rec in &mut records {
            rec.ports.sort_unstable();
            rec.ports.dedup();
        }
        // Browse order: listeners first (lowest port ascending), then by memory descending, then name.
        records.sort_by(|a, b| {
            let a_port = a.ports.first().copied();
            let b_port = b.ports.first().copied();
            match (a_port, b_port) {
                (Some(pa), Some(pb)) => pa
                    .cmp(&pb)
                    .then_with(|| Reverse(a.footprint_bytes).cmp(&Reverse(b.footprint_bytes)))
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.pid.cmp(&b.pid)),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => Reverse(a.footprint_bytes)
                    .cmp(&Reverse(b.footprint_bytes))
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.pid.cmp(&b.pid)),
            }
        });

        let mut builder = KeySet::builder();
        let mut entries = Vec::with_capacity(records.len());
        let mut by_id = HashMap::with_capacity(records.len());
        let mut alt_storage = Vec::new();
        for (slot, rec) in (0_u32..).zip(records) {
            alt_storage.clear();
            for &port in &rec.ports {
                alt_storage.push(port.to_string());
            }
            alt_storage.push(rec.pid.to_string());
            let alts: Vec<&str> = alt_storage.iter().map(String::as_str).collect();
            builder.push_item(&rec.name, &alts);

            let stable_id = format!("{}.{}", rec.pid, rec.start_us);
            let subtitle = format_ports(&rec.ports);
            let accessory = format_memory_bytes(rec.footprint_bytes);
            by_id.insert(stable_id.clone().into_boxed_str(), slot);
            entries.push(ProcessEntry {
                stable_id,
                name: rec.name,
                subtitle,
                accessory,
                icon_key: rec.icon_key,
            });
        }
        ProcessesView {
            entries,
            keys: builder.build(),
            by_id,
        }
    }
}

impl PluginView for ProcessesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if (slot as usize).is_multiple_of(CHUNK_CHECK) && out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::PROCESSES,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::PROCESSES, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Process,
            title: &entry.name,
            subtitle: &entry.subtitle,
            icon_key: &entry.icon_key,
            accessory: &entry.accessory,
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &entry.stable_id,
        })
    }
}

/// Validates a process feed before replacing the active view.
pub fn validate_processes(records: &[ProcessRecord]) -> Result<(), Error> {
    if records.len() > MAX_PROCESSES {
        return Err(Error::InvalidArgument {
            what: "too many process records",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    for rec in records {
        if rec.pid < MIN_PID || rec.pid > MAX_PID {
            return Err(Error::InvalidArgument {
                what: "process pid out of range",
            });
        }
        if rec.name.is_empty() || rec.name.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "process name empty or too long",
            });
        }
        if rec.icon_key.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "process icon key too long",
            });
        }
        if rec.ports.len() > MAX_PROCESS_PORTS {
            return Err(Error::InvalidArgument {
                what: "too many ports on a process record",
            });
        }
        if !seen.insert((rec.pid, rec.start_us)) {
            return Err(Error::InvalidArgument {
                what: "duplicate process identity",
            });
        }
    }
    Ok(())
}

/// Running processes plugin answering in [`Scope::Processes`].
pub struct ProcessesPlugin {
    current: ArcSwap<ProcessesView>,
    write: Mutex<()>,
}

impl Default for ProcessesPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessesPlugin {
    /// Creates an empty processes plugin.
    #[must_use]
    pub fn new() -> ProcessesPlugin {
        ProcessesPlugin {
            current: ArcSwap::from_pointee(ProcessesView::default()),
            write: Mutex::new(()),
        }
    }

    /// Replaces the current list; an empty vector clears it.
    pub fn set(&self, records: Vec<ProcessRecord>) -> Result<(), Error> {
        validate_processes(&records)?;
        let _guard = crate::sync::lock(&self.write);
        let view = if records.is_empty() {
            ProcessesView::default()
        } else {
            ProcessesView::build(records)
        };
        self.current.store(Arc::new(view));
        Ok(())
    }
}

impl Plugin for ProcessesPlugin {
    fn id(&self) -> u16 {
        PluginId::PROCESSES
    }

    fn name(&self) -> &'static str {
        "processes"
    }

    fn scope(&self) -> Scope {
        Scope::Processes
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.current.load();
        if !view.by_id.contains_key(stable_id) {
            return Err(Error::NotFound {
                what: "that process is no longer in the list",
            });
        }
        match pick {
            Pick::Primary => Ok(Action::QuitProcess(stable_id.to_owned())),
            Pick::Alternate => Ok(Action::ForceQuitProcess(stable_id.to_owned())),
            _ => Err(Error::InvalidArgument {
                what: "unsupported pick for process row",
            }),
        }
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        for action in &PROCESS_ACTIONS {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(&PROCESS_ACTIONS, out);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_PID, MAX_PROCESS_PORTS, MAX_PROCESSES, ProcessRecord, ProcessesPlugin,
        format_memory_bytes, format_ports,
    };
    use crate::abi::{Pick, RecordKind};
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{ActionsOut, ROW_ACTION_FLAG_DESTRUCTIVE, RowPlace};
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    fn rec(pid: u32, name: &str, ports: &[u16], mb: u64) -> ProcessRecord {
        ProcessRecord {
            pid,
            start_us: 1_000_000,
            footprint_bytes: mb * 1024 * 1024,
            name: name.to_owned(),
            icon_key: String::new(),
            ports: ports.to_vec(),
        }
    }

    fn search(plugin: &ProcessesPlugin, raw: &str) -> Vec<(String, String, String, String)> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(50);
        view.search(&mut q, &mut sink);
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        sink.finish()
            .iter()
            .filter_map(|hit| {
                scratch.clear();
                let row = view.row(hit, &input, &mut scratch)?;
                assert_eq!(row.kind, RecordKind::Process);
                Some((
                    row.title.to_owned(),
                    row.subtitle.to_owned(),
                    row.accessory.to_owned(),
                    row.arg.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn processes_feed_replaces_and_empties() {
        let plugin = ProcessesPlugin::new();
        assert_eq!(search(&plugin, "").len(), 0);
        plugin.set(vec![rec(42, "node", &[3000], 100)]).unwrap();
        assert_eq!(search(&plugin, "").len(), 1);
        plugin.set(vec![rec(99, "python", &[], 50)]).unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "python");
        plugin.set(Vec::new()).unwrap();
        assert_eq!(search(&plugin, "").len(), 0);
    }

    #[test]
    fn a_feed_over_the_caps_is_refused_and_keeps_the_list() {
        let plugin = ProcessesPlugin::new();
        plugin.set(vec![rec(42, "node", &[3000], 100)]).unwrap();

        let too_many: Vec<ProcessRecord> = (0..=MAX_PROCESSES)
            .map(|i| rec(u32::try_from(i + 2).unwrap(), "p", &[], 1))
            .collect();
        assert!(matches!(
            plugin.set(too_many),
            Err(Error::InvalidArgument { .. })
        ));
        assert_eq!(search(&plugin, "").len(), 1);

        let too_many_ports: Vec<u16> =
            (1000..1000 + u16::try_from(MAX_PROCESS_PORTS + 1).unwrap()).collect();
        assert!(matches!(
            plugin.set(vec![rec(42, "node", &too_many_ports, 100)]),
            Err(Error::InvalidArgument { .. })
        ));
        assert_eq!(search(&plugin, "").len(), 1);
    }

    #[test]
    fn a_pid_outside_two_to_i32_max_is_refused() {
        let plugin = ProcessesPlugin::new();
        for bad in [0, 1, MAX_PID + 1] {
            assert!(matches!(
                plugin.set(vec![rec(bad, "bad", &[], 1)]),
                Err(Error::InvalidArgument { .. })
            ));
        }
    }

    #[test]
    fn browse_lists_listeners_by_port_then_memory() {
        let plugin = ProcessesPlugin::new();
        plugin
            .set(vec![
                rec(10, "small", &[], 10),
                rec(11, "big", &[], 500),
                rec(12, "vite", &[5173], 120),
                rec(13, "next", &[3000], 80),
            ])
            .unwrap();
        let titles: Vec<String> = search(&plugin, "").into_iter().map(|r| r.0).collect();
        assert_eq!(titles, vec!["next", "vite", "big", "small"]);
    }

    #[test]
    fn an_exact_port_beats_a_pid_that_contains_it() {
        let plugin = ProcessesPlugin::new();
        plugin
            .set(vec![
                rec(13000, "other", &[], 500),
                rec(500, "dev-server", &[3000], 50),
            ])
            .unwrap();
        let titles: Vec<String> = search(&plugin, "3000").into_iter().map(|r| r.0).collect();
        assert_eq!(titles[0], "dev-server");
    }

    #[test]
    fn process_rows_format_memory_and_ports() {
        assert_eq!(format_memory_bytes(312 * 1024 * 1024), "312 MB");
        assert_eq!(format_ports(&[3000, 5173]), ":3000 \u{00b7} :5173");
        let plugin = ProcessesPlugin::new();
        plugin
            .set(vec![rec(42, "node", &[5173, 3000], 312)])
            .unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows[0].1, ":3000 \u{00b7} :5173");
        assert_eq!(rows[0].2, "312 MB");
        assert_eq!(rows[0].3, "42.1000000");
    }

    #[test]
    fn primary_quits_and_alternate_force_quits_with_the_identity_arg() {
        let plugin = ProcessesPlugin::new();
        plugin.set(vec![rec(42, "node", &[3000], 100)]).unwrap();
        assert_eq!(
            plugin
                .activate("42.1000000", "42.1000000", Pick::Primary)
                .unwrap(),
            Action::QuitProcess("42.1000000".into())
        );
        assert_eq!(
            plugin
                .activate("42.1000000", "42.1000000", Pick::Alternate)
                .unwrap(),
            Action::ForceQuitProcess("42.1000000".into())
        );
        assert!(matches!(
            plugin.activate("42.1000000", "42.1000000", Pick::Action3),
            Err(Error::InvalidArgument { .. })
        ));
    }

    #[test]
    fn only_force_quit_is_destructive() {
        let plugin = ProcessesPlugin::new();
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("42.1000000", RowPlace::Search, &mut out);
        let items = out.finish();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].flags & ROW_ACTION_FLAG_DESTRUCTIVE, 0);
        assert_ne!(items[1].flags & ROW_ACTION_FLAG_DESTRUCTIVE, 0);
    }

    #[test]
    fn an_unknown_process_is_not_found() {
        let plugin = ProcessesPlugin::new();
        assert!(matches!(
            plugin.activate("999.1", "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }
}
