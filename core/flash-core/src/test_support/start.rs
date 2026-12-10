//! Folders, configs and cores the tests start from.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, EventSink};
use crate::test_support::events::{Gate, Got, channel_sink, gated_sink};
use crate::test_support::records::app;

// 2026-11-25T08:00:00Z: later than any real clock this suite runs under is not needed, only fixed.
pub(crate) const T0: i64 = 1_795_593_600_000;

pub(crate) fn temp_dir_in(area: &str, name: &str) -> PathBuf {
    flash_testkit::held(area, name)
}

pub(crate) fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core-ranking", name)
}

pub(crate) fn config(dir: &Path, sink: Option<EventSink>, clock: &Arc<CoreClock>) -> CoreConfig {
    CoreConfig {
        data_dir: dir.to_owned(),
        events: sink,
        clock: Some(Arc::clone(clock)),
        ..CoreConfig::default()
    }
}

pub(crate) fn apps_core(name: &str) -> (Core, Receiver<Got>, Arc<CoreClock>, PathBuf) {
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let dir = temp_dir(name);
    let core = Core::new(config(&dir, Some(sink), &clock)).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
        app("com.apple.Notes", "Notes"),
    ])
    .unwrap();
    (core, rx, clock, dir)
}

pub(crate) fn core_at(dir: &Path) -> (Core, Receiver<Got>, Arc<Gate>) {
    let (core, rx, gate, _sink) = core_at_with_sink(dir);
    (core, rx, gate)
}

pub(crate) fn core_at_with_sink(dir: &Path) -> (Core, Receiver<Got>, Arc<Gate>, EventSink) {
    let (sink, rx, gate) = gated_sink();
    let core = Core::new(config(
        dir,
        Some(Arc::clone(&sink)),
        &Arc::new(CoreClock::fixed(T0)),
    ))
    .unwrap();
    (core, rx, gate, sink)
}
