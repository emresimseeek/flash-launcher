using System.Security.Cryptography;
using Flash.Core;
using Flash.Kit.Secrets;
using Flash.Kit.Support;

namespace Flash.Kit.App;

/// <summary>The core as start-up left it: running, or the reason it is not.</summary>
/// <param name="Core">The running core, or null.</param>
/// <param name="Error">The status line's text when the core did not start, or null.</param>
/// <param name="ErrorKind">The structured error kind when the failure came from the core bridge, or null.</param>
public sealed record CoreStartResult(Flash.Core.Core? Core, string? Error, FlashErrorKind? ErrorKind = null)
{
    /// <summary>The catalog, its watchers and the icon pass run only with a core: without one there is
    /// nothing to give the app list to.</summary>
    public bool StartsCatalog => Core is not null;
}

/// <summary>
/// Starts the one core of the process. A core that cannot start never stops Flash: the tray stays,
/// the default shortcut still opens the panel, and the panel says why nothing can be searched.
/// </summary>
public static class CoreStart
{
    /// <summary>The ABI this app was built against.</summary>
    public const uint ExpectedAbi = 1;

    /// <summary>
    /// Opt-in core features enabled on Windows. The web panel stays off: the app has no panel to show a
    /// page in, and with the flag off the core sends its links to the default browser instead.
    /// </summary>
    public const CoreFeatures DefaultFeatures =
        CoreFeatures.RowControls
        | CoreFeatures.CalculatorHistory
        | CoreFeatures.DevTools
        | CoreFeatures.SnippetTemplates
        | CoreFeatures.SnippetExpansionModes
        | CoreFeatures.TertiaryKey
        | CoreFeatures.ClipActions
        | CoreFeatures.Fallbacks
        | CoreFeatures.SeedWebSearches
        | CoreFeatures.AppActions
        | CoreFeatures.FileActions
        | CoreFeatures.LinkEntries
        | CoreFeatures.TextRecords
        | CoreFeatures.Arguments
        | CoreFeatures.MediaCommands
        | CoreFeatures.AppCommands
        | CoreFeatures.HiddenFilesCommand
        | CoreFeatures.DarkModeCommand
        | CoreFeatures.SettingsPanes
        | CoreFeatures.Rates
        | CoreFeatures.ClipTools
        | CoreFeatures.QrCodes
        | CoreFeatures.QrDecode
        | CoreFeatures.Windows
        | CoreFeatures.WindowLayouts
        | CoreFeatures.OpenWindows
        | CoreFeatures.MenuItems
        | CoreFeatures.Processes
        | CoreFeatures.AudioDevices
        | CoreFeatures.Timers
        | CoreFeatures.SelectedText
        | CoreFeatures.Monitor
        | CoreFeatures.IpAddresses
        | CoreFeatures.Bluetooth
        | CoreFeatures.Wifi
        | CoreFeatures.ColorPicker
        | CoreFeatures.Integrations
        | CoreFeatures.Shell
        | CoreFeatures.Terminals
        | CoreFeatures.Packages
        | CoreFeatures.OnePassword
        | CoreFeatures.Bitwarden
        | CoreFeatures.FileSelection
        | CoreFeatures.FrontTab
        | CoreFeatures.NowPlaying
        | CoreFeatures.Browsers
        | CoreFeatures.Screenshots
        | CoreFeatures.Capture
        | CoreFeatures.Calendar
        | CoreFeatures.Store
        | CoreFeatures.PluginViews
        | CoreFeatures.PluginMenuBar
        | CoreFeatures.CreatePlugin
        | CoreFeatures.Sync
        | CoreFeatures.PluginSecrets
        | CoreFeatures.PluginOAuth
        | CoreFeatures.TextInImages
        | CoreFeatures.WebPanel;

    /// <summary>Extension opt-in core features enabled on Windows.</summary>
    public const CoreFeatures2 DefaultFeatures2 =
        CoreFeatures2.Emoji
        | CoreFeatures2.SmallWins
        | CoreFeatures2.Notes
        | CoreFeatures2.Pack16A
        | CoreFeatures2.Pack16B
        | CoreFeatures2.PluginCoreCaps
        | CoreFeatures2.PluginCommands
        | CoreFeatures2.Pack16C
        | CoreFeatures2.Pack16D
        | CoreFeatures2.Pack16E
        | CoreFeatures2.PluginRichUi
        | CoreFeatures2.PluginVisuals
        | CoreFeatures2.Pack16F
        | CoreFeatures2.Pack16G
        | CoreFeatures2.Pack36A
        | CoreFeatures2.Pack36B
        | CoreFeatures2.Pack36C
        | CoreFeatures2.Pack30A
        | CoreFeatures2.Pack36D
        | CoreFeatures2.Pack36E
        | CoreFeatures2.Pack30B
        | CoreFeatures2.Pack36F
        | CoreFeatures2.Pack30C
        | CoreFeatures2.Pack30D
        | CoreFeatures2.HostTools
        | CoreFeatures2.Agents;

    /// <summary>The sandbox helper's folder beside the app; the CLI shares it so neither collides with Flash.exe.</summary>
    public const string HelperFolder = "helpers";

    /// <summary>The sandbox helper's file name on Windows.</summary>
    public const string BoxHelperFile = "flash-box.exe";

    /// <summary>The CLI helper's file name on Windows (used by the Browser Extension Native Messaging host).</summary>
    public const string CliHelperFile = "flash.exe";

    /// <summary>The shell helper's file name on Windows (dock, top surfaces and the native taskbar).</summary>
    public const string ShellHelperFile = "flash-shell.exe";

    /// <summary>
    /// The packaged sandbox helper under <paramref name="appDir"/>, as the absolute path the core requires, or
    /// null when it is not there: a build without it still starts, with sandboxed plugins reporting no box.
    /// </summary>
    public static string? ResolveBoxHelper(string appDir, Func<string, bool>? exists = null) =>
        ResolveHelper(appDir, BoxHelperFile, exists);

    /// <summary>
    /// The packaged CLI helper (<c>helpers\flash.exe</c>) under <paramref name="appDir"/>, or null when missing.
    /// </summary>
    public static string? ResolveCliHelper(string appDir, Func<string, bool>? exists = null) =>
        ResolveHelper(appDir, CliHelperFile, exists);

    /// <summary>
    /// The packaged shell helper (<c>helpers\flash-shell.exe</c>) under <paramref name="appDir"/>, or null when missing:
    /// a build without it keeps the in-process dock and top bar.
    /// </summary>
    public static string? ResolveShellHelper(string appDir, Func<string, bool>? exists = null) =>
        ResolveHelper(appDir, ShellHelperFile, exists);

    private static string? ResolveHelper(string appDir, string fileName, Func<string, bool>? exists)
    {
        if (string.IsNullOrEmpty(appDir))
        {
            return null;
        }
        var path = Path.GetFullPath(Path.Combine(appDir, HelperFolder, fileName));
        return (exists ?? File.Exists)(path) ? path : null;
    }

    /// <summary>The launcher shortcut's default as the core writes it, used when there is no core to ask.</summary>
    public const string DefaultHotkeySetting = "\"alt+Space\"";

    /// <summary>
    /// Checks the ABI and creates the core on <paramref name="dataDir"/>, keeping its secrets and the
    /// plugins' secret settings in <paramref name="secrets"/>. <paramref name="boxHelper"/> is the sandbox
    /// helper from <see cref="ResolveBoxHelper"/>; null leaves sandboxed plugins without one.
    /// </summary>
    public static CoreStartResult Open(string dataDir, Action<FlashEvent> onEvent, SynchronizationContext? context, SecretVault secrets, string? boxHelper = null)
    {
        try
        {
            var abi = FlashCore.AbiVersion();
            if (abi != ExpectedAbi)
            {
                AppLog.Error("core version mismatch");
                return new(null, "Flash and its core do not match; reinstall Flash");
            }
            var randomKey = RandomNumberGenerator.GetBytes(32);
            var answers = new SecretAnswers(secrets.Plugins);
            var core = new Flash.Core.Core(new CoreConfig
            {
                DataDir = dataDir,
                OnEvent = e =>
                {
                    if (e is PluginSecretsWantedEvent wanted)
                    {
                        answers.Want(wanted.Plugin);
                    }
                    onEvent(e);
                },
                Context = context,
                Features = DefaultFeatures,
                RandomKey = randomKey,
                Features2 = DefaultFeatures2,
                HostServices = secrets.Host,
                BoxHelper = boxHelper,
            });
            answers.Attach(new CoreClient(core));
            return new(core, null);
        }
        catch (FlashException e)
        {
            AppLog.Error($"core failed to start kind={e.Kind}");
            return new(null, e.Kind == FlashErrorKind.DatabaseTooNew
                ? "flash.db was written by a newer Flash; it was left untouched"
                : $"Flash could not start: {e.Message}", e.Kind);
        }
        catch (DllNotFoundException)
        {
            return new(null, "Flash could not start: its core is missing; reinstall Flash");
        }
    }

    /// <summary>The launcher shortcut setting: the core's, or the default when there is no core or it
    /// cannot be read.</summary>
    public static string HotkeySetting(Flash.Core.Core? core)
    {
        if (core is null)
        {
            return DefaultHotkeySetting;
        }
        try
        {
            return core.GetSetting("commands.launcher_hotkey");
        }
        catch (FlashException e)
        {
            AppLog.Error($"hotkey setting not read kind={e.Kind}");
            return DefaultHotkeySetting;
        }
    }
}
