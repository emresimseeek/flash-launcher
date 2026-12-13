using Flash.Kit.Support;
using Flash.Kit.Update;
using Windows.Management.Deployment;
using Windows.Win32;
using Windows.Win32.System.Recovery;

namespace Flash.App.Update;

/// <summary>
/// Hands a verified update to Windows. An MSIX goes to PackageManager.AddPackageAsync with
/// ForceApplicationShutdown, the in-app update path of the MSIX docs ("Updating packages deployed without an
/// App Installer file"): Windows closes Flash, updates the package and keeps its data. A desktop app is started
/// again only when it registered for restart first (RegisterApplicationRestart, same page), so it does. A zip
/// has no install path for a packaged app and is only shown in File Explorer.
/// </summary>
internal sealed class MsixUpdateInstaller(Func<string, string?> reveal) : IUpdateInstaller
{
    /// <inheritdoc />
    public async Task<string?> InstallAsync(ReadyUpdate update)
    {
        ArgumentNullException.ThrowIfNull(update);
        if (update.Kind == UpdateAssetKind.Zip)
        {
            return reveal(update.FilePath);
        }
        var restart = PInvoke.RegisterApplicationRestart(null, REGISTER_APPLICATION_RESTART_FLAGS.RESTART_NO_CRASH | REGISTER_APPLICATION_RESTART_FLAGS.RESTART_NO_HANG);
        if (restart.Failed)
        {
            AppLog.Warn($"update restart not registered hr=0x{restart.Value:X8}");
        }
        try
        {
            var manager = new PackageManager();
            var result = await manager.AddPackageAsync(new Uri(update.FilePath), null, DeploymentOptions.ForceApplicationShutdown);
            if (result.ExtendedErrorCode is { HResult: < 0 } error)
            {
                AppLog.Warn($"update install refused hr=0x{error.HResult:X8}");
                return UpdateText.InstallFailed;
            }
            return null;
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or UnauthorizedAccessException or ArgumentException or InvalidOperationException)
        {
            AppLog.Warn($"update install failed hr=0x{e.HResult:X8}");
            return UpdateText.InstallFailed;
        }
    }
}
