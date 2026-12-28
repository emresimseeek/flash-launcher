//! Freedesktop Secret Service (`org.freedesktop.secrets`) backend for `flash_core::cloud::HostServices`.
//!
//! Uses `gtk4::gio::DBusConnection` directly so no secrets ever appear on command lines, in logs,
//! or in files, and no extra D-Bus crate is required. Tests inject a private `DBusConnection`
//! pointing at an in-process fake service and never touch the owner's keyring.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use flash_core::cloud::{
    HostServices, HostStatus, SECRET_KEY_BYTES, SECRET_VALUE_BYTES, SecretReadResult,
};
use gtk4::gio::{self, DBusCallFlags, DBusConnection};
use gtk4::glib::prelude::ToVariant;
use gtk4::glib::variant::ObjectPath;
use gtk4::glib::{self, Variant, VariantDict, VariantTy};

const SECRET_BUS_NAME: &str = "org.freedesktop.secrets";
const SECRET_SERVICE_PATH: &str = "/org/freedesktop/secrets";
const IFACE_SERVICE: &str = "org.freedesktop.Secret.Service";
const IFACE_COLLECTION: &str = "org.freedesktop.Secret.Collection";
const IFACE_ITEM: &str = "org.freedesktop.Secret.Item";
const IFACE_SESSION: &str = "org.freedesktop.Secret.Session";
const IFACE_PROPS: &str = "org.freedesktop.DBus.Properties";

const APP_ID: &str = "app.flashlauncher.flash";
const SCHEMA_NAME: &str = "app.flashlauncher.flash.secret";
const CALL_TIMEOUT_MS: i32 = 5_000;

/// OS status code returned when the keyring exists but is locked and needs user unlock.
pub const ERR_KEYRING_LOCKED: i32 = 1;
/// OS status code returned when no `org.freedesktop.secrets` daemon is available on the bus.
pub const ERR_KEYRING_UNAVAILABLE: i32 = 2;
/// OS status code returned when the D-Bus call failed for another reason.
pub const ERR_KEYRING_FAILED: i32 = 3;

/// Human-readable message for a secret-store error code (contains no secret or user content).
pub fn describe_error(code: i32) -> &'static str {
    match code {
        ERR_KEYRING_LOCKED => "Keyring is locked. Unlock your keyring and try again.",
        ERR_KEYRING_UNAVAILABLE => {
            "Secret service (org.freedesktop.secrets) is unavailable. Install and start a keyring daemon such as gnome-keyring or KeePassXC."
        }
        _ => "Could not access the system keyring.",
    }
}

/// D-Bus Secret Service implementation of [`HostServices`].
pub struct SecretServiceHost {
    /// Optional fixed connection used by unit/integration tests on a private bus.
    custom_conn: Option<DBusConnection>,
    /// Optional bus name override when talking to a fake service on a private bus.
    bus_name: &'static str,
    /// Last user-visible error message without secret values.
    last_error: Mutex<Option<&'static str>>,
}

impl Default for SecretServiceHost {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretServiceHost {
    /// Creates a host backed by the user's session D-Bus (`org.freedesktop.secrets`).
    pub fn new() -> Self {
        Self {
            custom_conn: None,
            bus_name: SECRET_BUS_NAME,
            last_error: Mutex::new(None),
        }
    }

    /// Creates a host backed by an explicit D-Bus connection (for isolated tests).
    #[cfg(test)]
    pub fn with_connection(conn: DBusConnection) -> Self {
        Self {
            custom_conn: Some(conn),
            bus_name: "",
            last_error: Mutex::new(None),
        }
    }

    /// Returns the last keyring error message, if any.
    #[allow(dead_code)]
    pub fn last_error(&self) -> Option<&'static str> {
        self.last_error.lock().ok().and_then(|g| *g)
    }

    fn set_error(&self, msg: Option<&'static str>) {
        if let Ok(mut g) = self.last_error.lock() {
            *g = msg;
        }
    }

    fn connection(&self) -> Result<DBusConnection, (HostStatus, i32)> {
        if let Some(conn) = &self.custom_conn {
            return Ok(conn.clone());
        }
        static SESSION: OnceLock<Result<DBusConnection, ()>> = OnceLock::new();
        let conn = SESSION.get_or_init(|| {
            gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(|_| ())
        });
        conn.clone()
            .map_err(|()| (HostStatus::Failed, ERR_KEYRING_UNAVAILABLE))
    }

    fn destination(&self) -> Option<&str> {
        if self.bus_name.is_empty() {
            None
        } else {
            Some(self.bus_name)
        }
    }

    fn call(
        &self,
        conn: &DBusConnection,
        path: &str,
        iface: &str,
        method: &str,
        params: Option<&Variant>,
        reply_type: Option<&VariantTy>,
    ) -> Result<Variant, (HostStatus, i32)> {
        conn.call_sync(
            self.destination(),
            path,
            iface,
            method,
            params,
            reply_type,
            DBusCallFlags::NONE,
            CALL_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|err| classify_dbus_error(&err))
    }

    fn open_session(&self, conn: &DBusConnection) -> Result<String, (HostStatus, i32)> {
        let empty = "".to_variant();
        let params = ("plain", empty).to_variant();
        let reply = self.call(
            conn,
            SECRET_SERVICE_PATH,
            IFACE_SERVICE,
            "OpenSession",
            Some(&params),
            Some(VariantTy::new("(vo)").expect("valid dbus signature")),
        )?;
        let (_out, session_path): (Variant, String) = reply
            .get()
            .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
        Ok(session_path)
    }

    fn close_session(&self, conn: &DBusConnection, session_path: &str) {
        let _ = conn.call_sync(
            self.destination(),
            session_path,
            IFACE_SESSION,
            "Close",
            None,
            None,
            DBusCallFlags::NONE,
            CALL_TIMEOUT_MS,
            gio::Cancellable::NONE,
        );
    }

    fn search_items(
        &self,
        conn: &DBusConnection,
        key: &str,
    ) -> Result<(Vec<String>, Vec<String>), (HostStatus, i32)> {
        let attrs = item_attributes(key);
        let params = (attrs,).to_variant();
        let reply = self.call(
            conn,
            SECRET_SERVICE_PATH,
            IFACE_SERVICE,
            "SearchItems",
            Some(&params),
            Some(VariantTy::new("(aoao)").expect("valid dbus signature")),
        )?;
        let (unlocked, locked): (Vec<String>, Vec<String>) = reply
            .get()
            .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
        Ok((unlocked, locked))
    }

    fn unlock_paths(
        &self,
        conn: &DBusConnection,
        paths: &[String],
    ) -> Result<Vec<String>, (HostStatus, i32)> {
        let obj_paths: Vec<ObjectPath> = paths
            .iter()
            .filter_map(|p| ObjectPath::try_from(p.as_str()).ok())
            .collect();
        let params = (obj_paths,).to_variant();
        let reply = self.call(
            conn,
            SECRET_SERVICE_PATH,
            IFACE_SERVICE,
            "Unlock",
            Some(&params),
            Some(VariantTy::new("(aoo)").expect("valid dbus signature")),
        )?;
        let (unlocked, prompt): (Vec<String>, String) = reply
            .get()
            .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
        if unlocked.is_empty() && prompt != "/" {
            return Err((HostStatus::Denied, ERR_KEYRING_LOCKED));
        }
        Ok(unlocked)
    }

    fn default_collection(&self, conn: &DBusConnection) -> Result<String, (HostStatus, i32)> {
        let params = ("default",).to_variant();
        let reply = self.call(
            conn,
            SECRET_SERVICE_PATH,
            IFACE_SERVICE,
            "ReadAlias",
            Some(&params),
            Some(VariantTy::new("(o)").expect("valid dbus signature")),
        )?;
        let (path,): (String,) = reply
            .get()
            .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
        if path == "/" || path.is_empty() {
            return Err((HostStatus::Failed, ERR_KEYRING_UNAVAILABLE));
        }
        Ok(path)
    }

    fn is_collection_locked(
        &self,
        conn: &DBusConnection,
        collection_path: &str,
    ) -> Result<bool, (HostStatus, i32)> {
        let params = (IFACE_COLLECTION, "Locked").to_variant();
        let reply = self.call(
            conn,
            collection_path,
            IFACE_PROPS,
            "Get",
            Some(&params),
            Some(VariantTy::new("(v)").expect("valid dbus signature")),
        )?;
        let (val,): (Variant,) = reply
            .get()
            .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
        Ok(val.get::<bool>().unwrap_or(false))
    }

    fn get_item_secret(
        &self,
        conn: &DBusConnection,
        item_path: &str,
        session_path: &str,
    ) -> Result<Vec<u8>, (HostStatus, i32)> {
        let items = vec![
            ObjectPath::try_from(item_path)
                .map_err(|_| (HostStatus::Failed, ERR_KEYRING_FAILED))?,
        ];
        let sess = ObjectPath::try_from(session_path)
            .map_err(|_| (HostStatus::Failed, ERR_KEYRING_FAILED))?;
        let params = (items, sess).to_variant();
        let reply = self.call(
            conn,
            SECRET_SERVICE_PATH,
            IFACE_SERVICE,
            "GetSecrets",
            Some(&params),
            Some(VariantTy::new("(a{o(oayays)})").expect("valid dbus signature")),
        )?;
        let map = reply.child_value(0);
        if map.n_children() == 0 {
            return Err((HostStatus::NotFound, 0));
        }
        let entry = map.child_value(0);
        let secret_struct = entry.child_value(1);
        let value_var = secret_struct.child_value(2);
        let bytes = value_var
            .fixed_array::<u8>()
            .map(|s| s.to_vec())
            .map_err(|_| (HostStatus::Failed, ERR_KEYRING_FAILED))?;
        if bytes.len() > SECRET_VALUE_BYTES {
            return Err((HostStatus::TooLarge, 0));
        }
        Ok(bytes)
    }
}

impl HostServices for SecretServiceHost {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        if key.is_empty() || key.len() > SECRET_KEY_BYTES || !key.is_ascii() {
            return SecretReadResult::Failed(ERR_KEYRING_FAILED);
        }
        let conn = match self.connection() {
            Ok(c) => c,
            Err((_, code)) => {
                self.set_error(Some(describe_error(code)));
                return SecretReadResult::Failed(code);
            }
        };
        let session = match self.open_session(&conn) {
            Ok(s) => s,
            Err((status, code)) => {
                self.set_error(Some(describe_error(code)));
                return match status {
                    HostStatus::Denied => SecretReadResult::Denied(code),
                    _ => SecretReadResult::Failed(code),
                };
            }
        };
        let result = (|| {
            let (unlocked, locked) = self.search_items(&conn, key)?;
            let target = if let Some(first) = unlocked.first() {
                first.clone()
            } else if !locked.is_empty() {
                let now_unlocked = self.unlock_paths(&conn, &locked)?;
                now_unlocked
                    .into_iter()
                    .next()
                    .ok_or((HostStatus::Denied, ERR_KEYRING_LOCKED))?
            } else {
                return Err((HostStatus::NotFound, 0));
            };
            self.get_item_secret(&conn, &target, &session)
        })();
        self.close_session(&conn, &session);

        match result {
            Ok(bytes) => {
                self.set_error(None);
                SecretReadResult::Found(bytes)
            }
            Err((HostStatus::NotFound, _)) => SecretReadResult::NotFound,
            Err((HostStatus::Denied, code)) => {
                self.set_error(Some(describe_error(code)));
                SecretReadResult::Denied(code)
            }
            Err((HostStatus::TooLarge, code)) => SecretReadResult::TooLarge(code),
            Err((_, code)) => {
                self.set_error(Some(describe_error(code)));
                SecretReadResult::Failed(code)
            }
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        if key.is_empty() || key.len() > SECRET_KEY_BYTES || !key.is_ascii() {
            return Err((HostStatus::Failed, ERR_KEYRING_FAILED));
        }
        if value.len() > SECRET_VALUE_BYTES {
            return Err((HostStatus::TooLarge, 0));
        }
        let conn = self.connection().inspect_err(|&(_, code)| {
            self.set_error(Some(describe_error(code)));
        })?;
        let session = self.open_session(&conn).inspect_err(|&(_, code)| {
            self.set_error(Some(describe_error(code)));
        })?;
        let res = (|| {
            let collection = self.default_collection(&conn)?;
            if self.is_collection_locked(&conn, &collection)? {
                let unlocked = self.unlock_paths(&conn, std::slice::from_ref(&collection))?;
                if unlocked.is_empty() {
                    return Err((HostStatus::Denied, ERR_KEYRING_LOCKED));
                }
            }
            let props = VariantDict::new(None);
            let label = format!("Flash: {key}");
            props.insert("org.freedesktop.Secret.Item.Label", label.as_str());
            props.insert(
                "org.freedesktop.Secret.Item.Attributes",
                item_attributes(key),
            );
            let sess_path = ObjectPath::try_from(session.as_str())
                .map_err(|_| (HostStatus::Failed, ERR_KEYRING_FAILED))?;
            let empty_params: Vec<u8> = Vec::new();
            let secret_val = Variant::array_from_fixed_array(value);
            let secret_struct = Variant::tuple_from_iter([
                sess_path.to_variant(),
                Variant::array_from_fixed_array(&empty_params),
                secret_val,
                "application/octet-stream".to_variant(),
            ]);
            let params = Variant::tuple_from_iter([props.end(), secret_struct, true.to_variant()]);
            let reply = self.call(
                &conn,
                &collection,
                IFACE_COLLECTION,
                "CreateItem",
                Some(&params),
                Some(VariantTy::new("(oo)").expect("valid dbus signature")),
            )?;
            let (item, prompt): (String, String) = reply
                .get()
                .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
            if item == "/" && prompt != "/" {
                return Err((HostStatus::Denied, ERR_KEYRING_LOCKED));
            }
            if item == "/" {
                return Err((HostStatus::Failed, ERR_KEYRING_FAILED));
            }
            Ok(())
        })();
        self.close_session(&conn, &session);
        match res {
            Ok(()) => {
                self.set_error(None);
                Ok(())
            }
            Err((status, code)) => {
                self.set_error(Some(describe_error(code)));
                Err((status, code))
            }
        }
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        if key.is_empty() || key.len() > SECRET_KEY_BYTES || !key.is_ascii() {
            return Err((HostStatus::Failed, ERR_KEYRING_FAILED));
        }
        let conn = self.connection().inspect_err(|&(_, code)| {
            self.set_error(Some(describe_error(code)));
        })?;
        let (unlocked, locked) = self.search_items(&conn, key).inspect_err(|&(_, code)| {
            self.set_error(Some(describe_error(code)));
        })?;
        let mut to_delete = unlocked;
        if !locked.is_empty() {
            let now_unlocked = self
                .unlock_paths(&conn, &locked)
                .inspect_err(|&(_, code)| {
                    self.set_error(Some(describe_error(code)));
                })?;
            to_delete.extend(now_unlocked);
        }
        for path in to_delete {
            let reply = self.call(
                &conn,
                &path,
                IFACE_ITEM,
                "Delete",
                None,
                Some(VariantTy::new("(o)").expect("valid dbus signature")),
            )?;
            let (prompt,): (String,) = reply
                .get()
                .ok_or((HostStatus::Failed, ERR_KEYRING_FAILED))?;
            if prompt != "/" {
                self.set_error(Some(describe_error(ERR_KEYRING_LOCKED)));
                return Err((HostStatus::Denied, ERR_KEYRING_LOCKED));
            }
        }
        self.set_error(None);
        Ok(())
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        let mut lines = Vec::new();
        for (env_upper, env_lower, key) in [
            ("HTTPS_PROXY", "https_proxy", "https"),
            ("HTTP_PROXY", "http_proxy", "http"),
            ("NO_PROXY", "no_proxy", "no_proxy"),
        ] {
            let val = std::env::var(env_upper)
                .or_else(|_| std::env::var(env_lower))
                .ok();
            if let Some(v) = val
                && !v.trim().is_empty()
            {
                lines.push(format!("{key}={}", v.trim()));
            }
        }
        Ok(lines.join("\n"))
    }
}

fn item_attributes(key: &str) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(3);
    map.insert("application".to_owned(), APP_ID.to_owned());
    map.insert("xdg:schema".to_owned(), SCHEMA_NAME.to_owned());
    map.insert("key".to_owned(), key.to_owned());
    map
}

fn classify_dbus_error(err: &glib::Error) -> (HostStatus, i32) {
    let msg = err.message().to_ascii_lowercase();
    if msg.contains("serviceunknown")
        || msg.contains("name has no owner")
        || msg.contains("not provided by any .service")
    {
        (HostStatus::Failed, ERR_KEYRING_UNAVAILABLE)
    } else if msg.contains("islocked") || msg.contains("locked") || msg.contains("denied") {
        (HostStatus::Denied, ERR_KEYRING_LOCKED)
    } else {
        (HostStatus::Failed, ERR_KEYRING_FAILED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const SERVICE_XML: &str = r#"
<node>
  <interface name="org.freedesktop.Secret.Service">
    <method name="OpenSession">
      <arg type="s" direction="in"/>
      <arg type="v" direction="in"/>
      <arg type="v" direction="out"/>
      <arg type="o" direction="out"/>
    </method>
    <method name="ReadAlias">
      <arg type="s" direction="in"/>
      <arg type="o" direction="out"/>
    </method>
    <method name="SearchItems">
      <arg type="a{ss}" direction="in"/>
      <arg type="ao" direction="out"/>
      <arg type="ao" direction="out"/>
    </method>
    <method name="Unlock">
      <arg type="ao" direction="in"/>
      <arg type="ao" direction="out"/>
      <arg type="o" direction="out"/>
    </method>
    <method name="GetSecrets">
      <arg type="ao" direction="in"/>
      <arg type="o" direction="in"/>
      <arg type="a{o(oayays)}" direction="out"/>
    </method>
  </interface>
</node>"#;

    const COLLECTION_XML: &str = r#"
<node>
  <interface name="org.freedesktop.Secret.Collection">
    <property name="Locked" type="b" access="read"/>
    <method name="CreateItem">
      <arg type="a{sv}" direction="in"/>
      <arg type="(oayays)" direction="in"/>
      <arg type="b" direction="in"/>
      <arg type="o" direction="out"/>
      <arg type="o" direction="out"/>
    </method>
  </interface>
</node>"#;

    const ITEM_XML: &str = r#"
<node>
  <interface name="org.freedesktop.Secret.Item">
    <method name="Delete">
      <arg type="o" direction="out"/>
    </method>
  </interface>
</node>"#;

    const SESSION_XML: &str = r#"
<node>
  <interface name="org.freedesktop.Secret.Session">
    <method name="Close"/>
  </interface>
</node>"#;

    #[derive(Default)]
    struct FakeStore {
        locked: bool,
        next_id: u64,
        items: HashMap<String, (String, Vec<u8>)>,
    }

    /// Ends the main loop, and with it the thread, of a fake server.
    struct FakeServer(glib::MainLoop);

    impl Drop for FakeServer {
        fn drop(&mut self) {
            self.0.quit();
        }
    }

    /// The server needs a running main loop to answer, while the client under test blocks its own
    /// thread, so the server gets a thread and a context of its own.
    fn start_fake_server(locked: bool) -> (FakeServer, Arc<Mutex<FakeStore>>, DBusConnection) {
        let state = Arc::new(Mutex::new(FakeStore {
            locked,
            next_id: 1,
            items: HashMap::new(),
        }));
        let guid = gio::dbus_generate_guid();
        let dir = std::env::temp_dir().join(format!("flash-secret-test-{guid}"));
        std::fs::create_dir_all(&dir).expect("create socket directory");
        let addr = format!("unix:path={}/bus.sock", dir.display());

        let context = glib::MainContext::new();
        let main_loop = glib::MainLoop::new(Some(&context), false);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (thread_addr, thread_state, thread_loop) =
            (addr.clone(), state.clone(), main_loop.clone());
        std::thread::spawn(move || {
            context
                .with_thread_default(|| {
                    let server = gio::DBusServer::new_sync(
                        &thread_addr,
                        gio::DBusServerFlags::NONE,
                        &guid,
                        None,
                        gio::Cancellable::NONE,
                    )
                    .expect("start fake dbus server");
                    // The server does not hold its connections; one without an owner closes at once.
                    let open = std::cell::RefCell::new(Vec::new());
                    server.connect_new_connection(move |_, conn| {
                        register_fake_objects(conn, thread_state.clone());
                        open.borrow_mut().push(conn.clone());
                        true
                    });
                    server.start();
                    ready_tx.send(()).expect("test waits for the server");
                    thread_loop.run();
                    server.stop();
                })
                .expect("own the server context");
        });
        ready_rx.recv().expect("fake dbus server started");

        let client_conn = DBusConnection::for_address_sync(
            &addr,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT,
            None,
            gio::Cancellable::NONE,
        )
        .expect("connect to fake dbus server");
        (FakeServer(main_loop), state, client_conn)
    }

    fn register_fake_objects(conn: &DBusConnection, state: Arc<Mutex<FakeStore>>) {
        let svc_info = gio::DBusNodeInfo::for_xml(SERVICE_XML).unwrap();
        let svc_iface = svc_info.lookup_interface(IFACE_SERVICE).unwrap();
        let st_svc = state.clone();
        let _ = conn
            .register_object(SECRET_SERVICE_PATH, &svc_iface)
            .method_call(move |conn, _, _, _, method, params, inv| match method {
                "OpenSession" => {
                    let out = "".to_variant();
                    let path = ObjectPath::try_from("/org/freedesktop/secrets/session/s1").unwrap();
                    let reply = Variant::tuple_from_iter([out.to_variant(), path.to_variant()]);
                    inv.return_value(Some(&reply));
                    let sess_info = gio::DBusNodeInfo::for_xml(SESSION_XML).unwrap();
                    let sess_iface = sess_info.lookup_interface(IFACE_SESSION).unwrap();
                    let _ = conn
                        .register_object("/org/freedesktop/secrets/session/s1", &sess_iface)
                        .method_call(|_, _, _, _, _, _, inv| inv.return_value(None))
                        .build();
                }
                "ReadAlias" => {
                    let col = ObjectPath::try_from("/org/freedesktop/secrets/collection/default")
                        .unwrap();
                    inv.return_value(Some(&(col,).to_variant()));
                }
                "SearchItems" => {
                    let attrs: HashMap<String, String> = params.child_value(0).get().unwrap();
                    let key = attrs.get("key").cloned().unwrap_or_default();
                    let g = st_svc.lock().unwrap();
                    let mut unlocked = Vec::<ObjectPath>::new();
                    let mut locked = Vec::<ObjectPath>::new();
                    for (path, (k, _)) in &g.items {
                        if k == &key {
                            let op = ObjectPath::try_from(path.as_str()).unwrap();
                            if g.locked {
                                locked.push(op);
                            } else {
                                unlocked.push(op);
                            }
                        }
                    }
                    inv.return_value(Some(&(unlocked, locked).to_variant()));
                }
                "Unlock" => {
                    let g = st_svc.lock().unwrap();
                    if g.locked {
                        let empty = Vec::<ObjectPath>::new();
                        let prompt =
                            ObjectPath::try_from("/org/freedesktop/secrets/prompt/p1").unwrap();
                        inv.return_value(Some(&(empty, prompt).to_variant()));
                    } else {
                        let paths: Vec<ObjectPath> = params.child_value(0).get().unwrap();
                        let prompt = ObjectPath::try_from("/").unwrap();
                        inv.return_value(Some(&(paths, prompt).to_variant()));
                    }
                }
                "GetSecrets" => {
                    let items: Vec<String> = params.child_value(0).get().unwrap();
                    let sess = ObjectPath::try_from("/org/freedesktop/secrets/session/s1").unwrap();
                    let g = st_svc.lock().unwrap();
                    let mut entries = Vec::new();
                    for path in items {
                        if let Some((_, bytes)) = g.items.get(&path) {
                            let op = ObjectPath::try_from(path.as_str()).unwrap();
                            let empty_p: Vec<u8> = Vec::new();
                            let secret = Variant::tuple_from_iter([
                                sess.to_variant(),
                                Variant::array_from_fixed_array(&empty_p),
                                Variant::array_from_fixed_array(bytes),
                                "application/octet-stream".to_variant(),
                            ]);
                            entries.push(Variant::from_dict_entry(&op.to_variant(), &secret));
                        }
                    }
                    let dict = Variant::array_from_iter_with_type(
                        VariantTy::new("{o(oayays)}").unwrap(),
                        entries,
                    );
                    inv.return_value(Some(&Variant::tuple_from_iter([dict])));
                }
                _ => inv.return_error(gio::DBusError::UnknownMethod, "unknown"),
            })
            .build();

        let col_info = gio::DBusNodeInfo::for_xml(COLLECTION_XML).unwrap();
        let col_iface = col_info.lookup_interface(IFACE_COLLECTION).unwrap();
        let st_col = state.clone();
        let st_prop = state.clone();
        let _ = conn
            .register_object("/org/freedesktop/secrets/collection/default", &col_iface)
            .method_call(move |conn, _, _, _, method, params, inv| {
                if method == "CreateItem" {
                    let props_var = params.child_value(0);
                    let dict = VariantDict::new(Some(&props_var));
                    let attrs: HashMap<String, String> = dict
                        .lookup_value(
                            "org.freedesktop.Secret.Item.Attributes",
                            Some(VariantTy::new("a{ss}").unwrap()),
                        )
                        .and_then(|v| v.get())
                        .unwrap_or_default();
                    let key = attrs.get("key").cloned().unwrap_or_default();
                    let secret = params.child_value(1);
                    let val_bytes = secret.child_value(2).fixed_array::<u8>().unwrap().to_vec();
                    let mut g = st_col.lock().unwrap();
                    let id = g.next_id;
                    g.next_id += 1;
                    g.items.retain(|_, (k, _)| k != &key);
                    let path = format!("/org/freedesktop/secrets/item/i{id}");
                    g.items.insert(path.clone(), (key, val_bytes));
                    drop(g);

                    let item_info = gio::DBusNodeInfo::for_xml(ITEM_XML).unwrap();
                    let item_iface = item_info.lookup_interface(IFACE_ITEM).unwrap();
                    let st_del = st_col.clone();
                    let del_path = path.clone();
                    let _ = conn
                        .register_object(&path, &item_iface)
                        .method_call(move |_, _, _, _, m, _, inv| {
                            if m == "Delete" {
                                st_del.lock().unwrap().items.remove(&del_path);
                                let prompt = ObjectPath::try_from("/").unwrap();
                                inv.return_value(Some(&(prompt,).to_variant()));
                            }
                        })
                        .build();

                    let op = ObjectPath::try_from(path.as_str()).unwrap();
                    let prompt = ObjectPath::try_from("/").unwrap();
                    inv.return_value(Some(&(op, prompt).to_variant()));
                }
            })
            .property(move |_, _, _, _, prop| {
                if prop == "Locked" {
                    st_prop.lock().unwrap().locked.to_variant()
                } else {
                    false.to_variant()
                }
            })
            .build();
    }

    #[test]
    fn roundtrips_and_deletes_via_fake_dbus_service() {
        let (_server, _store, conn) = start_fake_server(false);
        let host = SecretServiceHost::with_connection(conn);
        assert_eq!(
            host.secret_read("calendar-caldav 1"),
            SecretReadResult::NotFound
        );
        assert_eq!(
            host.secret_write("calendar-caldav 1", b"s3cr3t-value"),
            Ok(())
        );
        assert_eq!(
            host.secret_read("calendar-caldav 1"),
            SecretReadResult::Found(b"s3cr3t-value".to_vec())
        );
        // Replace existing item.
        assert_eq!(host.secret_write("calendar-caldav 1", b"updated"), Ok(()));
        assert_eq!(
            host.secret_read("calendar-caldav 1"),
            SecretReadResult::Found(b"updated".to_vec())
        );
        assert_eq!(host.secret_delete("calendar-caldav 1"), Ok(()));
        assert_eq!(
            host.secret_read("calendar-caldav 1"),
            SecretReadResult::NotFound
        );
        // Deleting missing key succeeds.
        assert_eq!(host.secret_delete("calendar-caldav 1"), Ok(()));
    }

    #[test]
    fn reports_locked_keyring_cleanly() {
        let (_server, store, conn) = start_fake_server(true);
        store.lock().unwrap().items.insert(
            "/org/freedesktop/secrets/item/i0".to_owned(),
            ("calendar-caldav 9".to_owned(), b"hidden".to_vec()),
        );
        let host = SecretServiceHost::with_connection(conn);
        assert_eq!(
            host.secret_read("calendar-caldav 9"),
            SecretReadResult::Denied(ERR_KEYRING_LOCKED)
        );
        assert_eq!(
            host.secret_write("calendar-caldav 9", b"new"),
            Err((HostStatus::Denied, ERR_KEYRING_LOCKED))
        );
        assert!(host.last_error().unwrap().contains("locked"));
    }
}
