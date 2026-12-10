using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.NowPlaying;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Media.Audio;
using Windows.Win32.Media.Audio.Endpoints;
using Windows.Win32.System.Com;

namespace Flash.App.Platform;

/// <summary>
/// The two Core Audio callback objects the Media Controller's output bar registers: the endpoint volume
/// callback and the device notification client. Each is a plain COM object in native memory, a v-table and a
/// reference count, with a handle to the managed code it calls; no runtime marshalling is involved, so it is
/// NativeAOT safe. Core Audio calls them on its own threads, so a callback only hands the change on.
/// </summary>
internal static unsafe class AudioNotifySinks
{
    private static readonly HRESULT _ok = (HRESULT)0;
    private static readonly HRESULT _noInterface = (HRESULT)unchecked((int)0x80004002);
    private static readonly HRESULT _nullPointer = (HRESULT)unchecked((int)0x80004003);

    private static readonly IAudioEndpointVolumeCallback.Vtbl* _volumeTable = NewVolumeTable();
    private static readonly IMMNotificationClient.Vtbl* _deviceTable = NewDeviceTable();

    /// <summary>A volume callback that calls <paramref name="changed"/> with the new level for every change
    /// whose event context is not <paramref name="ownContext"/>. The caller holds the one reference it starts
    /// with.</summary>
    public static IAudioEndpointVolumeCallback* Volume(Action<MediaOutputLevel?> changed, Guid ownContext) =>
        (IAudioEndpointVolumeCallback*)New(_volumeTable, new Relay(changed, ownContext));

    /// <summary>A device notification client that calls <paramref name="changed"/> with null when the
    /// default multimedia output changes or a device is renamed. The caller holds the one reference it starts
    /// with.</summary>
    public static IMMNotificationClient* Device(Action<MediaOutputLevel?> changed) =>
        (IMMNotificationClient*)New(_deviceTable, new Relay(changed, Guid.Empty));

    private static Sink* New(void* table, Relay relay)
    {
        var sink = (Sink*)NativeMemory.AllocZeroed((nuint)sizeof(Sink));
        sink->Table = table;
        sink->References = 1;
        sink->Relay = GCHandle.ToIntPtr(GCHandle.Alloc(relay));
        return sink;
    }

    // The tables live as long as the process; every sink of a kind shares one.
    private static IAudioEndpointVolumeCallback.Vtbl* NewVolumeTable()
    {
        var table = (IAudioEndpointVolumeCallback.Vtbl*)NativeMemory.AllocZeroed((nuint)sizeof(IAudioEndpointVolumeCallback.Vtbl));
        table->QueryInterface_1 = &VolumeQuery;
        table->AddRef_2 = &VolumeAddRef;
        table->Release_3 = &VolumeRelease;
        table->OnNotify_4 = &OnNotify;
        return table;
    }

    private static IMMNotificationClient.Vtbl* NewDeviceTable()
    {
        var table = (IMMNotificationClient.Vtbl*)NativeMemory.AllocZeroed((nuint)sizeof(IMMNotificationClient.Vtbl));
        table->QueryInterface_1 = &DeviceQuery;
        table->AddRef_2 = &DeviceAddRef;
        table->Release_3 = &DeviceRelease;
        table->OnDeviceStateChanged_4 = &OnDeviceStateChanged;
        table->OnDeviceAdded_5 = &OnDeviceAddedOrRemoved;
        table->OnDeviceRemoved_6 = &OnDeviceAddedOrRemoved;
        table->OnDefaultDeviceChanged_7 = &OnDefaultDeviceChanged;
        table->OnPropertyValueChanged_8 = &OnPropertyValueChanged;
        return table;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT VolumeQuery(IAudioEndpointVolumeCallback* self, Guid* riid, void** result) =>
        Query((Sink*)self, riid, result, IAudioEndpointVolumeCallback.IID_Guid);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static uint VolumeAddRef(IAudioEndpointVolumeCallback* self) => AddRef((Sink*)self);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static uint VolumeRelease(IAudioEndpointVolumeCallback* self) => Release((Sink*)self);

    // A change this app made carries its own context and is already drawn; only another app's is passed on,
    // with its level copied out, since the data lives only for this call.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT OnNotify(IAudioEndpointVolumeCallback* self, AUDIO_VOLUME_NOTIFICATION_DATA* data)
    {
        try
        {
            var relay = RelayOf((Sink*)self);
            if (data == null)
            {
                relay.Changed(null);
            }
            else if (data->guidEventContext != relay.OwnContext)
            {
                relay.Changed(new MediaOutputLevel(data->fMasterVolume, data->bMuted));
            }
        }
        catch (Exception e)
        {
            Flash.Kit.Support.AppLog.Warn($"volume notification dropped hr=0x{e.HResult:X8}");
        }
        return _ok;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT DeviceQuery(IMMNotificationClient* self, Guid* riid, void** result) =>
        Query((Sink*)self, riid, result, IMMNotificationClient.IID_Guid);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static uint DeviceAddRef(IMMNotificationClient* self) => AddRef((Sink*)self);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static uint DeviceRelease(IMMNotificationClient* self) => Release((Sink*)self);

    // A device coming or going that changes the default output also raises the default change, which is
    // the one this bar follows.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT OnDeviceStateChanged(IMMNotificationClient* self, PCWSTR id, DEVICE_STATE state) => _ok;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT OnDeviceAddedOrRemoved(IMMNotificationClient* self, PCWSTR id) => _ok;

    // Only a new friendly name changes what the bar shows; any device's rename reads the default again, as
    // the callback is told the device's id but not which one is the default.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT OnPropertyValueChanged(IMMNotificationClient* self, PCWSTR id, PROPERTYKEY key)
    {
        try
        {
            var name = PInvoke.PKEY_Device_FriendlyName;
            if (key.fmtid == name.fmtid && key.pid == name.pid)
            {
                RelayOf((Sink*)self).Changed(null);
            }
        }
        catch (Exception e)
        {
            Flash.Kit.Support.AppLog.Warn($"device notification dropped hr=0x{e.HResult:X8}");
        }
        return _ok;
    }

    // Called once per role; the bar shows the multimedia output, as the volume keys and the mixer do.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvStdcall) })]
    private static HRESULT OnDefaultDeviceChanged(IMMNotificationClient* self, EDataFlow flow, ERole role, PCWSTR id)
    {
        try
        {
            if (flow == EDataFlow.eRender && role == ERole.eMultimedia)
            {
                RelayOf((Sink*)self).Changed(null);
            }
        }
        catch (Exception e)
        {
            Flash.Kit.Support.AppLog.Warn($"device notification dropped hr=0x{e.HResult:X8}");
        }
        return _ok;
    }

    private static HRESULT Query(Sink* sink, Guid* riid, void** result, Guid own)
    {
        if (result == null)
        {
            return _nullPointer;
        }
        if (riid != null && (*riid == own || *riid == IUnknown.IID_Guid))
        {
            *result = sink;
            _ = AddRef(sink);
            return _ok;
        }
        *result = null;
        return _noInterface;
    }

    private static uint AddRef(Sink* sink) => (uint)Interlocked.Increment(ref sink->References);

    private static uint Release(Sink* sink)
    {
        var left = Interlocked.Decrement(ref sink->References);
        if (left == 0)
        {
            GCHandle.FromIntPtr(sink->Relay).Free();
            NativeMemory.Free(sink);
        }
        return (uint)left;
    }

    private static Relay RelayOf(Sink* sink) => (Relay)GCHandle.FromIntPtr(sink->Relay).Target!;

    [StructLayout(LayoutKind.Sequential)]
    private struct Sink
    {
        public void* Table;
        public int References;
        public nint Relay;
    }

    private sealed class Relay(Action<MediaOutputLevel?> changed, Guid ownContext)
    {
        public Action<MediaOutputLevel?> Changed { get; } = changed;

        public Guid OwnContext { get; } = ownContext;
    }
}
