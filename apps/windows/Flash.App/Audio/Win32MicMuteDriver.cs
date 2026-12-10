using System.Runtime.InteropServices;
using Flash.Kit.Audio;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.System.Com;

namespace Flash.App.Audio;

/// <summary>
/// Core Audio driver over every active capture endpoint, called through raw COM vtables so it needs neither
/// runtime marshalling nor reflection under NativeAOT. Nothing is held between calls: each pass opens and
/// releases its own pointers, so there is no callback to keep alive.
/// </summary>
internal sealed unsafe class Win32MicMuteDriver : IMicMuteDriver
{
    private const int ECapture = 1;
    private const uint DeviceStateActive = 0x1u;
    private const int SFalse = 1;

    // Vtable slots from the 10.0.26100 SDK headers, counting IUnknown's three methods first.
    // IMMDeviceEnumerator, IMMDeviceCollection and IMMDevice are in mmdeviceapi.h.
    private const int EnumAudioEndpointsSlot = 3;
    private const int CollectionGetCountSlot = 3;
    private const int CollectionItemSlot = 4;
    private const int DeviceActivateSlot = 3;
    private const int DeviceGetIdSlot = 5;

    // IAudioEndpointVolume is in endpointvolume.h.
    private const int SetMuteSlot = 14;
    private const int GetMuteSlot = 15;

    private static readonly Guid _clsidMMDeviceEnumerator = new("BCDE0395-E52F-467C-8E3D-C4579291692E");
    private static readonly Guid _iidIMMDeviceEnumerator = new("A95664D2-9614-4F35-A746-DE8DB63617E6");
    private static readonly Guid _iidIAudioEndpointVolume = new("5CDF2C82-841E-4546-9722-0CF74078229A");

    /// <inheritdoc />
    public MicMuteSnapshot? Read()
    {
        var endpoints = new List<MicEndpoint>();
        // An endpoint that cannot be identified or read is reported live, so it keeps the LED off.
        var ok = WithEnumerator(enumerator => VisitActive(enumerator, (index, id, volume) => endpoints.Add(
            new MicEndpoint(id ?? UnnamedId(index), id is not null && volume != 0 && ReadMuted(volume)))));
        return ok ? new MicMuteSnapshot(endpoints) : null;
    }

    /// <inheritdoc />
    public IReadOnlyDictionary<string, MicSetOutcome> SetMuted(IReadOnlyCollection<string> ids, bool muted)
    {
        var wanted = ids.ToHashSet(StringComparer.Ordinal);
        var outcomes = new Dictionary<string, MicSetOutcome>(StringComparer.Ordinal);
        if (wanted.Count == 0)
        {
            return outcomes;
        }
        // An unnamed endpoint is reported failed rather than skipped, so a mute pass that cannot reach it
        // is rolled back instead of leaving the other microphones muted under a live LED.
        var listed = WithEnumerator(enumerator => VisitActive(enumerator, (index, id, volume) =>
        {
            var key = id ?? UnnamedId(index);
            if (wanted.Contains(key))
            {
                outcomes[key] = id is null || volume == 0 ? MicSetOutcome.Failed : WriteMute(volume, muted);
            }
        }));
        if (!listed)
        {
            // Without the list nothing was touched; reporting every target failed keeps the error visible.
            foreach (var id in wanted)
            {
                outcomes[id] = MicSetOutcome.Failed;
            }
        }
        return outcomes;
    }

    private static bool WithEnumerator(Func<nint, bool> body)
    {
        var clsid = _clsidMMDeviceEnumerator;
        var iid = _iidIMMDeviceEnumerator;
        void* raw = null;
        var hr = PInvoke.CoCreateInstance(&clsid, null, CLSCTX.CLSCTX_ALL, &iid, &raw);
        if (hr.Failed || raw == null)
        {
            AppLog.Warn($"mic mute enumerator not created hr=0x{hr.Value:X8}");
            return false;
        }
        var enumerator = (nint)raw;
        try
        {
            return body(enumerator);
        }
        finally
        {
            _ = Marshal.Release(enumerator);
        }
    }

    private static bool VisitActive(nint enumerator, Action<uint, string?, nint> visit)
    {
        var enumAll = (delegate* unmanaged[Stdcall]<nint, int, uint, nint*, int>)Slot(enumerator, EnumAudioEndpointsSlot);
        nint collection = 0;
        var hr = enumAll(enumerator, ECapture, DeviceStateActive, &collection);
        if (hr < 0 || collection == 0)
        {
            AppLog.Warn($"mic mute endpoints not listed hr=0x{hr:X8}");
            return false;
        }
        try
        {
            var getCount = (delegate* unmanaged[Stdcall]<nint, uint*, int>)Slot(collection, CollectionGetCountSlot);
            var item = (delegate* unmanaged[Stdcall]<nint, uint, nint*, int>)Slot(collection, CollectionItemSlot);
            uint count = 0;
            hr = getCount(collection, &count);
            if (hr < 0)
            {
                AppLog.Warn($"mic mute endpoints not counted hr=0x{hr:X8}");
                return false;
            }
            for (uint i = 0; i < count; i++)
            {
                nint device = 0;
                nint volume = 0;
                try
                {
                    if (item(collection, i, &device) < 0 || device == 0)
                    {
                        visit(i, null, 0);
                        continue;
                    }
                    var id = ReadId(device);
                    volume = ActivateVolume(device);
                    visit(i, id, volume);
                }
                finally
                {
                    if (volume != 0)
                    {
                        _ = Marshal.Release(volume);
                    }
                    if (device != 0)
                    {
                        _ = Marshal.Release(device);
                    }
                }
            }
            return true;
        }
        finally
        {
            _ = Marshal.Release(collection);
        }
    }

    private static string? ReadId(nint device)
    {
        var getId = (delegate* unmanaged[Stdcall]<nint, char**, int>)Slot(device, DeviceGetIdSlot);
        char* text = null;
        try
        {
            return getId(device, &text) >= 0 && text != null ? new string(text) : null;
        }
        finally
        {
            if (text != null)
            {
                PInvoke.CoTaskMemFree(text);
            }
        }
    }

    private static nint ActivateVolume(nint device)
    {
        var activate = (delegate* unmanaged[Stdcall]<nint, Guid*, uint, nint, nint*, int>)Slot(device, DeviceActivateSlot);
        var iid = _iidIAudioEndpointVolume;
        nint volume = 0;
        var hr = activate(device, &iid, (uint)CLSCTX.CLSCTX_ALL, 0, &volume);
        if (hr < 0 && volume != 0)
        {
            _ = Marshal.Release(volume);
            volume = 0;
        }
        return volume;
    }

    private static bool ReadMuted(nint volume)
    {
        var getMute = (delegate* unmanaged[Stdcall]<nint, int*, int>)Slot(volume, GetMuteSlot);
        var muted = 0;
        return getMute(volume, &muted) >= 0 && muted != 0;
    }

    private static MicSetOutcome WriteMute(nint volume, bool muted)
    {
        var setMute = (delegate* unmanaged[Stdcall]<nint, int, Guid*, int>)Slot(volume, SetMuteSlot);
        var hr = setMute(volume, muted ? 1 : 0, null);
        if (hr < 0)
        {
            return MicSetOutcome.Failed;
        }
        return hr == SFalse ? MicSetOutcome.Unchanged : MicSetOutcome.Changed;
    }

    private static string UnnamedId(uint index) => $"#{index}";

    private static nint Slot(nint comObject, int slot) => (*(nint**)comObject)[slot];
}
