using Flash.App.Update;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Launcher;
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
    private bool _releasedCoreForDowngrade;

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
        _updater.BeforeInstallAsync = PrepareForUpdateInstallAsync;
        _updater.Changed += OnUpdateState;
        // Packaged Microsoft Store builds delegate updates to Microsoft Store (Policy 10.2.7);
        // developer registrations (just win-app) still check when asked in Settings, never on their own.
        if (!running.Development && !running.StoreManaged)
        {
            _updater.Start();
        }
        AppLog.Info($"updater ready channel={ReleaseChannels.Name(BuildChannel)} signed={running.Signed} store={running.StoreManaged} polling={!running.Development && !running.StoreManaged}");
    }

    private void SwitchToNightlyToRecover()
    {
        if (_updater is { } updater && !updater.IsStoreManaged)
        {
            if (updater.SelectedTrack == ReleaseChannel.Nightly)
            {
                updater.CheckNow();
            }
            else
            {
                updater.SetSelectedTrack(ReleaseChannel.Nightly, triggerCheck: true);
            }
            return;
        }
        _ = ShellOpen(ReleaseChannels.ReleasesPage(ReleaseChannel.Nightly).AbsoluteUri);
    }

    private async Task<BeforeInstallOutcome> PrepareForUpdateInstallAsync(ReadyUpdate update)
    {
        var targetSchema = update.TargetSchemaVersion ?? UpdateService.FallbackSchemaVersion(update.Version);
        if (targetSchema is not { } target)
        {
            return BeforeInstallOutcome.Proceed;
        }
        uint localSchema;
        try
        {
            localSchema = FlashCore.SchemaVersion().Known;
        }
        catch (Exception e) when (e is FlashException or DllNotFoundException)
        {
            return BeforeInstallOutcome.Proceed;
        }
        if (target >= localSchema)
        {
            return BeforeInstallOutcome.Proceed;
        }
        if (_settings?.RootElement.XamlRoot is not { } xamlRoot)
        {
            return BeforeInstallOutcome.Failed("Open Flash Settings to confirm database downgrade.");
        }
        var dialog = new Microsoft.UI.Xaml.Controls.ContentDialog
        {
            XamlRoot = xamlRoot,
            RequestedTheme = Look.ThemeApplier.ElementTheme,
            Title = $"Downgrade database for {update.Label}?",
            Content = "Flash will save an automatic backup of your current database before rolling back Nightly-only tables. Your Stable items and settings will be preserved.",
            PrimaryButtonText = "Back Up, Downgrade & Restart",
            CloseButtonText = "Cancel",
            DefaultButton = Microsoft.UI.Xaml.Controls.ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() != Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary)
        {
            return BeforeInstallOutcome.Cancelled;
        }
        if (_core is not null)
        {
            ReleaseCoreHoldersForDowngrade();
        }
        try
        {
            _ = FlashCore.PrepareDowngrade(_paths.Data, target);
            return BeforeInstallOutcome.Proceed;
        }
        catch (FlashException e)
        {
            AppLog.Error($"database downgrade failed kind={e.Kind}");
            var message = $"Could not prepare database for downgrade: {e.Message}";
            _startError = message;
            _model.StartError = message;
            OpenSettingsWindow();
            return BeforeInstallOutcome.Failed(message);
        }
    }

    // Stops every subsystem holding a Core/CoreClient lease before disposing _core so
    // PrepareDowngrade never races with live SQLite connections or leaves dangling callers.
    private void ReleaseCoreHoldersForDowngrade()
    {
        _releasedCoreForDowngrade = true;
        StopFiles();
        CloseSecondaryWindows();
        _actionsPanel?.HidePanel();
        _commandHotkeys?.ReleaseAll();
        _hotkey?.Release();
        ((IQuitSteps)this).StopKeyWatcher();
        StopCapture();
        StopErgonomics();
        StopWidgets();
        DisposeStudio();
        DisposeAi();
        DisposeMcp();
        DisposeSparks();
        DisposeWebPanel();
        _watchers?.Stop();
        _scheduler?.Stop();
        _systemWorker?.Dispose();
        _scanWorker?.Dispose();
        _icons?.Dispose();
        _launcher?.Dispose();
        StopMediaController();
        _mediaSessions?.Dispose();
        _nowPlaying = null;
        _catalog = null;
        _session?.Clear();
        _pluginHostCalls = null;
        if (_window is not null)
        {
            _window.ClipSource = null;
            _window.AfterReset = null;
        }
        _controller?.Hide(HideReason.Action);
        Program.Links.Attach(LinkCore.For(null), this);
        _coreClient?.Detach();
        _coreClient = null;
        _core?.Dispose();
        _core = null;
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
        if (_releasedCoreForDowngrade && state.Phase == UpdatePhase.Failed && _core is null && _settings is null)
        {
            _startError ??= state.Error ?? UpdateText.InstallFailed;
            _model.StartError ??= _startError;
            OpenSettingsWindow();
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
