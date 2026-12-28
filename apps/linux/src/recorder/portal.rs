//! `org.freedesktop.portal.ScreenCast` client over existing `gtk4::gio` D-Bus (zero unsafe code).

use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use gtk4::gio;
use gtk4::gio::prelude::*;
use gtk4::glib;

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST_IFACE: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
const SESSION_IFACE: &str = "org.freedesktop.portal.Session";

const DBUS_TIMEOUT_MS: i32 = 15_000;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const START_RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);

/// Source types bitmask: 1 = MONITOR, 2 = WINDOW.
const SOURCE_MONITOR_OR_WINDOW: u32 = 3;
/// Cursor mode: 2 = embedded in stream.
const CURSOR_MODE_EMBEDDED: u32 = 2;

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Keeps the ScreenCast portal session alive until explicitly closed or dropped.
pub struct PortalSession {
    conn: gio::DBusConnection,
    session_path: String,
    closed: bool,
}

impl PortalSession {
    fn close_inner(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        close_session(&self.conn, &self.session_path);
    }
}

impl Drop for PortalSession {
    fn drop(&mut self) {
        self.close_inner();
    }
}

/// Active portal ScreenCast session carrying the PipeWire remote socket FD and stream node id.
pub struct PortalStream {
    pub node_id: u32,
    pub pw_fd: OwnedFd,
    pub session: PortalSession,
}

impl PortalStream {
    /// Requests user permission through the ScreenCast portal and opens the PipeWire remote FD.
    pub fn open() -> Result<Self, String> {
        let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .map_err(|e| format!("Could not connect to D-Bus session bus: {e}"))?;
        let sender = conn
            .unique_name()
            .ok_or_else(|| "D-Bus connection has no unique name.".to_owned())?;
        let sender_token = sender.trim_start_matches(':').replace('.', "_");

        let seq = TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let session_token = format!("flash_sess_{pid}_{seq}");

        // 1. CreateSession
        let create_token = format!("flash_req_{pid}_{seq}_c");
        let create_path = request_path(&sender_token, &create_token);
        let create_rx = subscribe_response(&conn, &create_path);
        let create_opts = glib::VariantDict::new(None);
        create_opts.insert("handle_token", &create_token);
        create_opts.insert("session_handle_token", &session_token);
        let create_reply = conn
            .call_sync(
                Some(PORTAL_BUS),
                PORTAL_PATH,
                SCREENCAST_IFACE,
                "CreateSession",
                Some(&glib::Variant::tuple_from_iter([create_opts.end()])),
                Some(glib::VariantTy::new("(o)").expect("valid variant ty")),
                gio::DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                gio::Cancellable::NONE,
            )
            .map_err(|e| format!("ScreenCast CreateSession failed: {e}"))?;
        let _ = create_reply;
        let create_res = wait_response(&conn, create_rx, RESPONSE_TIMEOUT)?;
        let session_path = variant_dict_string(&create_res, "session_handle")
            .ok_or_else(|| "ScreenCast portal did not return a session handle.".to_owned())?;

        let mut guard = SessionCloser {
            conn: conn.clone(),
            session_path: session_path.clone(),
            active: true,
        };

        let session_handle = glib::variant::ObjectPath::try_from(session_path.clone())
            .map_err(|e| format!("ScreenCast portal returned an invalid session handle: {e}"))?
            .to_variant();

        // 2. SelectSources
        let sel_token = format!("flash_req_{pid}_{seq}_s");
        let sel_path = request_path(&sender_token, &sel_token);
        let sel_rx = subscribe_response(&conn, &sel_path);
        let sel_opts = glib::VariantDict::new(None);
        sel_opts.insert("handle_token", &sel_token);
        sel_opts.insert("types", SOURCE_MONITOR_OR_WINDOW);
        sel_opts.insert("multiple", false);
        sel_opts.insert("cursor_mode", CURSOR_MODE_EMBEDDED);
        conn.call_sync(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            SCREENCAST_IFACE,
            "SelectSources",
            Some(&glib::Variant::tuple_from_iter([
                session_handle.clone(),
                sel_opts.end(),
            ])),
            Some(glib::VariantTy::new("(o)").expect("valid variant ty")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("ScreenCast SelectSources failed: {e}"))?;
        let _ = wait_response(&conn, sel_rx, RESPONSE_TIMEOUT)?;

        // 3. Start (shows compositor screen/window picker dialog)
        let start_token = format!("flash_req_{pid}_{seq}_t");
        let start_path = request_path(&sender_token, &start_token);
        let start_rx = subscribe_response(&conn, &start_path);
        let start_opts = glib::VariantDict::new(None);
        start_opts.insert("handle_token", &start_token);
        conn.call_sync(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            SCREENCAST_IFACE,
            "Start",
            Some(&glib::Variant::tuple_from_iter([
                session_handle.clone(),
                "".to_variant(),
                start_opts.end(),
            ])),
            Some(glib::VariantTy::new("(o)").expect("valid variant ty")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("ScreenCast Start failed: {e}"))?;
        let start_res = wait_response(&conn, start_rx, START_RESPONSE_TIMEOUT)?;
        let node_id = parse_first_stream_node_id(&start_res)
            .ok_or_else(|| "ScreenCast portal returned no video stream.".to_owned())?;

        // 4. OpenPipeWireRemote -> UnixFDList
        let pw_opts = glib::VariantDict::new(None);
        let (reply, fd_list) = conn
            .call_with_unix_fd_list_sync(
                Some(PORTAL_BUS),
                PORTAL_PATH,
                SCREENCAST_IFACE,
                "OpenPipeWireRemote",
                Some(&glib::Variant::tuple_from_iter([
                    session_handle,
                    pw_opts.end(),
                ])),
                Some(glib::VariantTy::new("(h)").expect("valid variant ty")),
                gio::DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                Option::<&gio::UnixFDList>::None,
                gio::Cancellable::NONE,
            )
            .map_err(|e| format!("OpenPipeWireRemote failed: {e}"))?;
        let glib::variant::Handle(fd_idx) = reply.child_value(0).get().ok_or_else(|| {
            "OpenPipeWireRemote returned an invalid file descriptor index.".to_owned()
        })?;
        let fd_list = fd_list
            .ok_or_else(|| "OpenPipeWireRemote returned no file descriptor list.".to_owned())?;
        let pw_fd = fd_list
            .get(fd_idx)
            .map_err(|e| format!("Could not extract PipeWire file descriptor: {e}"))?;

        guard.active = false;
        Ok(Self {
            node_id,
            pw_fd,
            session: PortalSession {
                conn,
                session_path,
                closed: false,
            },
        })
    }
}

struct SessionCloser {
    conn: gio::DBusConnection,
    session_path: String,
    active: bool,
}

impl Drop for SessionCloser {
    fn drop(&mut self) {
        if self.active {
            close_session(&self.conn, &self.session_path);
        }
    }
}

fn close_session(conn: &gio::DBusConnection, session_path: &str) {
    let _ = conn.call_sync(
        Some(PORTAL_BUS),
        session_path,
        SESSION_IFACE,
        "Close",
        None,
        None,
        gio::DBusCallFlags::NONE,
        3_000,
        gio::Cancellable::NONE,
    );
}

fn request_path(sender_token: &str, req_token: &str) -> String {
    format!("/org/freedesktop/portal/desktop/request/{sender_token}/{req_token}")
}

struct ResponseSub {
    _sub: gio::SignalSubscription,
    rx: mpsc::Receiver<(u32, glib::Variant)>,
}

fn subscribe_response(conn: &gio::DBusConnection, obj_path: &str) -> ResponseSub {
    let (tx, rx) = mpsc::channel();
    let sub = conn.subscribe_to_signal(
        Some(PORTAL_BUS),
        Some(REQUEST_IFACE),
        Some("Response"),
        Some(obj_path),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            let code = sig.parameters.child_value(0).get::<u32>().unwrap_or(2);
            let results = sig.parameters.child_value(1);
            let _ = tx.send((code, results));
        },
    );
    ResponseSub { _sub: sub, rx }
}

fn wait_response(
    _conn: &gio::DBusConnection,
    sub: ResponseSub,
    timeout: Duration,
) -> Result<glib::Variant, String> {
    let res = sub.rx.recv_timeout(timeout);
    drop(sub);
    match res {
        Ok((0, results)) => Ok(results),
        Ok((1, _)) => Err("Screen recording cancelled.".to_owned()),
        Ok(_) => Err("ScreenCast portal request failed.".to_owned()),
        Err(_) => Err("ScreenCast portal timed out waiting for response.".to_owned()),
    }
}

fn variant_dict_string(dict: &glib::Variant, key: &str) -> Option<String> {
    let vd = glib::VariantDict::new(Some(dict));
    vd.lookup::<String>(key).ok().flatten()
}

fn parse_first_stream_node_id(dict: &glib::Variant) -> Option<u32> {
    let vd = glib::VariantDict::new(Some(dict));
    let streams = vd.lookup_value("streams", None)?;
    if streams.n_children() == 0 {
        return None;
    }
    let first = streams.child_value(0);
    first.child_value(0).get::<u32>()
}
