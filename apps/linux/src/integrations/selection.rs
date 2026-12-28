//! One-shot Wayland primary selection reader using `ext-data-control-v1` (falling back to
//! `zwlr-data-control-unstable-v1`). Reads ONCE when the launcher opens, respects privacy and
//! password-manager MIME markers before requesting bytes, never records to clipboard history, and
//! never logs selection content.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use flash_core::{Core, TEXT_INPUT_MAX_BYTES, TextSource};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1, ext_data_control_manager_v1, ext_data_control_offer_v1,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1, zwlr_data_control_manager_v1, zwlr_data_control_offer_v1,
};

use crate::clipboard_watch::{pick_text_mime, should_skip_mimes};

const READ_TIMEOUT: Duration = Duration::from_millis(400);
const ROUNDTRIP_TIMEOUT: Duration = Duration::from_millis(400);

/// Reads the current Wayland primary selection once on a short-lived worker thread, feeds it
/// into `core.text_input_set(..., TextSource::Selection, 0)`, and passes the text to `on_text`
/// so callers can gate Quicklink prefill without exposing a core getter. Never blocks the GTK
/// thread, never records in clipboard history, and never logs the selected text.
pub fn capture_primary_selection_once(
    core: Arc<Core>,
    on_text: impl FnOnce(Option<String>) + Send + 'static,
) {
    crate::panel::spawn_worker("flash-primary-sel", move || {
        let result = match read_primary_selection_bounded() {
            Ok(Some(text)) => {
                if let Err(err) = core.text_input_set(&text, TextSource::Selection, 0) {
                    crate::panel::report_core_error("text_input_set", &err);
                }
                Some(text)
            }
            Ok(None) | Err(_) => {
                // Compositor may not expose data-control; clear stale input silently.
                let _ = core.text_input_clear();
                None
            }
        };
        on_text(result);
    });
}

/// Clears any held selected text when the launcher hides.
pub fn clear_selection(core: &Core) {
    let _ = core.text_input_clear();
}

/// Reads the current primary selection text once with strict byte and time bounds.
fn read_primary_selection_bounded() -> Result<Option<String>, String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("flash-primary-rt".to_owned())
        .spawn(move || {
            let res = read_primary_selection_sync();
            let _ = tx.send(res);
        })
        .map_err(|e| format!("spawn failed: {e}"))?;
    rx.recv_timeout(ROUNDTRIP_TIMEOUT + READ_TIMEOUT)
        .map_err(|_| "primary selection read timed out".to_owned())?
}

fn read_primary_selection_sync() -> Result<Option<String>, String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("Wayland connect: {e}"))?;
    let display = conn.display();
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();

    let mut state = PrimaryState {
        conn: conn.clone(),
        seat: None,
        ext_manager: None,
        wlr_manager: None,
        ext_mimes: HashMap::new(),
        wlr_mimes: HashMap::new(),
        result: None,
        done: false,
    };

    display.get_registry(&qh, ());
    queue
        .roundtrip(&mut state)
        .map_err(|e| format!("Wayland registry roundtrip: {e}"))?;

    let Some(seat) = state.seat.clone() else {
        return Err("no wl_seat".to_owned());
    };

    if let Some(ext) = state.ext_manager.clone() {
        let dev = ext.get_data_device(&seat, &qh, ());
        let _ = queue.roundtrip(&mut state);
        dev.destroy();
    } else if let Some(wlr) = state.wlr_manager.clone() {
        let dev = wlr.get_data_device(&seat, &qh, ());
        let _ = queue.roundtrip(&mut state);
        dev.destroy();
    } else {
        return Err("compositor lacks data-control protocol".to_owned());
    }

    Ok(state.result)
}

fn read_pipe_bounded(mut reader: std::io::PipeReader, max_bytes: usize) -> Option<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("flash-primary-pipe".to_owned())
        .spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8 * 1024];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if buf.len().saturating_add(n) > max_bytes {
                            let _ = tx.send(None);
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        let _ = tx.send(None);
                        return;
                    }
                }
            }
            let _ = tx.send(Some(buf));
        })
        .ok()?;
    rx.recv_timeout(READ_TIMEOUT).ok().flatten()
}

fn accept_primary_text(bytes: Vec<u8>) -> Option<String> {
    if bytes.is_empty() || bytes.len() > TEXT_INPUT_MAX_BYTES {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() { None } else { Some(text) }
}

struct PrimaryState {
    conn: Connection,
    seat: Option<wl_seat::WlSeat>,
    ext_manager: Option<ext_data_control_manager_v1::ExtDataControlManagerV1>,
    wlr_manager: Option<zwlr_data_control_manager_v1::ZwlrDataControlManagerV1>,
    ext_mimes: HashMap<wayland_client::backend::ObjectId, Vec<String>>,
    wlr_mimes: HashMap<wayland_client::backend::ObjectId, Vec<String>>,
    result: Option<String>,
    done: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for PrimaryState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, version.min(2), qh, ()));
                }
                "ext_data_control_manager_v1" if state.ext_manager.is_none() => {
                    state.ext_manager = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "zwlr_data_control_manager_v1" if state.wlr_manager.is_none() => {
                    state.wlr_manager = Some(registry.bind(name, version.min(2), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for PrimaryState {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_data_control_manager_v1::ExtDataControlManagerV1, ()> for PrimaryState {
    fn event(
        _: &mut Self,
        _: &ext_data_control_manager_v1::ExtDataControlManagerV1,
        _: ext_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_data_control_device_v1::ExtDataControlDeviceV1, ()> for PrimaryState {
    fn event(
        state: &mut Self,
        _: &ext_data_control_device_v1::ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::PrimarySelection { id: Some(offer) } => {
                let mimes = state.ext_mimes.remove(&offer.id()).unwrap_or_default();
                if !state.done
                    && !should_skip_mimes(&mimes)
                    && let Some(mime) = pick_text_mime(&mimes)
                    && let Ok((reader, writer)) = std::io::pipe()
                {
                    offer.receive(mime, writer.as_fd());
                    drop(writer);
                    let _ = state.conn.flush();
                    state.result = read_pipe_bounded(reader, TEXT_INPUT_MAX_BYTES)
                        .and_then(accept_primary_text);
                    state.done = true;
                }
                offer.destroy();
            }
            ext_data_control_device_v1::Event::PrimarySelection { id: None } => {
                state.done = true;
            }
            ext_data_control_device_v1::Event::Selection { id: Some(offer) } => {
                offer.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(PrimaryState, ext_data_control_device_v1::ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ext_data_control_offer_v1::ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ext_data_control_offer_v1::ExtDataControlOfferV1, ()> for PrimaryState {
    fn event(
        state: &mut Self,
        offer: &ext_data_control_offer_v1::ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            state
                .ext_mimes
                .entry(offer.id())
                .or_default()
                .push(mime_type);
        }
    }
}

impl Dispatch<zwlr_data_control_manager_v1::ZwlrDataControlManagerV1, ()> for PrimaryState {
    fn event(
        _: &mut Self,
        _: &zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
        _: zwlr_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_data_control_device_v1::ZwlrDataControlDeviceV1, ()> for PrimaryState {
    fn event(
        state: &mut Self,
        _: &zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::PrimarySelection { id: Some(offer) } => {
                let mimes = state.wlr_mimes.remove(&offer.id()).unwrap_or_default();
                if !state.done
                    && !should_skip_mimes(&mimes)
                    && let Some(mime) = pick_text_mime(&mimes)
                    && let Ok((reader, writer)) = std::io::pipe()
                {
                    offer.receive(mime, writer.as_fd());
                    drop(writer);
                    let _ = state.conn.flush();
                    state.result = read_pipe_bounded(reader, TEXT_INPUT_MAX_BYTES)
                        .and_then(accept_primary_text);
                    state.done = true;
                }
                offer.destroy();
            }
            zwlr_data_control_device_v1::Event::PrimarySelection { id: None } => {
                state.done = true;
            }
            zwlr_data_control_device_v1::Event::Selection { id: Some(offer) } => {
                offer.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(PrimaryState, zwlr_data_control_device_v1::ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (zwlr_data_control_offer_v1::ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<zwlr_data_control_offer_v1::ZwlrDataControlOfferV1, ()> for PrimaryState {
    fn event(
        state: &mut Self,
        offer: &zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            state
                .wlr_mimes
                .entry(offer.id())
                .or_default()
                .push(mime_type);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_whitespace_and_oversized_primary_text() {
        assert_eq!(accept_primary_text(Vec::new()), None);
        assert_eq!(accept_primary_text(b"   \n\t ".to_vec()), None);
        assert_eq!(
            accept_primary_text(vec![b'a'; TEXT_INPUT_MAX_BYTES + 1]),
            None
        );
        assert_eq!(
            accept_primary_text(b"hello".to_vec()),
            Some("hello".to_owned())
        );
    }
}
