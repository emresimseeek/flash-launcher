//! Every docker call is bounded: a deadline, an output cap, and a stop that closing reaches.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_plugin_host::{RunOutcome, RunResult, RunSpec, RunStop};

use super::{DOCKER_PS_CAP, DOCKER_PS_TIMEOUT, DockerPlugin};
use crate::core::Workers;
use crate::plugins::terminals::TerminalResolver;
use crate::program_runs::{ProgramRunner, ProgramRuns};
use crate::search::Shared;

/// Stands in for a daemon that hangs: it waits until stopped, bounded so a missed stop fails
/// the test instead of hanging it.
struct HangingRunner {
    started: Mutex<Option<mpsc::Sender<()>>>,
    saw_stop: AtomicBool,
}

impl ProgramRunner for HangingRunner {
    fn execute(&self, _spec: &RunSpec, stop: &RunStop) -> RunResult {
        if let Some(started) = self.started.lock().unwrap().take() {
            started.send(()).unwrap();
        }
        let give_up = Instant::now() + Duration::from_secs(10);
        while Instant::now() < give_up {
            if stop.is_stopped() {
                self.saw_stop.store(true, Ordering::SeqCst);
                return RunResult::empty(RunOutcome::Cancelled);
            }
            std::thread::yield_now();
        }
        RunResult::empty(RunOutcome::TimedOut)
    }
}

#[test]
fn closing_the_core_stops_a_docker_call_that_hangs() {
    let (started_tx, started_rx) = mpsc::channel();
    let runner = Arc::new(HangingRunner {
        started: Mutex::new(Some(started_tx)),
        saw_stop: AtomicBool::new(false),
    });
    let search = Shared::new();
    let runs = Arc::new(ProgramRuns::new(
        0,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(Workers::default())),
        Arc::clone(&search),
        Arc::clone(&runner) as Arc<dyn ProgramRunner>,
    ));
    let plugin = DockerPlugin::new(
        true,
        Arc::clone(&runs),
        Arc::new(TerminalResolver::new()),
        search,
        None,
    );

    std::thread::scope(|scope| {
        let call = scope.spawn(|| plugin.load_snapshot());
        started_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the docker call reached the runner");
        runs.stop_all();
        call.join().unwrap();
    });

    assert!(runner.saw_stop.load(Ordering::SeqCst));
}

#[test]
fn a_docker_call_that_starts_after_closing_is_stopped_at_once() {
    let runner = Arc::new(HangingRunner {
        started: Mutex::new(None),
        saw_stop: AtomicBool::new(false),
    });
    let search = Shared::new();
    let is_closing = Arc::new(AtomicBool::new(false));
    let runs = Arc::new(ProgramRuns::new(
        0,
        Arc::clone(&is_closing),
        Arc::new(Mutex::new(Workers::default())),
        Arc::clone(&search),
        Arc::clone(&runner) as Arc<dyn ProgramRunner>,
    ));
    let plugin = DockerPlugin::new(
        true,
        Arc::clone(&runs),
        Arc::new(TerminalResolver::new()),
        search,
        None,
    );
    is_closing.store(true, Ordering::Release);
    runs.stop_all();

    let _ = plugin.load_snapshot();

    assert!(runner.saw_stop.load(Ordering::SeqCst));
}

/// Keeps the deadline and output cap of the last run it was asked for.
#[derive(Default)]
struct RecordingRunner {
    seen: Mutex<Option<(Duration, Option<usize>)>>,
}

impl ProgramRunner for RecordingRunner {
    fn execute(&self, spec: &RunSpec, _stop: &RunStop) -> RunResult {
        *self.seen.lock().unwrap() =
            Some((spec.deadline, spec.capture.as_ref().map(|c| c.cap_bytes)));
        RunResult::plain(RunOutcome::Exited(0), Vec::new())
    }
}

#[test]
fn container_listing_runs_with_a_deadline_and_an_output_cap() {
    let runner = Arc::new(RecordingRunner::default());
    let search = Shared::new();
    let runs = Arc::new(ProgramRuns::new(
        0,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(Workers::default())),
        Arc::clone(&search),
        Arc::clone(&runner) as Arc<dyn ProgramRunner>,
    ));
    let plugin = DockerPlugin::new(true, runs, Arc::new(TerminalResolver::new()), search, None);

    let _ = plugin.load_snapshot();

    let seen = runner.seen.lock().unwrap().take();
    assert_eq!(seen, Some((DOCKER_PS_TIMEOUT, Some(DOCKER_PS_CAP))));
}
