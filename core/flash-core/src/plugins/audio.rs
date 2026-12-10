//! Audio output and input devices, held in RAM only while one of the audio scopes is open.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of_actions};

/// Most audio device records accepted in one feed.
pub const MAX_AUDIO_DEVICES: usize = 128;
/// Direction bit: device supports audio output.
pub const AUDIO_DIRECTION_OUTPUT: u32 = 1;
/// Direction bit: device supports audio input.
pub const AUDIO_DIRECTION_INPUT: u32 = 2;
/// All known audio direction bits.
pub const AUDIO_DIRECTION_MASK: u32 = AUDIO_DIRECTION_OUTPUT | AUDIO_DIRECTION_INPUT;
/// Device flag: this device is the current default output.
pub const AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT: u32 = 1;
/// Device flag: this device is the current default input.
pub const AUDIO_DEVICE_FLAG_DEFAULT_INPUT: u32 = 2;

const USE_FOR_OUTPUT: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Use for Output",
    "Use for Output",
)];
const USE_FOR_INPUT: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Use for Input",
    "Use for Input",
)];

/// How an audio device connects to the machine. Append-only; unknown values map to `Unknown`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioTransport {
    /// Transport not reported or newer than this build.
    Unknown = 0,
    /// Built-in speakers, headphone jack, or built-in microphone.
    BuiltIn = 1,
    /// USB audio interface or headset.
    Usb = 2,
    /// Bluetooth classic or LE audio.
    Bluetooth = 3,
    /// `AirPlay` receiver.
    AirPlay = 4,
    /// HDMI or `DisplayPort` audio.
    Display = 5,
    /// Virtual audio driver.
    Virtual = 6,
    /// `CoreAudio` aggregate or multi-output device.
    Aggregate = 7,
    /// Any other hardware transport (PCI, Thunderbolt, `FireWire`, AVB, etc.).
    Other = 8,
}

impl AudioTransport {
    /// Decodes an ABI transport value; unknown numbers become [`AudioTransport::Unknown`].
    #[must_use]
    pub const fn from_u32(value: u32) -> AudioTransport {
        match value {
            1 => AudioTransport::BuiltIn,
            2 => AudioTransport::Usb,
            3 => AudioTransport::Bluetooth,
            4 => AudioTransport::AirPlay,
            5 => AudioTransport::Display,
            6 => AudioTransport::Virtual,
            7 => AudioTransport::Aggregate,
            8 => AudioTransport::Other,
            _ => AudioTransport::Unknown,
        }
    }

    /// Subtitle word shown under the device name; empty for `Other` and `Unknown`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            AudioTransport::BuiltIn => "Built-in",
            AudioTransport::Usb => "USB",
            AudioTransport::Bluetooth => "Bluetooth",
            AudioTransport::AirPlay => "AirPlay",
            AudioTransport::Display => "Display",
            AudioTransport::Virtual => "Virtual",
            AudioTransport::Aggregate => "Aggregate",
            AudioTransport::Other | AudioTransport::Unknown => "",
        }
    }

    /// Icon key mapped by both apps to a symbol.
    #[must_use]
    pub const fn icon_key(self) -> &'static str {
        match self {
            AudioTransport::BuiltIn => "audio.built_in",
            AudioTransport::Usb => "audio.usb",
            AudioTransport::Bluetooth => "audio.bluetooth",
            AudioTransport::AirPlay => "audio.airplay",
            AudioTransport::Display => "audio.display",
            AudioTransport::Virtual => "audio.virtual",
            AudioTransport::Aggregate => "audio.aggregate",
            AudioTransport::Other => "audio.other",
            AudioTransport::Unknown => "audio.unknown",
        }
    }
}

/// One audio device fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceRecord {
    /// Persistent device identifier; unique across the feed.
    pub uid: String,
    /// Human-readable device name.
    pub name: String,
    /// Bitmask of [`AUDIO_DIRECTION_OUTPUT`] and [`AUDIO_DIRECTION_INPUT`].
    pub directions: u32,
    /// Transport connection kind.
    pub transport: AudioTransport,
    /// Bitmask of [`AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT`] and [`AUDIO_DEVICE_FLAG_DEFAULT_INPUT`].
    pub flags: u32,
}

#[derive(Debug)]
struct DeviceEntry {
    stable_id: String,
    uid: String,
    name: String,
    subtitle: &'static str,
    accessory: &'static str,
    icon_key: &'static str,
    arg: String,
}

#[derive(Debug, Default)]
struct DirectionView {
    entries: Vec<DeviceEntry>,
    keys: KeySet,
    by_id: HashMap<Box<str>, u32>,
}

impl DirectionView {
    fn build(records: &[AudioDeviceRecord], is_output: bool) -> DirectionView {
        let dir_bit = if is_output {
            AUDIO_DIRECTION_OUTPUT
        } else {
            AUDIO_DIRECTION_INPUT
        };
        let default_bit = if is_output {
            AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT
        } else {
            AUDIO_DEVICE_FLAG_DEFAULT_INPUT
        };
        let prefix = if is_output { "output" } else { "input" };

        let mut filtered: Vec<&AudioDeviceRecord> = records
            .iter()
            .filter(|r| r.directions & dir_bit != 0)
            .collect();
        // Browse order: current default device first, then by name.
        filtered.sort_by(|a, b| {
            let a_cur = a.flags & default_bit != 0;
            let b_cur = b.flags & default_bit != 0;
            b_cur
                .cmp(&a_cur)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.uid.cmp(&b.uid))
        });

        let mut builder = KeySet::builder();
        let mut entries = Vec::with_capacity(filtered.len());
        let mut by_id = HashMap::with_capacity(filtered.len());
        for (slot, rec) in (0_u32..).zip(filtered) {
            let subtitle = rec.transport.label();
            let alts: [&str; 1] = [subtitle];
            if subtitle.is_empty() {
                builder.push_item(&rec.name, &[]);
            } else {
                builder.push_item(&rec.name, &alts);
            }
            let stable_id = format!("{prefix}.{}", rec.uid);
            let arg = format!("{prefix}\n{}", rec.uid);
            let accessory = if rec.flags & default_bit != 0 {
                "Current"
            } else {
                ""
            };
            by_id.insert(stable_id.clone().into_boxed_str(), slot);
            entries.push(DeviceEntry {
                stable_id,
                uid: rec.uid.clone(),
                name: rec.name.clone(),
                subtitle,
                accessory,
                icon_key: rec.transport.icon_key(),
                arg,
            });
        }
        DirectionView {
            entries,
            keys: builder.build(),
            by_id,
        }
    }
}

impl PluginView for DirectionView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::AUDIO_DEVICES,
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
        search_keys(&self.keys, PluginId::AUDIO_DEVICES, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::AudioDevice,
            title: &entry.name,
            subtitle: entry.subtitle,
            icon_key: entry.icon_key,
            accessory: entry.accessory,
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &entry.arg,
        })
    }
}

#[derive(Debug, Default)]
struct AudioViews {
    output: Arc<DirectionView>,
    input: Arc<DirectionView>,
}

/// Validates an audio device feed before replacing the active views.
pub fn validate_audio_devices(records: &[AudioDeviceRecord]) -> Result<(), Error> {
    if records.len() > MAX_AUDIO_DEVICES {
        return Err(Error::InvalidArgument {
            what: "too many audio devices",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    let mut default_outputs = 0_u32;
    let mut default_inputs = 0_u32;
    for rec in records {
        if rec.uid.is_empty() || rec.uid.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "audio device uid empty or too long",
            });
        }
        if rec.name.is_empty() || rec.name.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "audio device name empty or too long",
            });
        }
        if rec.directions == 0 || (rec.directions & !AUDIO_DIRECTION_MASK) != 0 {
            return Err(Error::InvalidArgument {
                what: "audio device directions invalid",
            });
        }
        if !seen.insert(rec.uid.as_str()) {
            return Err(Error::InvalidArgument {
                what: "duplicate audio device uid",
            });
        }
        if rec.flags & AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT != 0 {
            default_outputs += 1;
        }
        if rec.flags & AUDIO_DEVICE_FLAG_DEFAULT_INPUT != 0 {
            default_inputs += 1;
        }
    }
    if default_outputs > 1 || default_inputs > 1 {
        return Err(Error::InvalidArgument {
            what: "more than one default audio device",
        });
    }
    Ok(())
}

/// Audio devices plugin answering in [`Scope::AudioOutput`] and [`Scope::AudioInput`].
pub struct AudioDevicesPlugin {
    current: ArcSwap<AudioViews>,
    write: Mutex<()>,
}

impl Default for AudioDevicesPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioDevicesPlugin {
    /// Creates an empty audio devices plugin.
    #[must_use]
    pub fn new() -> AudioDevicesPlugin {
        AudioDevicesPlugin {
            current: ArcSwap::from_pointee(AudioViews::default()),
            write: Mutex::new(()),
        }
    }

    /// Replaces the current device list; an empty slice clears it.
    pub fn set(&self, records: &[AudioDeviceRecord]) -> Result<(), Error> {
        validate_audio_devices(records)?;
        let _guard = crate::sync::lock(&self.write);
        let views = if records.is_empty() {
            AudioViews::default()
        } else {
            AudioViews {
                output: Arc::new(DirectionView::build(records, true)),
                input: Arc::new(DirectionView::build(records, false)),
            }
        };
        self.current.store(Arc::new(views));
        Ok(())
    }
}

impl Plugin for AudioDevicesPlugin {
    fn id(&self) -> u16 {
        PluginId::AUDIO_DEVICES
    }

    fn name(&self) -> &'static str {
        "audio"
    }

    fn scope(&self) -> Scope {
        Scope::AudioOutput
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::AudioOutput | Scope::AudioInput)
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.current.load().output) as Arc<dyn PluginView>
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        let views = self.current.load();
        match scope {
            Scope::AudioInput => Arc::clone(&views.input) as Arc<dyn PluginView>,
            _ => Arc::clone(&views.output) as Arc<dyn PluginView>,
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick != Pick::Primary {
            return Err(Error::InvalidArgument {
                what: "unsupported pick for audio device row",
            });
        }
        let views = self.current.load();
        let entry = if let Some(&slot) = views.output.by_id.get(stable_id) {
            views.output.entries.get(slot as usize)
        } else if let Some(&slot) = views.input.by_id.get(stable_id) {
            views.input.entries.get(slot as usize)
        } else {
            None
        };
        let Some(entry) = entry else {
            return Err(Error::NotFound {
                what: "that audio device is no longer in the list",
            });
        };
        debug_assert_ne!(entry.uid, "");
        Ok(Action::SetAudioDevice(entry.arg.clone()))
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list = if stable_id.starts_with("input.") {
            &USE_FOR_INPUT
        } else {
            &USE_FOR_OUTPUT
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(&USE_FOR_OUTPUT, out);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AUDIO_DEVICE_FLAG_DEFAULT_INPUT, AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT, AUDIO_DIRECTION_INPUT,
        AUDIO_DIRECTION_OUTPUT, AudioDeviceRecord, AudioDevicesPlugin, AudioTransport,
    };
    use crate::abi::{Pick, RecordKind, Scope};
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    fn dev(
        uid: &str,
        name: &str,
        directions: u32,
        transport: AudioTransport,
        flags: u32,
    ) -> AudioDeviceRecord {
        AudioDeviceRecord {
            uid: uid.to_owned(),
            name: name.to_owned(),
            directions,
            transport,
            flags,
        }
    }

    fn search(
        plugin: &AudioDevicesPlugin,
        scope: Scope,
        raw: &str,
    ) -> Vec<(String, String, String, String, String)> {
        let view = plugin.view_in(scope, "", 0, "", 1);
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(50);
        view.search(&mut q, &mut sink);
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        sink.finish()
            .iter()
            .filter_map(|hit| {
                scratch.clear();
                let row = view.row(hit, &input, &mut scratch)?;
                assert_eq!(row.kind, RecordKind::AudioDevice);
                Some((
                    row.title.to_owned(),
                    row.subtitle.to_owned(),
                    row.accessory.to_owned(),
                    row.icon_key.to_owned(),
                    row.stable_id.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn audio_rows_split_by_direction() {
        let plugin = AudioDevicesPlugin::new();
        plugin
            .set(&[
                dev(
                    "spk",
                    "Speakers",
                    AUDIO_DIRECTION_OUTPUT,
                    AudioTransport::BuiltIn,
                    0,
                ),
                dev("mic", "Mic", AUDIO_DIRECTION_INPUT, AudioTransport::Usb, 0),
                dev(
                    "air",
                    "AirPods",
                    AUDIO_DIRECTION_OUTPUT | AUDIO_DIRECTION_INPUT,
                    AudioTransport::Bluetooth,
                    0,
                ),
            ])
            .unwrap();
        let outs: Vec<String> = search(&plugin, Scope::AudioOutput, "")
            .into_iter()
            .map(|r| r.0)
            .collect();
        let ins: Vec<String> = search(&plugin, Scope::AudioInput, "")
            .into_iter()
            .map(|r| r.0)
            .collect();
        assert_eq!(outs, vec!["AirPods", "Speakers"]);
        assert_eq!(ins, vec!["AirPods", "Mic"]);
    }

    #[test]
    fn the_current_device_leads_and_says_current() {
        let plugin = AudioDevicesPlugin::new();
        plugin
            .set(&[
                dev("a", "Alpha", AUDIO_DIRECTION_OUTPUT, AudioTransport::Usb, 0),
                dev(
                    "z",
                    "Zeta",
                    AUDIO_DIRECTION_OUTPUT,
                    AudioTransport::Bluetooth,
                    AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT,
                ),
            ])
            .unwrap();
        let rows = search(&plugin, Scope::AudioOutput, "");
        assert_eq!(rows[0].0, "Zeta");
        assert_eq!(rows[0].2, "Current");
        assert_eq!(rows[1].0, "Alpha");
        assert_eq!(rows[1].2, "");
    }

    #[test]
    fn transport_words_and_icon_keys() {
        let cases = [
            (0, AudioTransport::Unknown, "", "audio.unknown"),
            (1, AudioTransport::BuiltIn, "Built-in", "audio.built_in"),
            (2, AudioTransport::Usb, "USB", "audio.usb"),
            (3, AudioTransport::Bluetooth, "Bluetooth", "audio.bluetooth"),
            (4, AudioTransport::AirPlay, "AirPlay", "audio.airplay"),
            (5, AudioTransport::Display, "Display", "audio.display"),
            (6, AudioTransport::Virtual, "Virtual", "audio.virtual"),
            (7, AudioTransport::Aggregate, "Aggregate", "audio.aggregate"),
            (8, AudioTransport::Other, "", "audio.other"),
            (999, AudioTransport::Unknown, "", "audio.unknown"),
        ];
        for (raw, expected, label, icon) in cases {
            let t = AudioTransport::from_u32(raw);
            assert_eq!(t, expected);
            assert_eq!(t.label(), label);
            assert_eq!(t.icon_key(), icon);
        }
    }

    #[test]
    fn activation_names_direction_and_uid() {
        let plugin = AudioDevicesPlugin::new();
        plugin
            .set(&[dev(
                "uid-1",
                "AirPods",
                AUDIO_DIRECTION_OUTPUT | AUDIO_DIRECTION_INPUT,
                AudioTransport::Bluetooth,
                0,
            )])
            .unwrap();
        assert_eq!(
            plugin.activate("output.uid-1", "", Pick::Primary).unwrap(),
            Action::SetAudioDevice("output\nuid-1".into())
        );
        assert_eq!(
            plugin.activate("input.uid-1", "", Pick::Primary).unwrap(),
            Action::SetAudioDevice("input\nuid-1".into())
        );
    }

    #[test]
    fn feed_rules_refuse_two_defaults_and_empty_or_duplicate_uids() {
        let plugin = AudioDevicesPlugin::new();
        assert!(matches!(
            plugin.set(&[
                dev(
                    "a",
                    "A",
                    AUDIO_DIRECTION_OUTPUT,
                    AudioTransport::Usb,
                    AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT
                ),
                dev(
                    "b",
                    "B",
                    AUDIO_DIRECTION_OUTPUT,
                    AudioTransport::Usb,
                    AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT
                ),
            ]),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(&[
                dev(
                    "a",
                    "A",
                    AUDIO_DIRECTION_INPUT,
                    AudioTransport::Usb,
                    AUDIO_DEVICE_FLAG_DEFAULT_INPUT
                ),
                dev(
                    "b",
                    "B",
                    AUDIO_DIRECTION_INPUT,
                    AudioTransport::Usb,
                    AUDIO_DEVICE_FLAG_DEFAULT_INPUT
                ),
            ]),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(&[dev("", "A", AUDIO_DIRECTION_OUTPUT, AudioTransport::Usb, 0)]),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(&[
                dev("dup", "A", AUDIO_DIRECTION_OUTPUT, AudioTransport::Usb, 0),
                dev("dup", "B", AUDIO_DIRECTION_INPUT, AudioTransport::Usb, 0),
            ]),
            Err(Error::InvalidArgument { .. })
        ));
    }
}
