using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>One running process passed to <see cref="Core.SetProcesses"/>.</summary>
public sealed record ProcessRecord(
    uint Pid,
    ulong StartUs,
    ulong FootprintBytes,
    string Name,
    string IconKey = "",
    ushort[]? Ports = null);

/// <summary>How an audio device connects to the machine (<c>FlashAudioTransport</c>).</summary>
public enum AudioTransport : uint
{
    /// <summary>Unknown or newer than this build.</summary>
    Unknown = 0,
    /// <summary>Built-in speakers or microphone.</summary>
    BuiltIn = 1,
    /// <summary>USB audio device.</summary>
    Usb = 2,
    /// <summary>Bluetooth classic or LE audio.</summary>
    Bluetooth = 3,
    /// <summary>AirPlay receiver.</summary>
    AirPlay = 4,
    /// <summary>HDMI or DisplayPort audio.</summary>
    Display = 5,
    /// <summary>Virtual audio driver.</summary>
    Virtual = 6,
    /// <summary>Aggregate or multi-output device.</summary>
    Aggregate = 7,
    /// <summary>Any other transport.</summary>
    Other = 8,
}

/// <summary>Audio device direction bitmask (<c>FLASH_AUDIO_DIRECTION_*</c>).</summary>
[Flags]
public enum AudioDirections : uint
{
    /// <summary>No directions.</summary>
    None = 0,
    /// <summary>Supports audio output.</summary>
    Output = NativeMethods.FLASH_AUDIO_DIRECTION_OUTPUT,
    /// <summary>Supports audio input.</summary>
    Input = NativeMethods.FLASH_AUDIO_DIRECTION_INPUT,
}

/// <summary>Audio device default flags (<c>FLASH_AUDIO_DEVICE_FLAG_*</c>).</summary>
[Flags]
public enum AudioDeviceFlags : uint
{
    /// <summary>Not a default device.</summary>
    None = 0,
    /// <summary>Current default output device.</summary>
    DefaultOutput = NativeMethods.FLASH_AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT,
    /// <summary>Current default input device.</summary>
    DefaultInput = NativeMethods.FLASH_AUDIO_DEVICE_FLAG_DEFAULT_INPUT,
}

/// <summary>One audio device passed to <see cref="Core.SetAudioDevices"/>.</summary>
public sealed record AudioDeviceRecord(
    string Uid,
    string Name,
    AudioDirections Directions,
    AudioTransport Transport,
    AudioDeviceFlags Flags = AudioDeviceFlags.None);

/// <summary>Edit operation for <see cref="Core.EditTimer"/>.</summary>
public enum TimerEdit : uint
{
    /// <summary>Pause a running timer or pomodoro.</summary>
    Pause = NativeMethods.FLASH_TIMER_EDIT_PAUSE,
    /// <summary>Resume a paused timer or pomodoro.</summary>
    Resume = NativeMethods.FLASH_TIMER_EDIT_RESUME,
    /// <summary>Stop or cancel an item.</summary>
    Stop = NativeMethods.FLASH_TIMER_EDIT_STOP,
    /// <summary>Skip the pomodoro to its next phase.</summary>
    Skip = NativeMethods.FLASH_TIMER_EDIT_SKIP,
}

/// <summary>Kind of a <see cref="TimerRecord"/> (<c>FLASH_TIMER_KIND_*</c>).</summary>
public enum TimerKind : uint
{
    /// <summary>A countdown timer.</summary>
    Timer = NativeMethods.FLASH_TIMER_KIND_TIMER,
    /// <summary>The pomodoro.</summary>
    Pomodoro = NativeMethods.FLASH_TIMER_KIND_POMODORO,
    /// <summary>Keep awake.</summary>
    KeepAwake = NativeMethods.FLASH_TIMER_KIND_KEEP_AWAKE,
}

/// <summary>State of a <see cref="TimerRecord"/> (<c>FLASH_TIMER_STATE_*</c>).</summary>
public enum TimerState : uint
{
    /// <summary>Running.</summary>
    Running = NativeMethods.FLASH_TIMER_STATE_RUNNING,
    /// <summary>Paused.</summary>
    Paused = NativeMethods.FLASH_TIMER_STATE_PAUSED,
}

/// <summary>Pomodoro phase (<c>FLASH_TIMER_PHASE_*</c>).</summary>
public enum TimerPhase : uint
{
    /// <summary>Not a pomodoro.</summary>
    None = 0,
    /// <summary>Focus round.</summary>
    Focus = NativeMethods.FLASH_TIMER_PHASE_FOCUS,
    /// <summary>Short break.</summary>
    ShortBreak = NativeMethods.FLASH_TIMER_PHASE_SHORT_BREAK,
    /// <summary>Long break.</summary>
    LongBreak = NativeMethods.FLASH_TIMER_PHASE_LONG_BREAK,
}

/// <summary>One active timer, pomodoro, or keep-awake entry returned by <see cref="Core.TimerList"/>.</summary>
public sealed record TimerRecord(
    ulong Id,
    long EndsAtMs,
    long RemainingMs,
    TimerKind Kind,
    TimerState State,
    TimerPhase Phase,
    uint Round,
    bool KeepDisplay,
    string Title,
    string Subtitle,
    string ShortText,
    string IconKey,
    string AlertTitle,
    string AlertBody,
    string PrimaryVerb,
    string StopVerb,
    string SkipVerb);

public sealed partial class Core
{
    /// <summary>Replaces the running processes snapshot; an empty list clears it.</summary>
    public unsafe void SetProcesses(IReadOnlyList<ProcessRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_processes_set(
                    lease.Raw, null, 0, (nuint)sizeof(FlashProcessRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var nameBytes = new byte[records.Count][];
        var iconBytes = new byte[records.Count][];
        var pins = new List<GCHandle>(records.Count * 3);
        try
        {
            var native = new FlashProcessRecord[records.Count];
            for (var i = 0; i < records.Count; i++)
            {
                var r = records[i];
                nameBytes[i] = Encoding.UTF8.GetBytes(r.Name);
                iconBytes[i] = Encoding.UTF8.GetBytes(r.IconKey);
                var namePin = GCHandle.Alloc(nameBytes[i], GCHandleType.Pinned);
                var iconPin = GCHandle.Alloc(iconBytes[i], GCHandleType.Pinned);
                pins.Add(namePin);
                pins.Add(iconPin);
                ushort* portsPtr = null;
                uint portCount = 0;
                if (r.Ports is { Length: > 0 } ports)
                {
                    var portsPin = GCHandle.Alloc(ports, GCHandleType.Pinned);
                    pins.Add(portsPin);
                    portsPtr = (ushort*)portsPin.AddrOfPinnedObject();
                    portCount = (uint)ports.Length;
                }
                native[i] = new FlashProcessRecord
                {
                    pid = r.Pid,
                    port_count = portCount,
                    start_us = r.StartUs,
                    footprint_bytes = r.FootprintBytes,
                    name = new FlashStr { ptr = nameBytes[i].Length == 0 ? null : (byte*)namePin.AddrOfPinnedObject(), len = (nuint)nameBytes[i].Length },
                    icon_key = new FlashStr { ptr = iconBytes[i].Length == 0 ? null : (byte*)iconPin.AddrOfPinnedObject(), len = (nuint)iconBytes[i].Length },
                    ports = portsPtr,
                };
            }
            fixed (FlashProcessRecord* ptr = native)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_processes_set(
                        lease.Raw, ptr, (nuint)native.Length, (nuint)sizeof(FlashProcessRecord), &err);
                }
                FlashException.Check(st, err);
            }
        }
        finally
        {
            foreach (var pin in pins)
            {
                pin.Free();
            }
        }
    }

    /// <summary>Replaces the audio devices snapshot; an empty list clears it.</summary>
    public unsafe void SetAudioDevices(IReadOnlyList<AudioDeviceRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_audio_devices_set(
                    lease.Raw, null, 0, (nuint)sizeof(FlashAudioDeviceRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var pins = new List<GCHandle>(records.Count * 2);
        try
        {
            var native = new FlashAudioDeviceRecord[records.Count];
            for (var i = 0; i < records.Count; i++)
            {
                var r = records[i];
                var uidBytes = Encoding.UTF8.GetBytes(r.Uid);
                var nameBytes = Encoding.UTF8.GetBytes(r.Name);
                var uidPin = GCHandle.Alloc(uidBytes, GCHandleType.Pinned);
                var namePin = GCHandle.Alloc(nameBytes, GCHandleType.Pinned);
                pins.Add(uidPin);
                pins.Add(namePin);
                native[i] = new FlashAudioDeviceRecord
                {
                    uid = new FlashStr { ptr = uidBytes.Length == 0 ? null : (byte*)uidPin.AddrOfPinnedObject(), len = (nuint)uidBytes.Length },
                    name = new FlashStr { ptr = nameBytes.Length == 0 ? null : (byte*)namePin.AddrOfPinnedObject(), len = (nuint)nameBytes.Length },
                    directions = (uint)r.Directions,
                    transport = (uint)r.Transport,
                    flags = (uint)r.Flags,
                };
            }
            fixed (FlashAudioDeviceRecord* ptr = native)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_audio_devices_set(
                        lease.Raw, ptr, (nuint)native.Length, (nuint)sizeof(FlashAudioDeviceRecord), &err);
                }
                FlashException.Check(st, err);
            }
        }
        finally
        {
            foreach (var pin in pins)
            {
                pin.Free();
            }
        }
    }

    /// <summary>Every active timer, pomodoro, and keep-awake entry in end order.</summary>
    public unsafe IReadOnlyList<TimerRecord> TimerList()
    {
        FlashListHeader* raw = null;
        FlashError* err = null;
        FlashStatus st;
        using (var lease = Acquire())
        {
            st = NativeMethods.flash_timer_list(lease.Raw, &raw, &err);
        }
        FlashException.Check(st, err);
        return ListBlock.Read(
            raw,
            FlashListKind.Timers,
            sizeof(FlashTimerRecord),
            static (record, bytes, textOffset) =>
            {
                var r = MemoryMarshal.Read<FlashTimerRecord>(record);
                return new TimerRecord(
                    r.id,
                    r.ends_at_ms,
                    r.remaining_ms,
                    (TimerKind)r.kind,
                    (TimerState)r.state,
                    (TimerPhase)r.phase,
                    r.round,
                    (r.flags & NativeMethods.FLASH_TIMER_FLAG_KEEP_DISPLAY) != 0,
                    ListBlock.Text(record, 44, bytes, textOffset),
                    ListBlock.Text(record, 52, bytes, textOffset),
                    ListBlock.Text(record, 60, bytes, textOffset),
                    ListBlock.Text(record, 68, bytes, textOffset),
                    ListBlock.Text(record, 76, bytes, textOffset),
                    ListBlock.Text(record, 84, bytes, textOffset),
                    ListBlock.Text(record, 92, bytes, textOffset),
                    ListBlock.Text(record, 100, bytes, textOffset),
                    ListBlock.Text(record, 108, bytes, textOffset));
            });
    }

    /// <summary>Applies <paramref name="edit"/> to timer, pomodoro, or keep-awake <paramref name="id"/>.</summary>
    public unsafe void EditTimer(ulong id, TimerEdit edit)
    {
        FlashError* err = null;
        FlashStatus st;
        using (var lease = Acquire())
        {
            st = NativeMethods.flash_timer_edit(lease.Raw, id, (uint)edit, &err);
        }
        FlashException.Check(st, err);
    }
}
