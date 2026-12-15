//! Wi-Fi and Bluetooth switches in the network card, through `Windows.Devices.Radios.Radio`.
//!
//! The radios are listed with `Radio.GetRadiosAsync`, access is asked once with
//! `Radio.RequestAccessAsync`, and a switch calls `SetStateAsync`. When access is not allowed,
//! a set is refused, or a radio is disabled by hardware or airplane mode, its row is read-only.
//! Every call blocks on its async operation, so they all run on the chips worker, never on the
//! UI thread.
//!
//! The rows and their ids are pure and tested on every OS.

/// A radio the card can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Wi-Fi.
    Wifi,
    /// Bluetooth.
    Bluetooth,
}

impl Kind {
    /// Both, in card order.
    pub const ALL: [Self; 2] = [Self::Wifi, Self::Bluetooth];

    /// The row label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Wifi => "Wi-Fi",
            Self::Bluetooth => "Bluetooth",
        }
    }

    /// The id its switch reports.
    #[must_use]
    pub fn toggle_id(self) -> u32 {
        match self {
            Self::Wifi => WIFI,
            Self::Bluetooth => BLUETOOTH,
        }
    }

    /// The radio whose switch reports `id`.
    #[must_use]
    pub fn of_toggle(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.toggle_id() == id)
    }
}

/// The Wi-Fi switch's id in the network card.
pub const WIFI: u32 = 20;
/// The Bluetooth switch's id in the network card.
pub const BLUETOOTH: u32 = 21;

/// One radio now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radio {
    /// Which radio.
    pub kind: Kind,
    /// Whether it is on.
    pub on: bool,
    /// Whether Flash may switch it (access allowed and not disabled by hardware or policy).
    pub can_set: bool,
}

/// The radios found, Wi-Fi then Bluetooth; `None` where the machine has none.
pub type Radios = [Option<Radio>; 2];

/// One line of the network card for a radio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A switch with its id, label and state.
    Switch(u32, &'static str, bool),
    /// A read-only label and state.
    Fixed(&'static str, &'static str),
}

/// The card lines for `radios`: a switch per radio Flash may set, a plain line otherwise.
#[must_use]
pub fn lines(radios: &Radios) -> Vec<Line> {
    radios
        .iter()
        .flatten()
        .map(|r| {
            if r.can_set {
                Line::Switch(r.kind.toggle_id(), r.kind.label(), r.on)
            } else {
                Line::Fixed(r.kind.label(), if r.on { "On" } else { "Off" })
            }
        })
        .collect()
}

/// The radio and the state a click on `id` asks for, given what the card shows.
#[must_use]
pub fn flip(radios: &Radios, id: u32) -> Option<(Kind, bool)> {
    let kind = Kind::of_toggle(id)?;
    let now = radios.iter().flatten().find(|r| r.kind == kind)?;
    now.can_set.then_some((kind, !now.on))
}

#[cfg(windows)]
pub use os::{Access, read, set};

#[cfg(windows)]
mod os {
    use windows::Devices::Radios::{Radio as WinRadio, RadioAccessStatus, RadioKind, RadioState};

    use super::{Kind, Radio, Radios};

    /// Whether access was asked for and what came back; asked once per helper run.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct Access(Option<bool>);

    impl Access {
        fn allowed(&mut self) -> bool {
            if let Some(a) = self.0 {
                return a;
            }
            let a = WinRadio::RequestAccessAsync()
                .and_then(|op| op.join())
                .is_ok_and(|s| s == RadioAccessStatus::Allowed);
            self.0 = Some(a);
            a
        }
    }

    fn kind(r: &WinRadio) -> Option<Kind> {
        match r.Kind().ok()? {
            RadioKind::WiFi => Some(Kind::Wifi),
            RadioKind::Bluetooth => Some(Kind::Bluetooth),
            _ => None,
        }
    }

    fn list() -> Vec<WinRadio> {
        WinRadio::GetRadiosAsync()
            .and_then(|op| op.join())
            .map_or_else(|_| Vec::new(), |v| v.into_iter().collect())
    }

    /// Reads both radios.
    pub fn read(access: &mut Access) -> Radios {
        let allowed = access.allowed();
        let mut out: Radios = [None, None];
        for r in list() {
            let Some(k) = kind(&r) else {
                continue;
            };
            let state = r.State().unwrap_or(RadioState::Unknown);
            let slot = usize::from(k == Kind::Bluetooth);
            if out.get(slot).is_some_and(Option::is_none)
                && let Some(s) = out.get_mut(slot)
            {
                *s = Some(Radio {
                    kind: k,
                    on: state == RadioState::On,
                    can_set: allowed && matches!(state, RadioState::On | RadioState::Off),
                });
            }
        }
        out
    }

    /// Switches `which` on or off, then reads both radios again.
    pub fn set(access: &mut Access, which: Kind, on: bool) -> Radios {
        if access.allowed()
            && let Some(r) = list().into_iter().find(|r| kind(r) == Some(which))
        {
            let target = if on { RadioState::On } else { RadioState::Off };
            let status = r.SetStateAsync(target).and_then(|op| op.join());
            // A refused set (no capability, policy) turns the rows read-only instead of letting
            // the switch bounce back on every click.
            if !status.is_ok_and(|s| s == RadioAccessStatus::Allowed) {
                access.0 = Some(false);
            }
        }
        read(access)
    }
}

#[cfg(test)]
#[path = "radios_tests.rs"]
mod tests;
