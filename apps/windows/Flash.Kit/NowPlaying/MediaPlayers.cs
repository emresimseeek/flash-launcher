using Flash.Kit.Apps;

namespace Flash.Kit.NowPlaying;

/// <summary>One open top-level window and what its process says about itself.</summary>
/// <param name="Token">The window's token, as the window list gives it.</param>
/// <param name="AppId">The process's app id (AUMID) when it is packaged, else null.</param>
/// <param name="ExeName">The process's file name (such as "Spotify.exe"), or null when it could not be read.</param>
public sealed record MediaWindow(string Token, string? AppId, string? ExeName)
{
    /// <summary>The app id the window carries itself (an explicit AUMID set on the window), else null. It
    /// names the app more surely than its process does, so it is matched first.</summary>
    public string? WindowAppId { get; init; }
}

/// <summary>A launch pill on the idle Media Controller.</summary>
/// <param name="AppId">The app id the pill opens.</param>
/// <param name="Title">The pill's text.</param>
public sealed record MediaLauncher(string AppId, string Title);

/// <summary>Where "Show in player" takes the user.</summary>
public abstract record MediaShowTarget
{
    /// <summary>Bring this already open window forward.</summary>
    public sealed record Window(string Token) : MediaShowTarget;

    /// <summary>Open (or activate) this installed app.</summary>
    public sealed record Launch(string AppId) : MediaShowTarget;

    /// <summary>The desktop player runs with no open window (hidden in the notification area): starting it
    /// again would only start a second copy, so the user is told instead.</summary>
    public sealed record Running : MediaShowTarget;

    /// <summary>Nothing on this PC opens the player.</summary>
    public sealed record None : MediaShowTarget;
}

/// <summary>
/// The players the Media Controller can open or bring forward. The media sessions only name the app that plays
/// (its app id, or for some desktop players its file name); they carry no window, process or track link, so the
/// player is found by matching that name against the open windows and the installed apps.
/// </summary>
public static class MediaPlayers
{
    /// <summary>The status line when the player could not be found or opened.</summary>
    public const string NotFoundMessage = "The player could not be opened";

    /// <summary>The status line when the desktop player runs with no window to bring forward.</summary>
    public const string HiddenMessage = "The player is running without an open window";

    // Matched by package name or file name, never by a full app id: the publisher hash and the classic
    // installer's path differ between installs. The system player ships only as a package.
    private static readonly (string PackageName, string? ExeName)[] _known =
    [
        ("SpotifyAB.SpotifyMusic", "Spotify.exe"),
        ("Microsoft.ZuneMusic", null),
    ];

    private const string ExeSuffix = ".exe";

    /// <summary>The idle controller's launch pills: each known player that is installed, at most one per
    /// player, in the Mac's order (the streaming app first, then the system's own player).</summary>
    public static IReadOnlyList<MediaLauncher> Launchers(IEnumerable<AppEntry> installed)
    {
        ArgumentNullException.ThrowIfNull(installed);
        var entries = installed.ToList();
        var pills = new List<MediaLauncher>();
        foreach (var (package, exe) in _known)
        {
            var entry = entries.FirstOrDefault(e => PackageName(e) is { } name && name.Equals(package, StringComparison.OrdinalIgnoreCase))
                ?? (exe is null ? null : entries.FirstOrDefault(e => IsExe(e, exe)));
            if (entry is not null)
            {
                pills.Add(new MediaLauncher(entry.Id, $"Open {entry.Name}"));
            }
        }
        return pills;
    }

    /// <summary>The installed app a media session's <paramref name="sourceId"/> stands for: the app with that
    /// id, or for a file name such as "Spotify.exe" the desktop app whose shortcut points at that file.</summary>
    public static AppEntry? EntryFor(string sourceId, IEnumerable<AppEntry> installed)
    {
        ArgumentNullException.ThrowIfNull(installed);
        if (string.IsNullOrWhiteSpace(sourceId))
        {
            return null;
        }
        var entries = installed.ToList();
        var exact = entries.FirstOrDefault(e => e.Id.Equals(sourceId, StringComparison.OrdinalIgnoreCase));
        if (exact is not null || !IsExeName(sourceId))
        {
            return exact;
        }
        var exe = FileName(sourceId);
        return entries.FirstOrDefault(e => IsExe(e, exe));
    }

    /// <summary>
    /// Where "Show in player" goes for a track from <paramref name="sourceId"/>: the frontmost open window of
    /// that player when one is found, by the app id it or its process carries before its file name. Else a
    /// packaged player is activated (that brings a running one forward); a desktop player that runs with no
    /// window is left alone, since starting it again would only start a second copy; any other installed
    /// player is opened; else nowhere.
    /// </summary>
    /// <param name="sourceId">The session's app id.</param>
    /// <param name="entry">The installed app it stands for, or null.</param>
    /// <param name="windows">The open windows, frontmost first.</param>
    /// <param name="isRunning">Whether a process with this file name (such as "Spotify.exe") runs.</param>
    public static MediaShowTarget ShowTarget(string sourceId, AppEntry? entry, IReadOnlyList<MediaWindow> windows, Func<string, bool> isRunning)
    {
        ArgumentNullException.ThrowIfNull(windows);
        ArgumentNullException.ThrowIfNull(isRunning);
        if (string.IsNullOrWhiteSpace(sourceId))
        {
            return new MediaShowTarget.None();
        }
        var byAppId = windows.FirstOrDefault(w => IsSameId(w.WindowAppId, sourceId))
            ?? windows.FirstOrDefault(w => IsSameId(w.AppId, sourceId));
        var exes = ExeNames(sourceId, entry);
        var window = byAppId ?? windows.FirstOrDefault(w => w.ExeName is { } exe && exes.Contains(exe, StringComparer.OrdinalIgnoreCase));
        if (window is not null)
        {
            return new MediaShowTarget.Window(window.Token);
        }
        if (entry is { Kind: AppKind.Packaged })
        {
            return new MediaShowTarget.Launch(entry.Id);
        }
        if (exes.Any(isRunning))
        {
            return new MediaShowTarget.Running();
        }
        return entry is not null ? new MediaShowTarget.Launch(entry.Id) : new MediaShowTarget.None();
    }

    /// <summary>Where a launch pill for <paramref name="entry"/> takes the user. A packaged player is
    /// activated, which brings a running one forward; a desktop player is found the way "Show in player" finds
    /// it, so one that already runs is never started a second time.</summary>
    /// <param name="entry">The installed player the pill names.</param>
    /// <param name="windows">The open windows, frontmost first.</param>
    /// <param name="isRunning">Whether a process with this file name (such as "Spotify.exe") runs.</param>
    public static MediaShowTarget LaunchTarget(AppEntry entry, IReadOnlyList<MediaWindow> windows, Func<string, bool> isRunning)
    {
        ArgumentNullException.ThrowIfNull(entry);
        return entry.Kind == AppKind.Packaged ? new MediaShowTarget.Launch(entry.Id) : ShowTarget(entry.Id, entry, windows, isRunning);
    }

    private static bool IsSameId(string? id, string sourceId) => id is not null && id.Equals(sourceId, StringComparison.OrdinalIgnoreCase);

    // The package name of a packaged app id: "Name_PublisherHash!App" gives "Name".
    private static string? PackageName(AppEntry entry)
    {
        if (entry.Kind != AppKind.Packaged)
        {
            return null;
        }
        var bang = entry.Id.IndexOf('!', StringComparison.Ordinal);
        var family = bang < 0 ? entry.Id : entry.Id[..bang];
        var underscore = family.LastIndexOf('_');
        return underscore <= 0 ? null : family[..underscore];
    }

    private static List<string> ExeNames(string sourceId, AppEntry? entry)
    {
        var names = new List<string>();
        if (IsExeName(sourceId))
        {
            names.Add(FileName(sourceId));
        }
        if (entry is { Kind: AppKind.Classic, TargetPath: { } target } && IsExeName(target))
        {
            names.Add(FileName(target));
        }
        return names;
    }

    private static bool IsExe(AppEntry entry, string exe) =>
        entry is { Kind: AppKind.Classic, TargetPath: { } target } && FileName(target).Equals(exe, StringComparison.OrdinalIgnoreCase);

    private static bool IsExeName(string value) => value.EndsWith(ExeSuffix, StringComparison.OrdinalIgnoreCase);

    // Both separators: a shortcut target is a Windows path even when the tests run the logic elsewhere.
    private static string FileName(string path)
    {
        var cut = path.LastIndexOfAny(['\\', '/']);
        return cut < 0 ? path : path[(cut + 1)..];
    }
}

/// <summary>The steps the Media Controller takes outside Flash; the app does them for real.</summary>
public interface IMediaHandoff
{
    /// <summary>Hides the panel and brings the window with this token forward.</summary>
    void FocusWindow(string token);

    /// <summary>Opens (or activates) the installed app with this id; the panel hides.</summary>
    void OpenApp(string appId);

    /// <summary>Opens this URI with its default handler; the panel hides once it opened.</summary>
    void OpenUri(string uri);
}

/// <summary>
/// The one way out of Flash for "Show in Player", the launch pills and the Sound settings link. A test launch
/// only records each step and never focuses or opens a real app, whichever switches it runs with.
/// </summary>
/// <param name="real">The app's own steps.</param>
/// <param name="isTestLaunch">Whether this is a test launch.</param>
/// <param name="record">Writes a line to the launch's record.</param>
public sealed class MediaHandoffGate(IMediaHandoff real, bool isTestLaunch, Action<string> record)
{
    /// <summary>The Sound page of Windows Settings, where the user picks the default output device: Windows
    /// lets only the user assign it.</summary>
    public const string SoundSettingsUri = "ms-settings:sound";

    /// <summary>Takes the user to <paramref name="target"/>. The status line when there is nowhere to go,
    /// else null.</summary>
    public string? Show(MediaShowTarget target)
    {
        ArgumentNullException.ThrowIfNull(target);
        var kind = target switch
        {
            MediaShowTarget.Window => "window",
            MediaShowTarget.Launch => "launch",
            MediaShowTarget.Running => "running",
            _ => "none",
        };
        record($"media show target={kind}");
        switch (target)
        {
            case MediaShowTarget.Window window:
                if (!isTestLaunch)
                {
                    real.FocusWindow(window.Token);
                }
                return null;
            case MediaShowTarget.Launch launch:
                if (!isTestLaunch)
                {
                    real.OpenApp(launch.AppId);
                }
                return null;
            case MediaShowTarget.Running:
                return MediaPlayers.HiddenMessage;
            default:
                return MediaPlayers.NotFoundMessage;
        }
    }

    /// <summary>Opens the player a launch pill names.</summary>
    public void Launch(string appId)
    {
        record("media launch");
        if (!isTestLaunch)
        {
            real.OpenApp(appId);
        }
    }

    /// <summary>Opens the Sound settings page.</summary>
    public void OpenSoundSettings()
    {
        record("media sound-settings");
        if (!isTestLaunch)
        {
            real.OpenUri(SoundSettingsUri);
        }
    }
}
