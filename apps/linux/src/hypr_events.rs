//! Background listener for Hyprland's `.socket2.sock` event stream with bounded reconnect backoff.

use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::hyprland;

const READ_TIMEOUT: Duration = Duration::from_millis(500);
const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
const MAX_LINE_BYTES: usize = 8192;

/// Filtered Hyprland socket2 events consumed by hotkeys, window tracking, and Auto-Quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HyprEvent {
    ConfigReloaded,
    Reconnected,
    WindowsChanged,
    /// Newly focused window class (empty when unfocused). Title is discarded to protect privacy.
    ActiveWindow(String),
}

/// Handle controlling the background `.socket2.sock` listener thread.
pub struct HyprEventWatcher {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl HyprEventWatcher {
    pub fn start(on_event: impl Fn(HyprEvent) + Send + 'static) -> Option<Self> {
        hyprland::socket2_path()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("flash-hypr-events".to_owned())
            .spawn(move || run_loop(stop_bg, on_event))
            .ok()?;
        Some(Self {
            stop,
            handle: Some(handle),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for HyprEventWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Parses a single socket2 line (`EVENT>>DATA`) into a relevant [`HyprEvent`].
pub fn parse_event_line(line: &str) -> Option<HyprEvent> {
    let (event, data) = line.trim_end_matches(['\r', '\n']).split_once(">>")?;
    match event {
        "configreloaded" => Some(HyprEvent::ConfigReloaded),
        "activewindow" => {
            let class = data
                .split_once(',')
                .map_or(data, |(cls, _)| cls)
                .trim()
                .to_owned();
            Some(HyprEvent::ActiveWindow(class))
        }
        "openwindow" | "closewindow" | "movewindow" | "movewindowv2" | "windowtitle"
        | "windowtitlev2" | "activewindowv2" | "fullscreen" | "changefloatingmode" | "urgent"
        | "minimize" | "pin" | "workspace" | "workspacev2" | "focusedmon" | "focusedmonv2" => {
            Some(HyprEvent::WindowsChanged)
        }
        _ => None,
    }
}

fn run_loop(stop: Arc<AtomicBool>, on_event: impl Fn(HyprEvent) + Send + 'static) {
    let mut ever_connected = false;
    let mut backoff = INITIAL_BACKOFF;
    let mut last_sock: Option<PathBuf> = None;

    while !stop.load(Ordering::Acquire) {
        let Some(sock) = hyprland::discover_socket2_path() else {
            if !sleep_interruptible(&stop, backoff) {
                break;
            }
            backoff = (backoff * 2).min(MAX_BACKOFF);
            continue;
        };

        let Ok(stream) = UnixStream::connect(&sock) else {
            if !sleep_interruptible(&stop, backoff) {
                break;
            }
            backoff = (backoff * 2).min(MAX_BACKOFF);
            continue;
        };

        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
        let reconnected = ever_connected || last_sock.as_ref().is_some_and(|prev| prev != &sock);
        ever_connected = true;
        last_sock = Some(sock);
        backoff = INITIAL_BACKOFF;

        if reconnected {
            on_event(HyprEvent::Reconnected);
        }

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while !stop.load(Ordering::Acquire) {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(n) if n > MAX_LINE_BYTES => continue,
                Ok(_) => {
                    if let Some(ev) = parse_event_line(&line) {
                        on_event(ev);
                    }
                }
                Err(e)
                    if e.kind() == ErrorKind::WouldBlock
                        || e.kind() == ErrorKind::TimedOut
                        || e.kind() == ErrorKind::Interrupted =>
                {
                    continue;
                }
                Err(_) => break,
            }
        }

        if !stop.load(Ordering::Acquire) && !sleep_interruptible(&stop, backoff) {
            break;
        }
    }
}

fn sleep_interruptible(stop: &AtomicBool, total: Duration) -> bool {
    let step = Duration::from_millis(50);
    let mut waited = Duration::ZERO;
    while waited < total {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        let chunk = step.min(total - waited);
        thread::sleep(chunk);
        waited += chunk;
    }
    !stop.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_configreload_and_window_events() {
        assert_eq!(
            parse_event_line("configreloaded>>\n"),
            Some(HyprEvent::ConfigReloaded)
        );
        assert_eq!(
            parse_event_line("openwindow>>55e5,1,kitty,kitty\n"),
            Some(HyprEvent::WindowsChanged)
        );
        assert_eq!(
            parse_event_line("closewindow>>55e5\n"),
            Some(HyprEvent::WindowsChanged)
        );
        assert_eq!(
            parse_event_line("windowtitlev2>>55e5,New Title\n"),
            Some(HyprEvent::WindowsChanged)
        );
        assert_eq!(
            parse_event_line("activewindow>>firefox,Private Page, Title\n"),
            Some(HyprEvent::ActiveWindow("firefox".to_owned()))
        );
        assert_eq!(
            parse_event_line("activewindow>>,\n"),
            Some(HyprEvent::ActiveWindow(String::new()))
        );
        assert_eq!(parse_event_line("bell>>55e5\n"), None);
    }
}
