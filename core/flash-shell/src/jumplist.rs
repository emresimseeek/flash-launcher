//! Reads apps' jump lists (the Frequent and Recent categories) off the UI thread through the
//! documented `IApplicationDocumentLists` interface, keyed by an explicit app id (AUMID). The
//! interface yields `IShellItem`s and `IShellLink`s; each becomes a display name and something
//! `ShellExecuteEx` can open. Results go back to the UI thread through the [`Courier`]; names and
//! targets are shown in the dock menu only and never logged.
//!
//! Custom task categories are not readable through any documented interface, so only Frequent
//! and Recent are shown.

use std::sync::mpsc::{self, Sender};
use std::thread;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{
    ADLT_FREQUENT, ADLT_RECENT, APPDOCLISTTYPE, ApplicationDocumentLists,
    IApplicationDocumentLists, IShellItem, IShellLinkW, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SLGP_RAWPATH,
};
use windows::core::{HSTRING, PWSTR};

use crate::dock::jump;
use crate::ui::{Courier, Delivery};

/// How many entries each category is asked for (the menu shows fewer after merging).
const ASK: u32 = 12;

/// The jump list worker; dropping it ends the thread.
pub struct Jumper {
    tx: Sender<String>,
}

impl Jumper {
    /// Starts the worker thread.
    #[must_use]
    pub fn spawn(courier: Courier) -> Option<Self> {
        let (tx, rx) = mpsc::channel::<String>();
        thread::Builder::new()
            .name("flash-shell-jumplist".to_owned())
            .spawn(move || {
                // SAFETY: initializing COM once for this worker thread, released at its end.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                while let Ok(app) = rx.recv() {
                    let entries = read(&app);
                    courier.deliver(Delivery::Jump(app, entries));
                }
                if com {
                    // SAFETY: balances the successful CoInitializeEx above on the same thread.
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;
        Some(Self { tx })
    }

    /// Asks for a fresh read of `app`'s lists.
    pub fn request(&self, app: &str) {
        let _ = self.tx.send(app.to_owned());
    }
}

/// The merged Frequent and Recent entries of `app`; empty when the app has none or the shell
/// refuses.
#[must_use]
pub fn read(app: &str) -> Vec<jump::Entry> {
    // SAFETY: creating the system's in-process document list object on this COM thread.
    let Ok(lists) = (unsafe {
        CoCreateInstance::<_, IApplicationDocumentLists>(
            &ApplicationDocumentLists,
            None,
            CLSCTX_INPROC_SERVER,
        )
    }) else {
        return Vec::new();
    };
    // SAFETY: the app id string outlives the call.
    if unsafe { lists.SetAppID(&HSTRING::from(app)) }.is_err() {
        return Vec::new();
    }
    let frequent = category(&lists, ADLT_FREQUENT);
    let recent = category(&lists, ADLT_RECENT);
    jump::merge(&frequent, &recent, jump::PER_GROUP)
}

fn category(lists: &IApplicationDocumentLists, kind: APPDOCLISTTYPE) -> Vec<(String, String)> {
    // SAFETY: asking a live object for a collection of shell items and links.
    let Ok(array) = (unsafe { lists.GetList::<IObjectArray>(kind, ASK) }) else {
        return Vec::new();
    };
    // SAFETY: reading the count of a live collection.
    let count = unsafe { array.GetCount() }.unwrap_or(0).min(ASK);
    let mut out = Vec::new();
    for i in 0..count {
        // SAFETY: indexes below the count; each element is an IShellItem or an IShellLink.
        let entry = unsafe {
            if let Ok(item) = array.GetAt::<IShellItem>(i) {
                from_item(&item)
            } else if let Ok(link) = array.GetAt::<IShellLinkW>(i) {
                from_link(&link)
            } else {
                None
            }
        };
        if let Some(e) = entry {
            out.push(e);
        }
    }
    out
}

fn name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the shell allocates the string; it is copied and then freed with CoTaskMemFree.
    unsafe {
        let p: PWSTR = item.GetDisplayName(kind).ok()?;
        let text = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast_const().cast()));
        text.filter(|t| !t.is_empty())
    }
}

fn from_item(item: &IShellItem) -> Option<(String, String)> {
    let label = name(item, SIGDN_NORMALDISPLAY)?;
    let target =
        name(item, SIGDN_FILESYSPATH).or_else(|| name(item, SIGDN_DESKTOPABSOLUTEPARSING))?;
    Some((label, target))
}

fn from_link(link: &IShellLinkW) -> Option<(String, String)> {
    let mut path = [0u16; 1024];
    let mut desc = [0u16; 512];
    // SAFETY: both buffers are writable and their lengths are passed; the API terminates them.
    unsafe {
        link.GetPath(
            &mut path,
            std::ptr::null_mut(),
            SLGP_RAWPATH.0.cast_unsigned(),
        )
        .ok()?;
        let _ = link.GetDescription(&mut desc);
    }
    let text = |b: &[u16]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(&b[..end])
    };
    let target = text(&path);
    if target.is_empty() {
        return None;
    }
    let label = Some(text(&desc))
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| crate::dock::model::folder_name(&target));
    Some((label, target))
}
