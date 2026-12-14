namespace Flash.Kit.Support;

/// <summary>The switches a launch can carry. The test switches count only next to a timing file, so a
/// normal launch can never turn them on by accident.</summary>
public sealed record LaunchSwitches
{
    /// <summary>--data-dir: replaces the package's data folder.</summary>
    public string? DataDir { get; init; }

    /// <summary>--cache-dir: replaces the package's cache folder.</summary>
    public string? CacheDir { get; init; }

    /// <summary>--timing-file: the file the timing lines go to; its presence is timing mode.</summary>
    public string? TimingFile { get; init; }

    /// <summary>--settings-store memory.</summary>
    public bool SettingsInMemory { get; init; }

    /// <summary>--system-runner record.</summary>
    public bool RecordSystemCommands { get; init; }

    /// <summary>--last-seen-version.</summary>
    public string? LastSeenVersion { get; init; }

    /// <summary>--release-notes.</summary>
    public string? ReleaseNotes { get; init; }

    /// <summary>--no-login-item.</summary>
    public bool NoLoginItem { get; init; }

    /// <summary>--probe-pasteboard.</summary>
    public bool ProbePasteboard { get; init; }

    /// <summary>--probe-startup-task: reads the login task's state, and only from Disabled turns it on and
    /// off again, writing the states to the timing file.</summary>
    public bool ProbeStartupTask { get; init; }

    /// <summary>
    /// --probe-startup-state read|off: writes the login task's state; "off" also turns an Enabled task
    /// off. The harness asks for "off" only after its own enable probe was cut short, so a task the
    /// owner turned on is never touched. Never beside the fake login item, like the enable probe.
    /// </summary>
    public string? ProbeStartupState { get; init; }

    /// <summary>--probe-media-sessions: reads the system's media sessions once and writes how many there
    /// are and the HRESULT to the timing file; it sends no command.</summary>
    public bool ProbeMediaSessions { get; init; }

    /// <summary>--watchers off: no clipboard listener and no key watcher.</summary>
    public bool WatchersOff { get; init; }

    /// <summary>--welcome show: the welcome window may show in timing mode.</summary>
    public bool WelcomeShow { get; init; }

    /// <summary>--settings show: the settings window opens once the start settled, in timing mode only, so a
    /// test can drive it through UI Automation without a key.</summary>
    public bool SettingsShow { get; init; }

    /// <summary>--probe-expect-keys: the expected text of the key watcher's match mode.</summary>
    public string? ProbeExpectKeys { get; init; }

    /// <summary>--probe-stall-keys: milliseconds the key thread waits per key.</summary>
    public int ProbeStallKeys { get; init; }

    /// <summary>--files off: no watch plan and no scan.</summary>
    public bool FilesOff { get; init; }

    /// <summary>--index-helper off: never talk to a fast indexing service.</summary>
    public bool IndexHelperOff { get; init; }

    /// <summary>--probe-files-buffer: the watch buffer in bytes for every folder, or 0 for the plan's own.</summary>
    public int ProbeFilesBuffer { get; init; }

    /// <summary>
    /// A test launch: a timing file was named, whether or not it could be opened. The safety switches
    /// key off this alone, so a timing file that failed to open can never reach the owner's login task,
    /// settings store or the live command runner.
    /// </summary>
    public bool IsTestLaunch => TimingFile is not null;

    /// <summary>The settings and app-state stores live in memory only.</summary>
    public bool MemoryStores => IsTestLaunch && SettingsInMemory;

    /// <summary>Removes any screen strip a top bar of an earlier run still reserves, then exits (<c>--restore-shell</c>).
    /// Read in every launch, not only test ones: it is the way out after a crash.</summary>
    public bool RestoreShell { get; init; }

    /// <summary>Shows a Windows taskbar the dock of an earlier run left hidden, then exits (<c>--restore-taskbar</c>).
    /// Read in every launch, like <see cref="RestoreShell"/>, which restores the taskbar too.</summary>
    public bool RestoreTaskbar { get; init; }

    /// <summary>Whether this launch only restores the taskbar (either way-out switch).</summary>
    public bool RestoresTaskbar => RestoreTaskbar || RestoreShell;

    /// <summary>The login item is the fake, never the package's StartupTask.</summary>
    public bool FakeLoginItem => IsTestLaunch && NoLoginItem;

    /// <summary>The three safety switches as passed, for the ready line: a test run checks them before
    /// its first step, so a launch that dropped one fails instead of running.</summary>
    public string SafetyFields() =>
        $"runner={(RecordSystemCommands ? "record" : "unset")} settings_store={(SettingsInMemory ? "memory" : "unset")} login_item={(NoLoginItem ? "fake" : "unset")}";
}

/// <summary>Turns the activation's argument string into switches.</summary>
public static class LaunchArguments
{
    /// <summary>Splits on runs of spaces; a double-quoted run keeps its spaces and loses its quotes. There
    /// are no escapes: the test harness refuses paths that contain a quote.</summary>
    public static IReadOnlyList<string> Split(string? text)
    {
        var parts = new List<string>();
        if (string.IsNullOrEmpty(text))
        {
            return parts;
        }
        var current = new System.Text.StringBuilder();
        var quoted = false;
        var any = false;
        foreach (var c in text)
        {
            if (c == '"')
            {
                quoted = !quoted;
                any = true;
            }
            else if (c == ' ' && !quoted)
            {
                if (any)
                {
                    parts.Add(current.ToString());
                    current.Clear();
                    any = false;
                }
            }
            else
            {
                current.Append(c);
                any = true;
            }
        }
        if (any)
        {
            parts.Add(current.ToString());
        }
        return parts;
    }

    /// <summary>The switches in <paramref name="args"/>; unknown arguments and flags without their value are ignored.</summary>
    public static LaunchSwitches Resolve(IReadOnlyList<string> args)
    {
        string? Value(string flag)
        {
            for (var i = 0; i < args.Count - 1; i++)
            {
                if (args[i] == flag && !args[i + 1].StartsWith("--", StringComparison.Ordinal))
                {
                    return args[i + 1];
                }
            }
            return null;
        }
        bool Has(string flag) => args.Contains(flag);

        var timing = Value("--timing-file");
        var switches = new LaunchSwitches { DataDir = Value("--data-dir"), CacheDir = Value("--cache-dir"), TimingFile = timing, RestoreShell = Has("--restore-shell"), RestoreTaskbar = Has("--restore-taskbar") };
        if (timing is null)
        {
            return switches;
        }
        return switches with
        {
            SettingsInMemory = Value("--settings-store") == "memory",
            RecordSystemCommands = Value("--system-runner") == "record",
            LastSeenVersion = Value("--last-seen-version"),
            ReleaseNotes = Value("--release-notes"),
            NoLoginItem = Has("--no-login-item"),
            ProbePasteboard = Has("--probe-pasteboard"),
            ProbeStartupTask = Has("--probe-startup-task") && !Has("--no-login-item"),
            ProbeStartupState = Value("--probe-startup-state") is "read" or "off" && !Has("--no-login-item") ? Value("--probe-startup-state") : null,
            ProbeMediaSessions = Has("--probe-media-sessions"),
            WatchersOff = Value("--watchers") == "off",
            WelcomeShow = Value("--welcome") == "show",
            SettingsShow = Value("--settings") == "show",
            ProbeExpectKeys = Value("--probe-expect-keys"),
            ProbeStallKeys = int.TryParse(Value("--probe-stall-keys"), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var stall) ? stall : 0,
            FilesOff = Value("--files") == "off",
            IndexHelperOff = Value("--index-helper") == "off",
            ProbeFilesBuffer = int.TryParse(Value("--probe-files-buffer"), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var buffer) ? buffer : 0,
        };
    }

    /// <summary>Splits and resolves in one step.</summary>
    public static LaunchSwitches Parse(string? text) => Resolve(Split(text));
}
