using Flash.App.Platform;
using Flash.Kit.NowPlaying;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Media.Audio;
using Windows.Win32.Media.Audio.Endpoints;
using Windows.Win32.System.Com;

namespace Flash.Kit.Tests;

/// <summary>
/// The output bar's Core Audio callback objects, called through their own v-tables as Core Audio calls them:
/// interface queries, reference counts, the own-context filter and the default-device role filter.
/// </summary>
public sealed unsafe class AudioNotifySinksTests
{
    private static readonly HRESULT _ok = (HRESULT)0;
    private static readonly HRESULT _noInterface = (HRESULT)unchecked((int)0x80004002);
    private static readonly Guid _ownContext = Guid.NewGuid();

    private readonly List<MediaOutputLevel?> _notices = [];

    [Fact]
    public void AVolumeCallbackAnswersItsOwnInterfaceAndIUnknownAndCountsItsReferences()
    {
        var sink = AudioNotifySinks.Volume(_notices.Add, _ownContext);
        var own = IAudioEndpointVolumeCallback.IID_Guid;
        var unknown = IUnknown.IID_Guid;
        var foreign = IMMNotificationClient.IID_Guid;
        void* result = null;

        Assert.Equal(_ok, sink->QueryInterface(&own, &result));
        Assert.True(result == sink);
        Assert.Equal(_ok, sink->QueryInterface(&unknown, &result));
        Assert.True(result == sink);
        result = sink;
        Assert.Equal(_noInterface, sink->QueryInterface(&foreign, &result));
        Assert.True(result == null);

        // Two answered queries took a reference each; the refused one took none.
        Assert.Equal(4u, sink->AddRef());
        Assert.Equal(3u, sink->Release());
        Assert.Equal(2u, sink->Release());
        Assert.Equal(1u, sink->Release());
        Assert.Equal(0u, sink->Release());
    }

    [Fact]
    public void ADeviceClientAnswersItsOwnInterfaceAndIUnknownOnly()
    {
        var sink = AudioNotifySinks.Device(_notices.Add);
        var own = IMMNotificationClient.IID_Guid;
        var foreign = IAudioEndpointVolumeCallback.IID_Guid;
        void* result = null;

        Assert.Equal(_ok, sink->QueryInterface(&own, &result));
        Assert.True(result == sink);
        Assert.Equal(_noInterface, sink->QueryInterface(&foreign, &result));
        Assert.True(result == null);
        Assert.Equal(1u, sink->Release());
        Assert.Equal(0u, sink->Release());
    }

    [Fact]
    public void AVolumeNoticePassesAnotherAppsLevelAndDropsItsOwn()
    {
        var sink = AudioNotifySinks.Volume(_notices.Add, _ownContext);
        try
        {
            var data = new AUDIO_VOLUME_NOTIFICATION_DATA { guidEventContext = _ownContext, bMuted = true, fMasterVolume = 0.25f, nChannels = 1 };
            Assert.Equal(_ok, sink->OnNotify(&data));
            Assert.Empty(_notices);

            // A writer that passes no context arrives with GUID_NULL, and is another app.
            data.guidEventContext = Guid.Empty;
            Assert.Equal(_ok, sink->OnNotify(&data));
            Assert.Equal([new MediaOutputLevel(0.25f, true)], _notices);

            Assert.Equal(_ok, sink->OnNotify(null));
            Assert.Equal([new MediaOutputLevel(0.25f, true), null], _notices);
        }
        finally
        {
            _ = sink->Release();
        }
    }

    [Theory]
    [InlineData((int)EDataFlow.eRender, (int)ERole.eMultimedia, true)]
    [InlineData((int)EDataFlow.eRender, (int)ERole.eConsole, false)]
    [InlineData((int)EDataFlow.eRender, (int)ERole.eCommunications, false)]
    [InlineData((int)EDataFlow.eCapture, (int)ERole.eMultimedia, false)]
    public void OnlyANewDefaultMultimediaOutputReadsTheDeviceAgain(int flow, int role, bool passes)
    {
        var sink = AudioNotifySinks.Device(_notices.Add);
        try
        {
            Assert.Equal(_ok, sink->OnDefaultDeviceChanged((EDataFlow)flow, (ERole)role, default(PCWSTR)));
            Assert.Equal(passes ? 1 : 0, _notices.Count);
            Assert.All(_notices, notice => Assert.Null(notice));
        }
        finally
        {
            _ = sink->Release();
        }
    }

    [Fact]
    public void ARenamedDeviceReadsTheDeviceAgainAndOtherPropertiesDoNot()
    {
        var sink = AudioNotifySinks.Device(_notices.Add);
        try
        {
            var name = PInvoke.PKEY_Device_FriendlyName;
            var other = name with { pid = name.pid + 1 };
            Assert.Equal(_ok, sink->OnPropertyValueChanged(default(PCWSTR), other));
            Assert.Empty(_notices);
            Assert.Equal(_ok, sink->OnPropertyValueChanged(default(PCWSTR), name));
            Assert.Equal([null], _notices);
            Assert.Equal(_ok, sink->OnDeviceAdded(default(PCWSTR)));
            Assert.Equal(_ok, sink->OnDeviceStateChanged(default(PCWSTR), DEVICE_STATE.DEVICE_STATE_UNPLUGGED));
            Assert.Single(_notices);
        }
        finally
        {
            _ = sink->Release();
        }
    }
}
