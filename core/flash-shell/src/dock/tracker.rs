//! The open app windows, read straight from Windows: which top-level windows count as apps (the
//! taskbar's rule, see [`model::eligible`]), their app id (the window's own, else its package's),
//! their program and a display name. `WinEvent` hooks turn window changes into queued events so
//! the dock rescans only when something changed. Titles are never read here; nothing is logged.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY, RECT};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToStringAlloc,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreForWindow, SHGetPropertyStoreFromParsingName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EnumWindows, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor,
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PWSTR};

use super::model::{self, AppWindow, WindowFacts};
use super::system;
use crate::ui::{self, Event};

/// `System.AppUserModel.ID`.
const PKEY_APP_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9f4c_2855_9f79_4b39_a8d0_e1d4_2de1_d5f3),
    pid: 5,
};
/// `System.FileDescription`.
const PKEY_FILE_DESCRIPTION: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_values(
        0x0cef_7d53,
        0xfa64,
        0x11d1,
        [0xa2, 0x03, 0x00, 0x00, 0xf8, 0x1f, 0xed, 0xee],
    ),
    pid: 3,
};
/// `System.Software.ProductName`.
const PKEY_PRODUCT_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_values(
        0x0cef_7d53,
        0xfa64,
        0x11d1,
        [0xa2, 0x03, 0x00, 0x00, 0xf8, 0x1f, 0xed, 0xee],
    ),
    pid: 7,
};

/// What changed, as the dock cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Windows came, went, or changed state: rescan the list.
    Windows,
    /// The foreground window changed.
    Foreground,
    /// A top-level window moved (auto-hide overlap, fullscreen).
    Moved,
    /// A window (this handle) flashed for attention.
    Attention(isize),
}

thread_local! {
    // Every tracker on the UI thread shares one set of hooks: the dock and the top bar each hold
    // a tracker, and two sets would deliver every window event (each window move) twice.
    static HOOK_USERS: Cell<usize> = const { Cell::new(0) };
    static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
    // Moves are heard only from the foreground window's process: a window being dragged is the
    // one in front, and every other process's moves (and carets) stay out of our queue.
    static MOVES: Cell<Option<(HWINEVENTHOOK, u32)>> = const { Cell::new(None) };
    // The app windows of the last scan. A destroy event arrives after the window is gone, when
    // it can no longer be asked whether it was top-level, so it is matched against these.
    static KNOWN: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// Points the move hook at the foreground window's process (call after each foreground change
/// and once when the first tracker starts).
pub fn follow_foreground() {
    if HOOK_USERS.with(Cell::get) == 0 {
        return;
    }
    let mut pid = 0u32;
    // SAFETY: plain queries; a null foreground window leaves `pid` at 0.
    unsafe {
        let _ = GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut pid));
    }
    if pid == 0 || MOVES.with(Cell::get).is_some_and(|(_, p)| p == pid) {
        return;
    }
    drop_moves();
    // SAFETY: an out-of-context hook with a 'static callback, removed by `drop_moves`.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_event),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if !hook.is_invalid() {
        MOVES.with(|m| m.set(Some((hook, pid))));
    }
}

fn drop_moves() {
    if let Some((hook, _)) = MOVES.with(Cell::take) {
        // SAFETY: the hook was installed on this thread by `follow_foreground` and is removed once.
        let _ = unsafe { UnhookWinEvent(hook) };
    }
}

/// The window tracker of the UI thread.
pub struct Tracker {
    own_pid: u32,
    names: HashMap<String, String>,
}

impl Tracker {
    /// Installs the hooks if no tracker on this thread has (out of context: callbacks run on
    /// this thread's message loop).
    #[must_use]
    pub fn new() -> Self {
        if HOOK_USERS.with(|users| users.replace(users.get() + 1)) == 0 {
            HOOKS.with(|h| *h.borrow_mut() = install_hooks());
            follow_foreground();
        }
        Self {
            own_pid: std::process::id(),
            names: HashMap::new(),
        }
    }

    /// The app windows in Z order and the foreground window.
    pub fn scan(&mut self) -> (Vec<AppWindow>, isize) {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: the callback only runs during this call and writes through the pointer.
        let _ = unsafe { EnumWindows(Some(gather), LPARAM((&raw mut handles) as isize)) };
        let mut out = Vec::new();
        for hwnd in handles {
            if let Some(w) = self.read(hwnd) {
                out.push(w);
            }
        }
        KNOWN.with(|k| {
            if let Ok(mut k) = k.try_borrow_mut() {
                k.clear();
                k.extend(out.iter().map(|w: &AppWindow| w.handle));
            }
        });
        // SAFETY: plain query.
        let fg = unsafe { GetForegroundWindow() };
        (out, fg.0 as isize)
    }

    /// The app window `handle` belongs to, if it is one the dock would show (never Flash's own
    /// helper windows).
    pub fn window(&mut self, handle: isize) -> Option<AppWindow> {
        self.read(HWND(handle as *mut _))
    }

    fn read(&mut self, hwnd: HWND) -> Option<AppWindow> {
        let mut pid = 0u32;
        // SAFETY: plain queries on a window handle that may be stale (they then fail).
        let facts = unsafe {
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE).cast_unsigned();
            let has = |flag: u32| ex & flag as usize != 0;
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &raw mut r);
            WindowFacts {
                visible: IsWindowVisible(hwnd).as_bool(),
                cloaked: system::cloaked(hwnd),
                owned: GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()),
                tool: has(WS_EX_TOOLWINDOW.0),
                app_window: has(WS_EX_APPWINDOW.0),
                no_activate: has(WS_EX_NOACTIVATE.0),
                titled: GetWindowTextLengthW(hwnd) > 0,
                empty: r.right <= r.left || r.bottom <= r.top,
                own: pid == self.own_pid,
                shell: system::is_shell(hwnd),
            }
        };
        if !model::eligible(facts) {
            return None;
        }
        let exe = exe_of(pid);
        let app_id = window_app_id(hwnd).or_else(|| package_app_id(pid));
        let name = self.name(app_id.as_deref(), exe.as_deref());
        Some(AppWindow {
            handle: hwnd.0 as isize,
            app_id,
            exe,
            name,
            // SAFETY: plain query.
            minimized: unsafe { IsIconic(hwnd) }.as_bool(),
        })
    }

    fn name(&mut self, app_id: Option<&str>, exe: Option<&str>) -> String {
        let key = app_id.or(exe).unwrap_or_default().to_owned();
        if let Some(n) = self.names.get(&key) {
            return n.clone();
        }
        let found = app_id
            .and_then(|id| display_name(&format!("shell:AppsFolder\\{id}")))
            .or_else(|| exe.and_then(|e| file_text(e, &PKEY_FILE_DESCRIPTION)))
            .or_else(|| exe.and_then(|e| file_text(e, &PKEY_PRODUCT_NAME)))
            .or_else(|| exe.map(model::program_name))
            .unwrap_or_else(|| "App".to_owned());
        self.names.insert(key, found.clone());
        found
    }
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        let last = HOOK_USERS.with(|users| {
            let n = users.get().saturating_sub(1);
            users.set(n);
            n == 0
        });
        if last {
            drop_moves();
            for hook in HOOKS.with(|h| std::mem::take(&mut *h.borrow_mut())) {
                // SAFETY: each hook was installed once by the first tracker; the last removes it.
                let _ = unsafe { UnhookWinEvent(hook) };
            }
        }
    }
}

fn install_hooks() -> Vec<HWINEVENTHOOK> {
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    ranges
        .iter()
        .filter_map(|&(min, max)| {
            // SAFETY: an out-of-context hook with a 'static callback; removed by the last
            // tracker's Drop.
            let hook = unsafe {
                SetWinEventHook(
                    min,
                    max,
                    None,
                    Some(on_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            (!hook.is_invalid()).then_some(hook)
        })
        .collect()
}

extern "system" fn gather(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the Vec passed to EnumWindows, alive for the call.
    let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
    list.push(hwnd);
    BOOL(1)
}

extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    if event == EVENT_OBJECT_DESTROY {
        let known = KNOWN.with(|k| k.try_borrow().is_ok_and(|k| k.contains(&(hwnd.0 as isize))));
        if known {
            ui::push(Event::Shell(Change::Windows));
        }
        return;
    }
    // Only top-level windows matter to the dock.
    // SAFETY: plain query; a stale handle returns null.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return;
    }
    let change = match event {
        EVENT_SYSTEM_FOREGROUND => Change::Foreground,
        EVENT_OBJECT_LOCATIONCHANGE => Change::Moved,
        _ => Change::Windows,
    };
    ui::push(Event::Shell(change));
}

fn exe_of(pid: u32) -> Option<String> {
    // SAFETY: the process handle is closed below; the buffer outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = u32::try_from(buf.len()).unwrap_or(1024);
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        );
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn package_app_id(pid: u32) -> Option<String> {
    // SAFETY: the process handle is closed below; the buffer outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = u32::try_from(buf.len()).unwrap_or(512);
        let status =
            GetApplicationUserModelId(process, &raw mut len, Some(PWSTR(buf.as_mut_ptr())));
        let _ = CloseHandle(process);
        if status.0 != 0 || len == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]);
        (!text.is_empty()).then_some(text)
    }
}

fn window_app_id(hwnd: HWND) -> Option<String> {
    // SAFETY: the property store is owned here.
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd) }.ok()?;
    read_string(&store, &PKEY_APP_ID)
}

fn file_text(exe: &str, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the property store is owned here.
    let store: IPropertyStore =
        unsafe { SHGetPropertyStoreFromParsingName(&HSTRING::from(exe), None, GPS_DEFAULT) }
            .ok()?;
    read_string(&store, key)
}

fn display_name(parsing: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
    // SAFETY: the item is owned here; the returned string is freed with CoTaskMemFree.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        text.filter(|t| !t.is_empty())
    }
}

fn read_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the variant is cleared and the string freed before returning.
    unsafe {
        let mut value: PROPVARIANT = store.GetValue(key).ok()?;
        let text = PropVariantToStringAlloc(&raw const value).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let _ = PropVariantClear(&raw mut value);
        text.filter(|t| !t.trim().is_empty())
    }
}
