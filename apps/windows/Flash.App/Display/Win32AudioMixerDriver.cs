using System.Diagnostics;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Media.Audio;
using Windows.Win32.Media.Audio.Endpoints;
using Windows.Win32.System.Com;
using Windows.Win32.System.Com.StructuredStorage;
using Windows.Win32.UI.Shell.PropertiesSystem;

namespace Flash.App.Display;

/// <summary>
/// Pure CsWin32 NativeAOT-safe Core Audio COM driver for per-app session and per-device endpoint
/// volume and mute control. Zero hand-written <c>[LibraryImport]</c>/<c>[DllImport]</c>, zero reflection,
/// and guaranteed COM <c>Release()</c> in <c>finally</c> blocks (zero COM objects held when HUD is hidden).
/// </summary>
internal sealed unsafe class Win32AudioMixerDriver : IAudioMixerDriver
{
    /// <inheritdoc />
    public AudioMixerSnapshot ReadSnapshot()
    {
        IMMDeviceEnumerator* enumerator = null;
        try
        {
            if (!TryCreateEnumerator(&enumerator))
            {
                return new AudioMixerSnapshot([], [], IsAvailable: false);
            }

            var apps = ReadAppSessions(enumerator);
            var devices = new List<AudioDeviceEndpointInfo>();
            ReadDeviceEndpoints(enumerator, EDataFlow.eRender, AudioDeviceFlow.Output, devices);
            ReadDeviceEndpoints(enumerator, EDataFlow.eCapture, AudioDeviceFlow.Input, devices);
            return new AudioMixerSnapshot(apps, devices, IsAvailable: true);
        }
        catch
        {
            return new AudioMixerSnapshot([], [], IsAvailable: false);
        }
        finally
        {
            if (enumerator != null)
            {
                enumerator->Release();
            }
        }
    }

    /// <inheritdoc />
    public bool SetAppVolume(string sessionId, int volumePercent) =>
        WithAppVolume(sessionId, vol =>
        {
            var scalar = Math.Clamp(volumePercent, 0, 100) / 100.0f;
            var ctx = Guid.Empty;
            vol->SetMasterVolume(scalar, &ctx);
            return true;
        });

    /// <inheritdoc />
    public bool SetAppMute(string sessionId, bool muted) =>
        WithAppVolume(sessionId, vol =>
        {
            var ctx = Guid.Empty;
            vol->SetMute(muted, &ctx);
            return true;
        });

    /// <inheritdoc />
    public bool SetDeviceVolume(string deviceId, int volumePercent) =>
        WithDeviceVolume(deviceId, vol =>
        {
            var scalar = Math.Clamp(volumePercent, 0, 100) / 100.0f;
            var ctx = Guid.Empty;
            vol->SetMasterVolumeLevelScalar(scalar, &ctx);
            return true;
        });

    /// <inheritdoc />
    public bool SetDeviceMute(string deviceId, bool muted) =>
        WithDeviceVolume(deviceId, vol =>
        {
            var ctx = Guid.Empty;
            vol->SetMute(muted, &ctx);
            return true;
        });

    internal static bool TryCreateEnumerator(IMMDeviceEnumerator** enumerator)
    {
        *enumerator = null;
        var clsid = typeof(MMDeviceEnumerator).GUID;
        var iid = typeof(IMMDeviceEnumerator).GUID;
        void* raw = null;
        var hr = PInvoke.CoCreateInstance(&clsid, null, CLSCTX.CLSCTX_ALL, &iid, &raw);
        if (hr.Failed || raw == null)
        {
            return false;
        }
        *enumerator = (IMMDeviceEnumerator*)raw;
        return true;
    }

    private static List<AudioAppSessionInfo> ReadAppSessions(IMMDeviceEnumerator* enumerator)
    {
        var results = new List<AudioAppSessionInfo>();
        IMMDevice* device = null;
        IAudioSessionManager2* manager = null;
        IAudioSessionEnumerator* sessionEnum = null;

        try
        {
            enumerator->GetDefaultAudioEndpoint(EDataFlow.eRender, ERole.eMultimedia, &device);
            if (device == null)
            {
                return results;
            }

            var mgrIid = typeof(IAudioSessionManager2).GUID;
            void* mgrRaw = null;
            device->Activate(&mgrIid, CLSCTX.CLSCTX_ALL, null, &mgrRaw);
            if (mgrRaw == null)
            {
                return results;
            }
            manager = (IAudioSessionManager2*)mgrRaw;

            manager->GetSessionEnumerator(&sessionEnum);
            if (sessionEnum == null)
            {
                return results;
            }

            int count = 0;
            sessionEnum->GetCount(&count);
            for (var i = 0; i < count; i++)
            {
                IAudioSessionControl* ctrl = null;
                IAudioSessionControl2* ctrl2 = null;
                ISimpleAudioVolume* vol = null;
                try
                {
                    sessionEnum->GetSession(i, &ctrl);
                    if (ctrl == null)
                    {
                        continue;
                    }

                    AudioSessionState state;
                    ctrl->GetState(&state);
                    if (state == AudioSessionState.AudioSessionStateExpired)
                    {
                        continue;
                    }

                    var iidCtrl2 = typeof(IAudioSessionControl2).GUID;
                    void* ctrl2Raw = null;
                    if (ctrl->QueryInterface(&iidCtrl2, &ctrl2Raw).Failed || ctrl2Raw == null)
                    {
                        continue;
                    }
                    ctrl2 = (IAudioSessionControl2*)ctrl2Raw;

                    var iidVol = typeof(ISimpleAudioVolume).GUID;
                    void* volRaw = null;
                    if (ctrl->QueryInterface(&iidVol, &volRaw).Failed || volRaw == null)
                    {
                        continue;
                    }
                    vol = (ISimpleAudioVolume*)volRaw;

                    var sessionId = ReadSessionInstanceId(ctrl2);
                    if (string.IsNullOrWhiteSpace(sessionId))
                    {
                        continue;
                    }

                    uint pid = 0;
                    ctrl2->GetProcessId(&pid);
                    var isSystem = ctrl2->IsSystemSoundsSession().Value == 0;
                    var displayName = ResolveSessionDisplayName(ctrl, (int)pid, isSystem);

                    float level = 1.0f;
                    vol->GetMasterVolume(&level);
                    BOOL muted = default;
                    vol->GetMute(&muted);

                    results.Add(new AudioAppSessionInfo(
                        SessionId: sessionId,
                        Pid: (int)pid,
                        DisplayName: displayName,
                        VolumePercent: Math.Clamp((int)Math.Round(level * 100.0f), 0, 100),
                        IsMuted: muted,
                        IsSystemSounds: isSystem));
                }
                catch
                {
                    // Skip transient or disappearing sessions.
                }
                finally
                {
                    if (vol != null)
                    {
                        vol->Release();
                    }
                    if (ctrl2 != null)
                    {
                        ctrl2->Release();
                    }
                    if (ctrl != null)
                    {
                        ctrl->Release();
                    }
                }
            }
        }
        catch
        {
            // Return whatever was collected.
        }
        finally
        {
            if (sessionEnum != null)
            {
                sessionEnum->Release();
            }
            if (manager != null)
            {
                manager->Release();
            }
            if (device != null)
            {
                device->Release();
            }
        }

        return results;
    }

    private static void ReadDeviceEndpoints(
        IMMDeviceEnumerator* enumerator,
        EDataFlow flow,
        AudioDeviceFlow modelFlow,
        List<AudioDeviceEndpointInfo> output)
    {
        var defaultId = ReadDefaultDeviceId(enumerator, flow);
        IMMDeviceCollection* collection = null;
        try
        {
            enumerator->EnumAudioEndpoints(flow, DEVICE_STATE.DEVICE_STATE_ACTIVE, &collection);
            if (collection == null)
            {
                return;
            }

            uint count = 0;
            collection->GetCount(&count);
            for (uint i = 0; i < count; i++)
            {
                IMMDevice* device = null;
                IAudioEndpointVolume* vol = null;
                try
                {
                    collection->Item(i, &device);
                    if (device == null)
                    {
                        continue;
                    }

                    var id = ReadDeviceId(device);
                    if (string.IsNullOrWhiteSpace(id))
                    {
                        continue;
                    }

                    var name = ReadDeviceFriendlyName(device) ?? (modelFlow == AudioDeviceFlow.Output ? "Speaker" : "Microphone");

                    var volIid = typeof(IAudioEndpointVolume).GUID;
                    void* volRaw = null;
                    device->Activate(&volIid, CLSCTX.CLSCTX_ALL, null, &volRaw);
                    if (volRaw == null)
                    {
                        continue;
                    }
                    vol = (IAudioEndpointVolume*)volRaw;

                    float level = 1.0f;
                    vol->GetMasterVolumeLevelScalar(&level);
                    BOOL muted = default;
                    vol->GetMute(&muted);

                    output.Add(new AudioDeviceEndpointInfo(
                        DeviceId: id,
                        DisplayName: name,
                        Flow: modelFlow,
                        IsDefault: string.Equals(id, defaultId, StringComparison.OrdinalIgnoreCase),
                        VolumePercent: Math.Clamp((int)Math.Round(level * 100.0f), 0, 100),
                        IsMuted: muted));
                }
                catch
                {
                    // Skip inaccessible endpoints.
                }
                finally
                {
                    if (vol != null)
                    {
                        vol->Release();
                    }
                    if (device != null)
                    {
                        device->Release();
                    }
                }
            }
        }
        catch
        {
            // Ignore endpoint enumeration failures.
        }
        finally
        {
            if (collection != null)
            {
                collection->Release();
            }
        }
    }

    private delegate bool AppVolumeAction(ISimpleAudioVolume* vol);

    private delegate bool DeviceVolumeAction(IAudioEndpointVolume* vol);

    private static bool WithAppVolume(string sessionId, AppVolumeAction action)
    {
        if (string.IsNullOrWhiteSpace(sessionId))
        {
            return false;
        }

        IMMDeviceEnumerator* enumerator = null;
        IMMDevice* device = null;
        IAudioSessionManager2* manager = null;
        IAudioSessionEnumerator* sessionEnum = null;

        try
        {
            if (!TryCreateEnumerator(&enumerator))
            {
                return false;
            }
            enumerator->GetDefaultAudioEndpoint(EDataFlow.eRender, ERole.eMultimedia, &device);
            if (device == null)
            {
                return false;
            }

            var mgrIid = typeof(IAudioSessionManager2).GUID;
            void* mgrRaw = null;
            device->Activate(&mgrIid, CLSCTX.CLSCTX_ALL, null, &mgrRaw);
            if (mgrRaw == null)
            {
                return false;
            }
            manager = (IAudioSessionManager2*)mgrRaw;

            manager->GetSessionEnumerator(&sessionEnum);
            if (sessionEnum == null)
            {
                return false;
            }

            int count = 0;
            sessionEnum->GetCount(&count);
            for (var i = 0; i < count; i++)
            {
                IAudioSessionControl* ctrl = null;
                IAudioSessionControl2* ctrl2 = null;
                ISimpleAudioVolume* vol = null;
                try
                {
                    sessionEnum->GetSession(i, &ctrl);
                    if (ctrl == null)
                    {
                        continue;
                    }

                    var iidCtrl2 = typeof(IAudioSessionControl2).GUID;
                    void* ctrl2Raw = null;
                    if (ctrl->QueryInterface(&iidCtrl2, &ctrl2Raw).Failed || ctrl2Raw == null)
                    {
                        continue;
                    }
                    ctrl2 = (IAudioSessionControl2*)ctrl2Raw;

                    var id = ReadSessionInstanceId(ctrl2);
                    if (!string.Equals(id, sessionId, StringComparison.Ordinal))
                    {
                        continue;
                    }

                    var iidVol = typeof(ISimpleAudioVolume).GUID;
                    void* volRaw = null;
                    if (ctrl->QueryInterface(&iidVol, &volRaw).Failed || volRaw == null)
                    {
                        return false;
                    }
                    vol = (ISimpleAudioVolume*)volRaw;
                    return action(vol);
                }
                finally
                {
                    if (vol != null)
                    {
                        vol->Release();
                    }
                    if (ctrl2 != null)
                    {
                        ctrl2->Release();
                    }
                    if (ctrl != null)
                    {
                        ctrl->Release();
                    }
                }
            }
            return false;
        }
        catch
        {
            return false;
        }
        finally
        {
            if (sessionEnum != null)
            {
                sessionEnum->Release();
            }
            if (manager != null)
            {
                manager->Release();
            }
            if (device != null)
            {
                device->Release();
            }
            if (enumerator != null)
            {
                enumerator->Release();
            }
        }
    }

    private static bool WithDeviceVolume(string deviceId, DeviceVolumeAction action)
    {
        if (string.IsNullOrWhiteSpace(deviceId))
        {
            return false;
        }

        IMMDeviceEnumerator* enumerator = null;
        IMMDevice* device = null;
        IAudioEndpointVolume* vol = null;
        try
        {
            if (!TryCreateEnumerator(&enumerator))
            {
                return false;
            }
            fixed (char* idPtr = deviceId)
            {
                enumerator->GetDevice(new PCWSTR(idPtr), &device);
            }
            if (device == null)
            {
                return false;
            }

            var volIid = typeof(IAudioEndpointVolume).GUID;
            void* volRaw = null;
            device->Activate(&volIid, CLSCTX.CLSCTX_ALL, null, &volRaw);
            if (volRaw == null)
            {
                return false;
            }
            vol = (IAudioEndpointVolume*)volRaw;
            return action(vol);
        }
        catch
        {
            return false;
        }
        finally
        {
            if (vol != null)
            {
                vol->Release();
            }
            if (device != null)
            {
                device->Release();
            }
            if (enumerator != null)
            {
                enumerator->Release();
            }
        }
    }

    private static string? ReadDefaultDeviceId(IMMDeviceEnumerator* enumerator, EDataFlow flow)
    {
        IMMDevice* dev = null;
        try
        {
            enumerator->GetDefaultAudioEndpoint(flow, ERole.eMultimedia, &dev);
            return dev != null ? ReadDeviceId(dev) : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            if (dev != null)
            {
                dev->Release();
            }
        }
    }

    internal static string? ReadDeviceFriendlyName(IMMDevice* device)
    {
        IPropertyStore* store = null;
        PROPVARIANT prop = default;
        try
        {
            device->OpenPropertyStore(STGM.STGM_READ, &store);
            if (store == null)
            {
                return null;
            }
            var key = PInvoke.PKEY_Device_FriendlyName;
            store->GetValue(&key, &prop);
            var str = prop.Anonymous.Anonymous.Anonymous.pwszVal;
            return str.Value != null ? str.ToString().Trim() : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            _ = PInvoke.PropVariantClear(&prop);
            if (store != null)
            {
                store->Release();
            }
        }
    }

    private static string ResolveSessionDisplayName(IAudioSessionControl* ctrl, int pid, bool isSystemSounds)
    {
        if (isSystemSounds)
        {
            return "System Sounds";
        }
        var raw = ReadSessionDisplayNameRaw(ctrl);
        if (!string.IsNullOrWhiteSpace(raw) && !raw.StartsWith('@'))
        {
            return raw.Trim();
        }
        if (pid > 0)
        {
            try
            {
                using var proc = Process.GetProcessById(pid);
                if (!string.IsNullOrWhiteSpace(proc.ProcessName))
                {
                    return proc.ProcessName;
                }
            }
            catch
            {
                // Process may have exited.
            }
        }
        return "Application";
    }

    internal static string? ReadDeviceId(IMMDevice* device)
    {
        PWSTR ptr = default;
        try
        {
            device->GetId(&ptr);
            return ptr.Value != null ? ptr.ToString() : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            if (ptr.Value != null)
            {
                PInvoke.CoTaskMemFree(ptr.Value);
            }
        }
    }

    private static string? ReadSessionInstanceId(IAudioSessionControl2* ctrl2)
    {
        PWSTR ptr = default;
        try
        {
            ctrl2->GetSessionInstanceIdentifier(&ptr);
            return ptr.Value != null ? ptr.ToString() : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            if (ptr.Value != null)
            {
                PInvoke.CoTaskMemFree(ptr.Value);
            }
        }
    }

    private static string? ReadSessionDisplayNameRaw(IAudioSessionControl* ctrl)
    {
        PWSTR ptr = default;
        try
        {
            ctrl->GetDisplayName(&ptr);
            return ptr.Value != null ? ptr.ToString() : null;
        }
        catch
        {
            return null;
        }
        finally
        {
            if (ptr.Value != null)
            {
                PInvoke.CoTaskMemFree(ptr.Value);
            }
        }
    }
}
