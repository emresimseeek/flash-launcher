using Flash.App.Update;
using Flash.Kit.Actions;
using Flash.Kit.Support;
using Flash.Kit.Update;
using Windows.ApplicationModel;

namespace Flash.App;

/// <summary>The auto-updater: built for a packaged run, polling only in an installed (not developer-registered)
/// package, shown in Settings, General and as a quiet line on the launcher's empty home.</summary>
public partial class App
{
    private UpdateService? _updater;
    private HttpUpdateTransport? _updateTransport;

    // The channel is fixed when the app is built: FLASH_RELEASE_CHANNEL=nightly defines FLASH_NIGHTLY.
#if FLASH_NIGHTLY
    private const ReleaseChannel BuildChannel = ReleaseChannel.Nightly;
#else
    private const ReleaseChannel BuildChannel = ReleaseChannel.Stable;
#endif

    private void StartUpdater()
    {
        // A test launch never reaches the network, and an unpackaged run has no package to update.
        if (Program.Switches.IsTestLaunch || _appState is null || _timers is null || RunningPackage() is not { } running)
        {
            return;
        }
        var env = new UpdateEnvironment(BuildChannel, running.Identity, running.Signed, Path.Combine(_paths.Cache, "updates"), IsStoreManaged: running.StoreManaged);
        _updateTransport = new HttpUpdateTransport(env.UserAgent);
        _updater = new UpdateService(env, _updateTransport, new Win32UpdateTrust(), new MsixUpdateInstaller(RevealUpdate), _appState, _timers);
        _updater.Changed += OnUpdateState;
        // Packaged Microsoft Store builds delegate updates to Microsoft Store (Policy 10.2.7);
        // developer registrations (just win-app) still check when asked in Settings, never on their own.
        if (!running.Development && !running.StoreManaged)
        {
            _updater.Start();
        }
        AppLog.Info($"updater ready channel={ReleaseChannels.Name(BuildChannel)} signed={running.Signed} store={running.StoreManaged} polling={!running.Development && !running.StoreManaged}");
    }

    private void StopUpdater()
    {
        _updater?.Stop();
        _updateTransport?.Dispose();
        _updateTransport = null;
    }

    private void OnUpdateState(UpdateState state)
    {
        if (_quitting)
        {
            return;
        }
        var notice = state.Notice;
        if (_model.UpdateNotice != notice)
        {
            _model.UpdateNotice = notice;
            _window?.StatusChanged();
        }
    }

    private string? RevealUpdate(string path) => ((IActionPerformers)this).RevealFile(path);

    // The running package's identity, whether it is signed (any signature kind but none), whether it is a
    // loose-file developer registration, and whether it was installed from the Microsoft Store; null when Flash
    // runs without package identity.
    private static (PackageIdentity Identity, bool Signed, bool Development, bool StoreManaged)? RunningPackage()
    {
        try
        {
            var package = Package.Current;
            var id = package.Id;
            var v = id.Version;
            var arch = id.Architecture switch
            {
                Windows.System.ProcessorArchitecture.X64 => "x64",
                Windows.System.ProcessorArchitecture.Arm64 => "arm64",
                Windows.System.ProcessorArchitecture.X86 => "x86",
                Windows.System.ProcessorArchitecture.Neutral => "neutral",
                _ => "unknown",
            };
            var identity = new PackageIdentity(id.Name, id.Publisher, new Version(v.Major, v.Minor, v.Build, v.Revision), arch);
            return (identity, package.SignatureKind != PackageSignatureKind.None, package.IsDevelopmentMode, package.SignatureKind == PackageSignatureKind.Store);
        }
        catch (InvalidOperationException)
        {
            return null;
        }
    }
}
