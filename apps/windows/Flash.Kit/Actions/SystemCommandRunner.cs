using Flash.Kit.Support;

namespace Flash.Kit.Actions;

/// <summary>The operating system calls behind the system commands; the live one lives in the app.</summary>
public interface ISystemApi
{
    /// <summary>Starts locking the session; 0 or the error number.</summary>
    int LockWorkStation();

    /// <summary>Whether the machine uses the always-on low-power idle (Modern Standby) instead of sleep.</summary>
    bool IsModernStandby();

    /// <summary>Enables the shutdown privilege; the result restores the previous state when disposed.</summary>
    (int Error, IDisposable? Restore) EnableShutdownPrivilege();

    /// <summary>Suspends (never hibernates); 0 or the error number.</summary>
    int Suspend();

    /// <summary>Starts a sign-out, restart or shut down; 0 or the error number.</summary>
    int ExitWindows(uint flags, uint reason);

    /// <summary>Lets the owner window take the foreground, so a dialog it parents is not hidden.</summary>
    void GrantOwnerForeground();

    /// <summary>Empties every Recycle Bin with the given flags; the HRESULT.</summary>
    int EmptyRecycleBin(uint flags);

    /// <summary>Starts the screen saver (UI thread).</summary>
    void StartScreenSaver();

    /// <summary>Turns the displays off (UI thread).</summary>
    void TurnOffDisplays();

    /// <summary>Sends a media control key (volume_up, volume_down, toggle_mute, play_pause, next_track, previous_track).</summary>
    void SendMediaKey(string name)
    {
    }

    /// <summary>Minimizes or restores windows to show the desktop.</summary>
    void ShowDesktop()
    {
    }

    /// <summary>Toggles hidden files in File Explorer; returns an error line or null.</summary>
    string? ToggleHiddenFiles() => null;

    /// <summary>Toggles the system dark/light preference; returns an error line or null.</summary>
    string? ToggleDarkMode() => null;

    /// <summary>Toggles Wi-Fi radio state; returns an error line or null.</summary>
    string? ToggleWifi() => null;
}

/// <summary>
/// The live runner: each command name mapped to its route. Routes that can block run on the worker and
/// report back on the UI thread; the two display routes act for the owner window on the UI thread. The
/// log carries only the name and an error number.
/// </summary>
public sealed class SystemCommandRunner(ISystemApi api, Action<Action> onWorker, Action<Action> onUi) : ISystemCommandRunner
{
    /// <summary>Signs out.</summary>
    public const uint LogOffFlags = 0;

    /// <summary>Restarts.</summary>
    public const uint RebootFlags = 0x00000002;

    /// <summary>Shuts down, powers off, and prepares the next start as a fast one, as the Start menu does
    /// when Fast Startup is on.</summary>
    public const uint ShutDownFlags = 0x00000001 | 0x00000008 | 0x00400000;

    /// <summary>"Other (Planned)": a zero reason is logged as an unplanned shutdown and can delay it.</summary>
    public const uint PlannedReason = 0x80000000;

    /// <summary>Windows' own confirmation dialog is shown.</summary>
    public const uint RecycleBinFlags = 0;

    // What the shell answers for a bin that is already empty.
    private const int AlreadyEmpty = unchecked((int)0x8000FFFF);

    private bool _trashPending;

    /// <inheritdoc />
    public void Run(string name, Action<string?> done)
    {
        switch (name)
        {
            case "screen_saver":
                api.StartScreenSaver();
                done(null);
                break;
            case "sleep_displays":
                api.TurnOffDisplays();
                done(null);
                break;
            case "eject_all":
                // The removable-volume enumeration has not been checked on a machine with a stick in.
                done("Eject All Disks is not available on this PC");
                break;
            case "empty_trash":
                EmptyTrash(done);
                break;
            case "lock":
                Blocking(done, () => Line("Lock", api.LockWorkStation()));
                break;
            case "sleep":
                Sleep(done);
                break;
            case "restart":
                Blocking(done, () => Privileged("Restart", () => api.ExitWindows(RebootFlags, PlannedReason)));
                break;
            case "shut_down":
                Blocking(done, () => Privileged("Shut Down", () => api.ExitWindows(ShutDownFlags, PlannedReason)));
                break;
            case "log_out":
                Blocking(done, () => Line("Sign Out", api.ExitWindows(LogOffFlags, PlannedReason)));
                break;
            case "volume_up" or "volume_down" or "toggle_mute" or "play_pause" or "next_track" or "previous_track":
                api.SendMediaKey(name);
                done(null);
                break;
            case "show_desktop":
                api.ShowDesktop();
                done(null);
                break;
            case "toggle_hidden_files":
                Blocking(done, api.ToggleHiddenFiles);
                break;
            case "toggle_dark_mode":
                Blocking(done, api.ToggleDarkMode);
                break;
            case "wifi_toggle":
                Blocking(done, api.ToggleWifi);
                break;
            default:
                AppLog.Info("system command not known");
                done(null);
                break;
        }
    }

    private void Sleep(Action<string?> done)
    {
        // On a Modern Standby machine a suspend request may hibernate instead, so the display goes off.
        if (api.IsModernStandby())
        {
            api.TurnOffDisplays();
            done(null);
            return;
        }
        Blocking(done, () => Privileged("Sleep", api.Suspend));
    }

    private void EmptyTrash(Action<string?> done)
    {
        if (_trashPending)
        {
            done("Empty Recycle Bin is already waiting for your answer");
            return;
        }
        _trashPending = true;
        api.GrantOwnerForeground();
        onWorker(() =>
        {
            var hr = api.EmptyRecycleBin(RecycleBinFlags);
            onUi(() =>
            {
                _trashPending = false;
                if (hr != 0)
                {
                    AppLog.Info($"system empty_trash hr=0x{hr:X8}");
                }
                done(hr switch
                {
                    0 => null,
                    AlreadyEmpty => "The Recycle Bin is already empty",
                    _ => $"Empty Recycle Bin failed (error 0x{hr:X8})",
                });
            });
        });
    }

    private void Blocking(Action<string?> done, Func<string?> route) =>
        onWorker(() =>
        {
            var line = route();
            onUi(() => done(line));
        });

    private string? Privileged(string title, Func<int> call)
    {
        var (error, restore) = api.EnableShutdownPrivilege();
        if (error != 0)
        {
            return Line(title, error);
        }
        try
        {
            return Line(title, call());
        }
        finally
        {
            restore?.Dispose();
        }
    }

    private static string? Line(string title, int error)
    {
        if (error == 0)
        {
            return null;
        }
        AppLog.Info($"system command failed error={error}");
        return $"{title} failed (error {error})";
    }
}
