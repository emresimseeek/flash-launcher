using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Media.Audio;
using Windows.Win32.System.Com;

namespace Flash.App.Display;

/// <summary>
/// Default-device switching. Windows has no public API for it; the Sound control panel and the system's
/// own output picker use the policy configuration object, which is not in the Win32 metadata, so it is
/// called through its vtable here (no runtime COM interop, so NativeAOT keeps it). The CLSID, IID and slot
/// order are the ones Windows 7 through 11 ship, as the open-source EarTrumpet mixer declares them
/// (Interop/MMDeviceAPI/IPolicyConfig.cs, PolicyConfigClient.cs).
/// </summary>
internal sealed unsafe partial class Win32AudioMixerDriver
{
    private static readonly Guid _policyConfigClsid = new("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9");
    private static readonly Guid _policyConfigIid = new("F8679F50-850A-41CF-9C72-430F290290C8");

    // IUnknown (3) + eight methods this file never calls + GetPropertyValue + SetPropertyValue.
    private const int SetDefaultEndpointSlot = 13;
    private const int ReleaseSlot = 2;

    /// <inheritdoc />
    public bool SetDefaultDevice(string deviceId, AudioDeviceFlow flow)
    {
        if (string.IsNullOrWhiteSpace(deviceId))
        {
            return false;
        }
        var clsid = _policyConfigClsid;
        var iid = _policyConfigIid;
        void* policy = null;
        try
        {
            var hr = PInvoke.CoCreateInstance(&clsid, null, CLSCTX.CLSCTX_ALL, &iid, &policy);
            if (hr.Failed || policy == null)
            {
                return false;
            }
            var vtable = *(void***)policy;
            var setDefault = (delegate* unmanaged[Stdcall]<void*, char*, ERole, HRESULT>)vtable[SetDefaultEndpointSlot];
            // The system's own picker moves every role together, so a call or a game follows the switch too.
            fixed (char* id = deviceId)
            {
                foreach (var role in (ReadOnlySpan<ERole>)[ERole.eConsole, ERole.eMultimedia, ERole.eCommunications])
                {
                    if (setDefault(policy, id, role).Failed)
                    {
                        return false;
                    }
                }
            }
            return true;
        }
        catch
        {
            return false;
        }
        finally
        {
            if (policy != null)
            {
                var release = (delegate* unmanaged[Stdcall]<void*, uint>)(*(void***)policy)[ReleaseSlot];
                _ = release(policy);
            }
        }
    }
}
