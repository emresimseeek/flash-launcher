using System.Globalization;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.DesktopShell;

/// <summary>The Windows taskbar windows (the primary one and one per other monitor); the app hides and shows them,
/// the tests record.</summary>
public interface INativeTaskbarVisibility
{
    /// <summary>Hides every taskbar window; returns how many were found.</summary>
    int Hide();

    /// <summary>Shows every taskbar window; returns how many were found.</summary>
    int Show();
}

/// <summary>The mark that says a taskbar was hidden and not yet given back, written before the hide and removed
/// after the show, so a run that died in between is put right by the next start or <c>--restore-taskbar</c>.</summary>
public interface ITaskbarSentinel
{
    /// <summary>Whether the mark is there.</summary>
    bool Exists();

    /// <summary>Writes the mark; false when it could not be written (the taskbar then stays as it is).</summary>
    bool Write();

    /// <summary>Removes the mark.</summary>
    void Clear();
}

/// <summary>The mark in memory (tests and the memory-store switch).</summary>
public sealed class InMemoryTaskbarSentinel : ITaskbarSentinel
{
    /// <summary>Whether the mark is set.</summary>
    public bool IsSet { get; set; }

    /// <summary>Whether writing fails (a full or read-only disk).</summary>
    public bool FailWrites { get; init; }

    /// <inheritdoc />
    public bool Exists() => IsSet;

    /// <inheritdoc />
    public bool Write()
    {
        if (FailWrites)
        {
            return false;
        }
        IsSet = true;
        return true;
    }

    /// <inheritdoc />
    public void Clear() => IsSet = false;
}

/// <summary>The mark as a small file in the data folder (a flag and the process id, nothing else).</summary>
public sealed class FileTaskbarSentinel(string path) : ITaskbarSentinel
{
    /// <inheritdoc />
    public bool Exists()
    {
        try
        {
            return File.Exists(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool Write()
    {
        try
        {
            if (Path.GetDirectoryName(path) is { Length: > 0 } dir)
            {
                _ = Directory.CreateDirectory(dir);
            }
            var temp = path + ".tmp";
            using (var stream = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream))
            {
                writer.WriteStartObject();
                writer.WriteBoolean("taskbar_hidden", true);
                writer.WriteNumber("pid", Environment.ProcessId);
                writer.WriteEndObject();
            }
            File.Move(temp, path, overwrite: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"taskbar mark not written type={e.GetType().Name}");
            return false;
        }
    }

    /// <inheritdoc />
    public void Clear()
    {
        try
        {
            File.Delete(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"taskbar mark not removed type={e.GetType().Name}");
        }
    }
}

/// <summary>
/// Hides the Windows taskbar for the dock and always gives it back. The mark is written before the first hide (no
/// mark, no hide), the taskbar shown before the mark is removed, and <see cref="Restore"/> is idempotent and safe
/// from any thread, so the switch, quit, process exit, an unhandled exception and the end of the session can all
/// call it. A mark found at start means a run died with the taskbar hidden: <see cref="RecoverStale"/> shows it.
/// </summary>
public sealed class NativeTaskbarGuard(INativeTaskbarVisibility taskbar, ITaskbarSentinel sentinel)
{
    private readonly object _gate = new();
    private bool _hidden;

    /// <summary>Whether this run holds the taskbar hidden.</summary>
    public bool IsHidden
    {
        get
        {
            lock (_gate)
            {
                return _hidden;
            }
        }
    }

    /// <summary>Whether the taskbar should be hidden: the dock on with its switch, and never in a test launch.</summary>
    public static bool Wanted(DockSettings settings, bool testLaunch)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return !testLaunch && settings.Enabled && settings.HideNativeTaskbar;
    }

    /// <summary>Hides or restores the taskbar to match <paramref name="hidden"/>.</summary>
    public void Apply(bool hidden)
    {
        if (hidden)
        {
            _ = Hide();
        }
        else
        {
            Restore();
        }
    }

    /// <summary>Hides the taskbar (again, when the shell brought it back); false when the mark could not be written.</summary>
    public bool Hide()
    {
        lock (_gate)
        {
            if (!_hidden)
            {
                if (!sentinel.Write())
                {
                    AppLog.Warn("taskbar left shown: its restore mark could not be written");
                    return false;
                }
                _hidden = true;
                AppLog.Info("taskbar hidden");
            }
            var found = taskbar.Hide();
            if (found == 0)
            {
                AppLog.Warn("taskbar not found to hide");
            }
            return true;
        }
    }

    /// <summary>Shows the taskbar and removes the mark; does nothing when neither this run nor an earlier one hid it.</summary>
    public void Restore()
    {
        lock (_gate)
        {
            if (!_hidden && !sentinel.Exists())
            {
                return;
            }
            var found = taskbar.Show();
            sentinel.Clear();
            _hidden = false;
            AppLog.Info(string.Create(CultureInfo.InvariantCulture, $"taskbar restored windows={found}"));
        }
    }

    /// <summary>Shows a taskbar an earlier run left hidden (its mark is still there); returns whether it did.</summary>
    public bool RecoverStale()
    {
        lock (_gate)
        {
            if (_hidden || !sentinel.Exists())
            {
                return false;
            }
            _ = taskbar.Show();
            sentinel.Clear();
            AppLog.Info("taskbar restored after an unclean exit");
            return true;
        }
    }

    /// <summary>The explicit way out (<c>--restore-taskbar</c> or <c>--restore-shell</c>): shows the taskbar whether
    /// or not a mark is there, then removes the mark.</summary>
    public void ForceRestore()
    {
        lock (_gate)
        {
            _ = taskbar.Show();
            sentinel.Clear();
            _hidden = false;
        }
    }
}
