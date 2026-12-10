//! Live system monitor plugin (CPU, memory, disk, battery, network throughput), held in RAM only
//! while the System Monitor scope is open.

pub mod compute;

use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope};
use crate::abi_monitor::MONITOR_FLAGS_MASK;
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
#[cfg(target_os = "macos")]
use crate::row_actions::PRIMARY_ENTER;
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of_actions};
use crate::sync::lock;

pub use compute::{ComputedRates, MonitorSample};
use compute::{
    compute_rates, format_battery_subtitle, format_cpu_subtitle, format_disk, format_memory,
    format_network_rates,
};

const MEASURING: &str = "Measuring\u{2026}";
const COPY_VALUE: RowAction = RowAction::activate(Pick::Primary, ENTER, "Copy Value", "Copy Value");

#[cfg(target_os = "macos")]
const OPEN_ACTIVITY_MONITOR: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open Activity Monitor",
    "Open Activity Monitor",
);
#[cfg(target_os = "macos")]
const OPEN_STORAGE_SETTINGS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open Storage Settings",
    "Open Storage Settings",
);
#[cfg(target_os = "macos")]
const OPEN_BATTERY_SETTINGS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open Battery Settings",
    "Open Battery Settings",
);

#[cfg(target_os = "macos")]
const ACTIVITY_MONITOR_PATH: &str = "/System/Applications/Utilities/Activity Monitor.app";
#[cfg(target_os = "macos")]
const STORAGE_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.settings.Storage";
#[cfg(target_os = "macos")]
const BATTERY_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.Battery-Settings.extension";

#[derive(Debug, Clone)]
struct MonitorRow {
    stable_id: &'static str,
    title: &'static str,
    accessory: String,
    subtitle: String,
    icon_key: &'static str,
}

#[derive(Debug, Default)]
struct MonitorView {
    rows: Vec<MonitorRow>,
    keys: KeySet,
}

impl MonitorView {
    fn build(sample: &MonitorSample, rates: ComputedRates) -> Self {
        let mut rows = Vec::with_capacity(5);
        let mut key_groups: Vec<Vec<String>> = Vec::with_capacity(5);

        let cpu_acc = rates
            .cpu_percent
            .map_or_else(|| MEASURING.to_owned(), |p| format!("{p} %"));
        rows.push(MonitorRow {
            stable_id: "cpu",
            title: "CPU",
            accessory: cpu_acc,
            subtitle: format_cpu_subtitle(sample.cpu_count),
            icon_key: "monitor.cpu",
        });
        key_groups.push(vec![
            "CPU".to_owned(),
            "Processor".to_owned(),
            "Load".to_owned(),
        ]);

        let (mem_acc, mem_sub) = format_memory(sample.memory_used_bytes, sample.memory_total_bytes);
        rows.push(MonitorRow {
            stable_id: "memory",
            title: "Memory",
            accessory: mem_acc,
            subtitle: mem_sub,
            icon_key: "monitor.memory",
        });
        key_groups.push(vec!["Memory".to_owned(), "RAM".to_owned()]);

        if sample.has_disk() {
            let (disk_acc, disk_sub) = format_disk(
                sample.disk_available_bytes,
                sample.disk_total_bytes,
                &sample.disk_name,
            );
            rows.push(MonitorRow {
                stable_id: "disk",
                title: "Disk",
                accessory: disk_acc,
                subtitle: disk_sub,
                icon_key: "monitor.disk",
            });
            key_groups.push(vec![
                "Disk".to_owned(),
                "Storage".to_owned(),
                "Disk Space".to_owned(),
            ]);
        }

        if sample.has_battery() {
            let charging = sample.flags & crate::abi_monitor::MONITOR_FLAG_CHARGING != 0;
            rows.push(MonitorRow {
                stable_id: "battery",
                title: "Battery",
                accessory: format!("{} %", sample.battery_percent),
                subtitle: format_battery_subtitle(sample.flags, sample.battery_minutes),
                icon_key: if charging {
                    "monitor.battery.charging"
                } else {
                    "monitor.battery"
                },
            });
            key_groups.push(vec![
                "Battery".to_owned(),
                "Power".to_owned(),
                "Charge".to_owned(),
            ]);
        }

        let net_acc = rates.net_bytes_per_sec.map_or_else(
            || MEASURING.to_owned(),
            |(rx, tx)| format_network_rates(rx, tx),
        );
        rows.push(MonitorRow {
            stable_id: "network",
            title: "Network",
            accessory: net_acc,
            subtitle: "All connections".to_owned(),
            icon_key: "monitor.network",
        });
        key_groups.push(vec![
            "Network".to_owned(),
            "Download".to_owned(),
            "Upload".to_owned(),
            "Throughput".to_owned(),
        ]);

        let mut builder = KeySet::builder();
        for (row, alts) in rows.iter().zip(&key_groups) {
            let alt_refs: Vec<&str> = alts.iter().map(String::as_str).collect();
            builder.push_item(row.title, &alt_refs);
        }
        Self {
            rows,
            keys: builder.build(),
        }
    }
}

impl PluginView for MonitorView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (slot, _) in (0_u32..).zip(&self.rows).take(out.capacity()) {
                out.push(Hit {
                    plugin: PluginId::MONITOR,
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
        let mut temp = Sink::new(self.rows.len());
        search_keys(&self.keys, PluginId::MONITOR, q, &mut temp);
        let hits = temp.finish();
        let mut matched = vec![false; self.rows.len()];
        for h in hits {
            if let Some(m) = matched.get_mut(h.slot as usize) {
                *m = true;
            }
        }
        // Preserve fixed row order even during filtered search so selection stays stable.
        for (slot, hit) in (0_u32..).zip(matched) {
            if hit {
                out.push(Hit {
                    plugin: PluginId::MONITOR,
                    slot,
                    key_index: self.keys.title_key(slot),
                    key: self.rows[slot as usize].title,
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let row = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::SystemStat,
            title: row.title,
            subtitle: &row.subtitle,
            icon_key: row.icon_key,
            accessory: &row.accessory,
            stable_id: row.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.rows
            .iter()
            .position(|r| r.stable_id == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

#[derive(Default)]
struct MonitorState {
    prev: Option<MonitorSample>,
    curr: Option<MonitorSample>,
    rates: ComputedRates,
    counter_resets: u64,
}

/// Live System Monitor plugin holding only the previous and current samples in RAM.
pub struct MonitorPlugin {
    view: ArcSwap<MonitorView>,
    state: Mutex<MonitorState>,
}

impl Default for MonitorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitorPlugin {
    /// Creates an empty monitor plugin.
    #[must_use]
    pub fn new() -> Self {
        Self {
            view: ArcSwap::from_pointee(MonitorView::default()),
            state: Mutex::new(MonitorState::default()),
        }
    }

    /// Validates and stores a new sample, updating the published view.
    ///
    /// Returns [`Error::InvalidArgument`] without modifying kept samples if validation fails.
    pub fn set_sample(&self, sample: MonitorSample) -> Result<(), Error> {
        if sample.flags & !MONITOR_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        if sample.memory_used_bytes > sample.memory_total_bytes {
            return Err(Error::InvalidArgument {
                what: "memory_used_bytes",
            });
        }
        if sample.has_disk() && sample.disk_available_bytes > sample.disk_total_bytes {
            return Err(Error::InvalidArgument {
                what: "disk_available_bytes",
            });
        }
        if sample.battery_percent > 100 {
            return Err(Error::InvalidArgument {
                what: "battery_percent",
            });
        }
        if sample.disk_name.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument { what: "disk_name" });
        }

        let mut guard = lock(&self.state);
        if let Some(prev) = &guard.curr
            && sample.taken_at_ns <= prev.taken_at_ns
        {
            return Err(Error::InvalidArgument {
                what: "taken_at_ns",
            });
        }

        let (rates, resets) = compute_rates(guard.curr.as_ref(), &sample, guard.rates);
        let view = Arc::new(MonitorView::build(&sample, rates));
        guard.prev = guard.curr.take();
        guard.curr = Some(sample);
        guard.rates = rates;
        guard.counter_resets = guard.counter_resets.saturating_add(resets);
        self.view.store(view);
        Ok(())
    }

    /// Drops both kept samples and empties the view.
    pub fn clear(&self) {
        let mut guard = lock(&self.state);
        guard.prev = None;
        guard.curr = None;
        guard.rates = ComputedRates::default();
        self.view.store(Arc::new(MonitorView::default()));
    }

    #[cfg(test)]
    pub(crate) fn counter_resets(&self) -> u64 {
        lock(&self.state).counter_resets
    }
}

fn alternate_for(stable_id: &str) -> Option<(RowAction, Action)> {
    #[cfg(target_os = "macos")]
    {
        match stable_id {
            "cpu" | "memory" | "network" => Some((
                OPEN_ACTIVITY_MONITOR,
                Action::OpenApp(ACTIVITY_MONITOR_PATH.to_owned()),
            )),
            "disk" => Some((
                OPEN_STORAGE_SETTINGS,
                Action::OpenUrl(STORAGE_SETTINGS_URL.to_owned()),
            )),
            "battery" => Some((
                OPEN_BATTERY_SETTINGS,
                Action::OpenUrl(BATTERY_SETTINGS_URL.to_owned()),
            )),
            _ => None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = stable_id;
        None
    }
}

impl Plugin for MonitorPlugin {
    fn id(&self) -> u16 {
        PluginId::MONITOR
    }

    fn name(&self) -> &'static str {
        "monitor"
    }

    fn scope(&self) -> Scope {
        Scope::Monitor
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let row = view
            .rows
            .iter()
            .find(|r| r.stable_id == stable_id)
            .ok_or(Error::NotFound {
                what: "monitor stat",
            })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(format!("{} {}", row.title, row.accessory))),
            Pick::Alternate => Ok(alternate_for(stable_id).map_or(Action::None, |(_, a)| a)),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.push(COPY_VALUE);
        if let Some((alt, _)) = alternate_for(stable_id) {
            out.push(alt);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        #[cfg(target_os = "macos")]
        {
            shortcuts_of_actions(&[COPY_VALUE, OPEN_ACTIVITY_MONITOR], out);
        }
        #[cfg(not(target_os = "macos"))]
        {
            shortcuts_of_actions(&[COPY_VALUE], out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::compute::{
        format_battery_subtitle, format_disk, format_network_rates, format_rate_decimal,
    };
    use super::{MonitorPlugin, MonitorSample};
    use crate::abi::Pick;
    use crate::abi_monitor::{
        MONITOR_FLAG_CHARGED, MONITOR_FLAG_CHARGING, MONITOR_FLAG_HAS_BATTERY,
        MONITOR_FLAG_HAS_DISK, MONITOR_FLAG_ON_POWER,
    };
    use crate::action::Action;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{ActionsOut, RowPlace};
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    fn base_sample(taken_at_ns: u64) -> MonitorSample {
        MonitorSample {
            flags: MONITOR_FLAG_HAS_DISK | MONITOR_FLAG_HAS_BATTERY | MONITOR_FLAG_CHARGING,
            taken_at_ns,
            cpu_busy_ticks: 100,
            cpu_total_ticks: 1000,
            memory_total_bytes: 16 * 1024 * 1024 * 1024,
            memory_used_bytes: 11_489_037_517, // ~10.7 GiB
            disk_total_bytes: 494_000_000_000,
            disk_available_bytes: 212_000_000_000,
            net_received_bytes: 1_000_000,
            net_sent_bytes: 500_000,
            cpu_count: 10,
            battery_percent: 84,
            battery_minutes: 65,
            disk_name: "Macintosh HD".to_owned(),
        }
    }

    fn collect_rows(plugin: &MonitorPlugin, q: &str) -> Vec<(String, String, String, String)> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set(q);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut query = Query {
            raw: q,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(16);
        view.search(&mut query, &mut sink);
        let input = RowInput {
            raw: q,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        sink.finish()
            .iter()
            .filter_map(|h| {
                scratch.clear();
                let r = view.row(h, &input, &mut scratch)?;
                Some((
                    r.stable_id.to_owned(),
                    r.title.to_owned(),
                    r.accessory.to_owned(),
                    r.subtitle.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn first_sample_reads_measuring() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        let rows = collect_rows(&plugin, "");
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows[0],
            (
                "cpu".into(),
                "CPU".into(),
                "Measuring\u{2026}".into(),
                "10 cores".into()
            )
        );
        assert_eq!(
            rows[4],
            (
                "network".into(),
                "Network".into(),
                "Measuring\u{2026}".into(),
                "All connections".into()
            )
        );
    }

    #[test]
    fn cpu_percent_is_the_busy_share_of_the_tick_delta() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        let mut s2 = base_sample(2_000_000_000);
        s2.cpu_busy_ticks = 330; // +230
        s2.cpu_total_ticks = 2000; // +1000 => 23 %
        plugin.set_sample(s2).unwrap();
        let rows = collect_rows(&plugin, "");
        assert_eq!(rows[0].2, "23 %");
    }

    #[test]
    fn a_counter_that_goes_down_keeps_the_previous_value() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        let mut s2 = base_sample(2_000_000_000);
        s2.cpu_busy_ticks = 330;
        s2.cpu_total_ticks = 2000;
        s2.net_received_bytes = 2_200_000; // +1.2 MB/s
        s2.net_sent_bytes = 585_000; // +85 KB/s
        plugin.set_sample(s2).unwrap();

        let mut s3 = base_sample(3_000_000_000);
        s3.cpu_busy_ticks = 10; // wrapped / decreased
        s3.cpu_total_ticks = 50;
        s3.net_received_bytes = 100; // reset
        s3.net_sent_bytes = 50;
        plugin.set_sample(s3).unwrap();

        let rows = collect_rows(&plugin, "");
        assert_eq!(rows[0].2, "23 %");
        assert_eq!(rows[4].2, "\u{2193} 1.2 MB/s \u{2191} 85 KB/s");
        assert!(plugin.counter_resets() >= 2);
    }

    #[test]
    fn network_rates_use_the_clock_delta() {
        assert_eq!(format_rate_decimal(0), "0 KB/s");
        assert_eq!(format_rate_decimal(85_000), "85 KB/s");
        assert_eq!(format_rate_decimal(1_200_000), "1.2 MB/s");
        assert_eq!(format_rate_decimal(1_000_000_000), "1.0 GB/s");
        assert_eq!(
            format_network_rates(1_200_000, 85_000),
            "\u{2193} 1.2 MB/s \u{2191} 85 KB/s"
        );
    }

    #[test]
    fn memory_and_disk_words_use_each_os_unit_base() {
        let (acc, sub) = format_disk(212_000_000_000, 494_000_000_000, "Macintosh HD");
        #[cfg(not(windows))]
        {
            assert_eq!(acc, "212 GB free");
            assert_eq!(sub, "Macintosh HD \u{00b7} 494 GB");
        }
        #[cfg(windows)]
        {
            assert_eq!(acc, "197 GB free");
            assert_eq!(sub, "Macintosh HD \u{00b7} 460 GB");
        }
    }

    #[test]
    fn battery_words_cover_every_state() {
        assert_eq!(
            format_battery_subtitle(MONITOR_FLAG_CHARGING | MONITOR_FLAG_ON_POWER, 65),
            "Charging \u{00b7} 1 h 5 min to full"
        );
        assert_eq!(
            format_battery_subtitle(MONITOR_FLAG_CHARGING | MONITOR_FLAG_ON_POWER, -1),
            "Charging"
        );
        assert_eq!(
            format_battery_subtitle(MONITOR_FLAG_ON_POWER | MONITOR_FLAG_CHARGED, -1),
            "Fully charged"
        );
        assert_eq!(
            format_battery_subtitle(MONITOR_FLAG_ON_POWER, -1),
            "On power adapter"
        );
        assert_eq!(
            format_battery_subtitle(0, 252),
            "On battery \u{00b7} 4 h 12 min left"
        );
        assert_eq!(
            format_battery_subtitle(0, -1),
            "On battery \u{00b7} calculating time left"
        );
    }

    #[test]
    fn rows_keep_their_order_while_values_change() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        let mut s2 = base_sample(2_000_000_000);
        s2.cpu_busy_ticks = 900;
        s2.cpu_total_ticks = 2000;
        plugin.set_sample(s2).unwrap();
        let ids: Vec<String> = collect_rows(&plugin, "").into_iter().map(|r| r.0).collect();
        assert_eq!(ids, vec!["cpu", "memory", "disk", "battery", "network"]);
    }

    #[test]
    fn no_battery_row_without_a_battery() {
        let plugin = MonitorPlugin::new();
        let mut s = base_sample(1_000_000_000);
        s.flags = MONITOR_FLAG_HAS_DISK;
        plugin.set_sample(s).unwrap();
        let ids: Vec<String> = collect_rows(&plugin, "").into_iter().map(|r| r.0).collect();
        assert_eq!(ids, vec!["cpu", "memory", "disk", "network"]);
    }

    #[test]
    fn a_sample_breaking_the_rules_is_refused_and_keeps_the_last() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(2_000_000_000)).unwrap();

        let mut bad_time = base_sample(1_000_000_000);
        assert!(plugin.set_sample(bad_time.clone()).is_err());

        bad_time.taken_at_ns = 3_000_000_000;
        bad_time.battery_percent = 101;
        assert!(plugin.set_sample(bad_time.clone()).is_err());

        bad_time.battery_percent = 50;
        bad_time.memory_used_bytes = bad_time.memory_total_bytes + 1;
        assert!(plugin.set_sample(bad_time).is_err());

        assert_eq!(collect_rows(&plugin, "").len(), 5);
    }

    #[test]
    fn clear_drops_both_samples() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        plugin.clear();
        assert_eq!(collect_rows(&plugin, "").len(), 0);
        // A sample with an earlier timestamp is now accepted because the previous baseline was cleared.
        plugin.set_sample(base_sample(500_000_000)).unwrap();
        assert_eq!(collect_rows(&plugin, "")[0].2, "Measuring\u{2026}");
    }

    #[test]
    fn alternate_entries_follow_the_os_table() {
        let plugin = MonitorPlugin::new();
        plugin.set_sample(base_sample(1_000_000_000)).unwrap();
        let mut actions = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("cpu", RowPlace::Search, &mut actions);
        let list = actions.finish();
        #[cfg(target_os = "macos")]
        {
            assert_eq!(list.len(), 2);
            assert!(matches!(
                plugin.activate("cpu", "", Pick::Alternate).unwrap(),
                Action::OpenApp(_)
            ));
            assert!(matches!(
                plugin.activate("disk", "", Pick::Alternate).unwrap(),
                Action::OpenUrl(_)
            ));
            assert!(matches!(
                plugin.activate("battery", "", Pick::Alternate).unwrap(),
                Action::OpenUrl(_)
            ));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(list.len(), 1);
            assert_eq!(
                plugin.activate("cpu", "", Pick::Alternate).unwrap(),
                Action::None
            );
        }
    }
}
