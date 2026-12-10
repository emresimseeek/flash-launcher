using Flash.App.Display;
using Flash.Kit.NowPlaying;
using Windows.Win32.Foundation;
using Windows.Win32.Media.Audio;
using Windows.Win32.Media.Audio.Endpoints;
using Windows.Win32.System.Com;

namespace Flash.App.Platform;

/// <summary>
/// The default multimedia output through Core Audio: its master volume, mute state and friendly name. Every
/// call runs on the UI thread. While watched it holds the device enumerator, with a device notification
/// client registered, and the default endpoint's volume, with a volume callback registered; a read that finds
/// another default device moves the volume watch over to it. Nothing is held while not watched.
/// </summary>
internal sealed unsafe class Win32MediaOutput : IMediaOutput
{
    // This app's own writes carry this context, so their echo through the volume callback is not read twice.
    private static readonly Guid _ownContext = Guid.NewGuid();

    // One reference to each sink stays ours for the app's life, so a callback already on its way when the watch
    // ends never finds freed memory.
    private readonly IAudioEndpointVolumeCallback* _volumeSink;
    private readonly IMMNotificationClient* _deviceSink;
    private IMMDeviceEnumerator* _enumerator;
    private IAudioEndpointVolume* _watched;
    private string? _watchedId;

    public Win32MediaOutput()
    {
        _volumeSink = AudioNotifySinks.Volume(Raise, _ownContext);
        _deviceSink = AudioNotifySinks.Device(Raise);
    }

    /// <inheritdoc />
    public event Action<MediaOutputLevel?>? Changed;

    private delegate bool VolumeWrite(IAudioEndpointVolume* volume);

    /// <inheritdoc />
    public MediaOutputRead Read()
    {
        IMMDeviceEnumerator* created = null;
        var enumerator = _enumerator;
        if (enumerator == null)
        {
            if (!Win32AudioMixerDriver.TryCreateEnumerator(&created))
            {
                return MediaOutputRead.None;
            }
            enumerator = created;
        }
        IMMDevice* device = null;
        IAudioEndpointVolume* volume = null;
        try
        {
            // No output device at all answers E_NOTFOUND and no device.
            if (enumerator->GetDefaultAudioEndpoint(EDataFlow.eRender, ERole.eMultimedia, &device).Failed || device == null)
            {
                Unfollow();
                return MediaOutputRead.None;
            }
            var name = Win32AudioMixerDriver.ReadDeviceFriendlyName(device);
            if (!Activate(device, &volume))
            {
                Unfollow();
                return new MediaOutputRead(null, false, false, name);
            }
            float level = 0;
            BOOL muted = default;
            var hasLevel = volume->GetMasterVolumeLevelScalar(&level).Succeeded;
            var hasMute = volume->GetMute(&muted).Succeeded;
            if (_enumerator != null)
            {
                Follow(device, volume);
            }
            return new MediaOutputRead(hasLevel ? level : null, hasMute && muted, hasMute, name);
        }
        finally
        {
            Release(volume);
            Release(device);
            Release(created);
        }
    }

    /// <inheritdoc />
    public bool SetVolume(float level) => WithDefaultVolume(volume =>
    {
        var context = _ownContext;
        return volume->SetMasterVolumeLevelScalar(Math.Clamp(level, 0f, 1f), &context).Succeeded;
    });

    /// <inheritdoc />
    public bool SetMuted(bool muted) => WithDefaultVolume(volume =>
    {
        var context = _ownContext;
        return volume->SetMute(muted, &context).Succeeded;
    });

    private void Raise(MediaOutputLevel? level) => Changed?.Invoke(level);

    /// <inheritdoc />
    /// <remarks>The device notification client is registered on the enumerator kept for the watch; the
    /// volume watch follows on the next read, which names the default endpoint.</remarks>
    public void StartWatching()
    {
        if (_enumerator != null)
        {
            return;
        }
        IMMDeviceEnumerator* enumerator = null;
        if (!Win32AudioMixerDriver.TryCreateEnumerator(&enumerator))
        {
            return;
        }
        if (enumerator->RegisterEndpointNotificationCallback(_deviceSink).Failed)
        {
            Release(enumerator);
            return;
        }
        _enumerator = enumerator;
    }

    /// <inheritdoc />
    /// <remarks>Each unregister comes before the release of the object it was registered on, and never from a
    /// callback.</remarks>
    public void StopWatching()
    {
        if (_enumerator == null)
        {
            return;
        }
        Unfollow();
        _ = _enumerator->UnregisterEndpointNotificationCallback(_deviceSink);
        Release(_enumerator);
        _enumerator = null;
    }

    private void Follow(IMMDevice* device, IAudioEndpointVolume* volume)
    {
        var id = Win32AudioMixerDriver.ReadDeviceId(device);
        if (_watched != null && string.Equals(id, _watchedId, StringComparison.Ordinal))
        {
            return;
        }
        Unfollow();
        if (volume->RegisterControlChangeNotify(_volumeSink).Failed)
        {
            return;
        }
        _ = volume->AddRef();
        _watched = volume;
        _watchedId = id;
    }

    private void Unfollow()
    {
        if (_watched == null)
        {
            return;
        }
        _ = _watched->UnregisterControlChangeNotify(_volumeSink);
        Release(_watched);
        _watched = null;
        _watchedId = null;
    }

    // A drag writes many times a second: while watched, the endpoint already held takes them; it is the
    // default one, since a default change reads the device again and moves the watch over.
    private bool WithDefaultVolume(VolumeWrite write)
    {
        if (_watched != null)
        {
            return write(_watched);
        }
        IMMDeviceEnumerator* created = null;
        var enumerator = _enumerator;
        if (enumerator == null)
        {
            if (!Win32AudioMixerDriver.TryCreateEnumerator(&created))
            {
                return false;
            }
            enumerator = created;
        }
        IMMDevice* device = null;
        IAudioEndpointVolume* volume = null;
        try
        {
            return enumerator->GetDefaultAudioEndpoint(EDataFlow.eRender, ERole.eMultimedia, &device).Succeeded
                && device != null
                && Activate(device, &volume)
                && write(volume);
        }
        finally
        {
            Release(volume);
            Release(device);
            Release(created);
        }
    }

    private static bool Activate(IMMDevice* device, IAudioEndpointVolume** volume)
    {
        var iid = IAudioEndpointVolume.IID_Guid;
        void* raw = null;
        if (device->Activate(&iid, CLSCTX.CLSCTX_ALL, null, &raw).Failed || raw == null)
        {
            *volume = null;
            return false;
        }
        *volume = (IAudioEndpointVolume*)raw;
        return true;
    }

    private static void Release(IAudioEndpointVolume* p)
    {
        if (p != null)
        {
            _ = p->Release();
        }
    }

    private static void Release(IMMDevice* p)
    {
        if (p != null)
        {
            _ = p->Release();
        }
    }

    private static void Release(IMMDeviceEnumerator* p)
    {
        if (p != null)
        {
            _ = p->Release();
        }
    }
}
