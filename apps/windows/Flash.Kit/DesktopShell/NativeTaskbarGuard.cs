using System.Globalization;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.DesktopShell;

/// <summary>The Windows taskbar windows (the primary one and one per other monitor) and Explorer's taskbar state;
/// the app hides and shows them, the tests record.</summary>
public interface INativeTaskbarVisibility
{
    /// <summary>Hides every taskbar window; returns how many were found.</summary>
    int Hide();

    /// <summary>Shows every taskbar window; true when the primary one was found and every one shows afterwards.</summary>
    bool Show();

    /// <summary>Explorer's taskbar state (<c>ABM_GETSTATE</c>), or null when its taskbar is not there.</summary>
    uint? ReadState();

    /// <summary>Sets Explorer's taskbar state (<c>ABM_SETSTATE</c>); true when reading it back shows the new
    /// auto-hide bit.</summary>
    bool WriteState(uint state);
}

/// <summary>The bits of Explorer's taskbar state (shellapi.h).</summary>
public static class TaskbarState
{
    /// <summary><c>ABS_AUTOHIDE</c>: the taskbar hides at the edge and gives the work-area strip back.</summary>
    public const uint AutoHide = 0x1;

    /// <summary>Whether a dock that hides the taskbar must turn auto-hide on to get the taskbar's strip released,
    /// for a taskbar that was in <paramref name="prior"/> before (unknown: never touched).</summary>
    public static bool NeedsAutoHide(uint? prior) => prior is { } p && (p & AutoHide) == 0;
}

/// <summary>What the mark remembers: Explorer's taskbar state before the hide, or null when it is not known (a
/// mark from an older build, or a file that cannot be read), in which case the state is never touched.</summary>
public readonly record struct TaskbarMark(uint? PriorState);

/// <summary>The mark that says a taskbar was hidden and not yet given back, written before the hide and removed
/// after a verified show, so a run that died in between is put right by the next start or <c>--restore-taskbar</c>.</summary>
public interface ITaskbarSentinel
{
    /// <summary>The mark, or null when there is none.</summary>
    TaskbarMark? Read();

    /// <summary>Writes the mark; false when it could not be written (the taskbar then stays as it is).</summary>
    bool Write(TaskbarMark mark);

    /// <summary>Removes the mark.</summary>
    void Clear();
}

/// <summary>The mark in memory (tests and the memory-store switch).</summary>
public sealed class InMemoryTaskbarSentinel : ITaskbarSentinel
{
    /// <summary>The mark, or null.</summary>
    public TaskbarMark? Mark { get; set; }

    /// <summary>Whether the mark is set.</summary>
    public bool IsSet => Mark is not null;

    /// <summary>Whether writing fails (a full or read-only disk).</summary>
    public bool FailWrites { get; init; }

    /// <inheritdoc />
    public TaskbarMark? Read() => Mark;

    /// <inheritdoc />
    public bool Write(TaskbarMark mark)
    {
        if (FailWrites)
        {
            return false;
        }
        Mark = mark;
        return true;
    }

    /// <inheritdoc />
    public void Clear() => Mark = null;
}

/// <summary>The mark as a small file in the data folder: a flag, the process id and Explorer's prior taskbar
/// state. A file without the state (an older build) still reads as a mark with an unknown state.</summary>
public sealed class FileTaskbarSentinel(string path) : ITaskbarSentinel
{
    private const string PriorStateKey = "prior_state";

    /// <inheritdoc />
    public TaskbarMark? Read()
    {
        byte[] bytes;
        try
        {
            if (!File.Exists(path))
            {
                return null;
            }
            bytes = File.ReadAllBytes(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // A mark that is there but cannot be read still asks for the taskbar to be shown.
            AppLog.Warn($"taskbar mark not read type={e.GetType().Name}");
            return new TaskbarMark(null);
        }
        return Parse(bytes);
    }

    /// <summary>The mark in <paramref name="json"/>; a broken file is a mark with an unknown state.</summary>
    public static TaskbarMark Parse(ReadOnlySpan<byte> json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json.ToArray());
            if (doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty(PriorStateKey, out var state)
                && state.ValueKind == JsonValueKind.Number
                && state.TryGetUInt32(out var prior))
            {
                return new TaskbarMark(prior);
            }
        }
        catch (JsonException)
        {
            AppLog.Warn("taskbar mark unreadable; the taskbar state is left as it is");
        }
        return new TaskbarMark(null);
    }

    /// <inheritdoc />
    public bool Write(TaskbarMark mark)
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
                if (mark.PriorState is { } prior)
                {
                    writer.WriteNumber(PriorStateKey, prior);
                }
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
/// Hides the Windows taskbar for the dock, releases its work-area strip and always gives both back. The mark,
/// holding Explorer's state from before, is written before the first hide (no mark, no hide). A taskbar that was
/// not auto-hiding is switched to auto-hide so Explorer stops reserving its strip, then hidden. Giving back sets
/// the remembered state, shows every taskbar window and removes the mark only when both worked, so a failed
/// restore is tried again at the next start. The state is read once per hide: a later read would see the dock's
/// own auto-hide. A mark left by a run that died is the authority on the user's state. Every entry point is
/// idempotent and safe from any thread, so the switch, quit, process exit, an unhandled exception and the end of
/// the session can all call it.
/// </summary>
public sealed class NativeTaskbarGuard(INativeTaskbarVisibility taskbar, ITaskbarSentinel sentinel)
{
    private readonly object _gate = new();
    private bool _hidden;
    private uint? _prior;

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
                // A mark from a run that died knows the user's state; the live one may be that run's auto-hide.
                var prior = sentinel.Read() is { PriorState: { } kept } ? kept : taskbar.ReadState();
                if (!sentinel.Write(new TaskbarMark(prior)))
                {
                    AppLog.Warn("taskbar left shown: its restore mark could not be written");
                    return false;
                }
                _prior = prior;
                _hidden = true;
                AppLog.Info(string.Create(CultureInfo.InvariantCulture, $"taskbar hidden prior_known={prior is not null}"));
            }
            if (TaskbarState.NeedsAutoHide(_prior) && taskbar.ReadState() is { } now && (now & TaskbarState.AutoHide) == 0
                && !taskbar.WriteState(_prior!.Value | TaskbarState.AutoHide))
            {
                AppLog.Warn("taskbar strip not released: auto-hide could not be set");
            }
            if (taskbar.Hide() == 0)
            {
                AppLog.Warn("taskbar not found to hide");
            }
            return true;
        }
    }

    /// <summary>Gives the taskbar back and removes the mark; does nothing when neither this run nor an earlier one hid it.</summary>
    public void Restore()
    {
        lock (_gate)
        {
            TaskbarMark? mark = _hidden ? new TaskbarMark(_prior) : sentinel.Read();
            if (mark is { } m)
            {
                _ = PutBack(m, "taskbar restored");
            }
        }
    }

    /// <summary>Gives back a taskbar an earlier run left hidden (its mark is still there); returns whether it did.</summary>
    public bool RecoverStale()
    {
        lock (_gate)
        {
            return !_hidden && sentinel.Read() is { } mark && PutBack(mark, "taskbar restored after an unclean exit");
        }
    }

    /// <summary>The explicit way out (<c>--restore-taskbar</c> or <c>--restore-shell</c>): shows the taskbar whether
    /// or not a mark is there, sets the remembered state when a mark knows it, then removes the mark once both
    /// are verified.</summary>
    public void ForceRestore()
    {
        lock (_gate)
        {
            _ = PutBack(sentinel.Read() ?? new TaskbarMark(null), "taskbar restored on request");
        }
    }

    // The state first, so Explorer lays out its strip again before its windows show; the mark goes only when
    // both are verified.
    private bool PutBack(TaskbarMark mark, string done)
    {
        var stateBack = mark.PriorState is not { } prior || taskbar.WriteState(prior);
        var shown = taskbar.Show();
        _hidden = false;
        _prior = null;
        if (stateBack && shown)
        {
            sentinel.Clear();
            AppLog.Info(done);
            return true;
        }
        AppLog.Warn(string.Create(CultureInfo.InvariantCulture, $"taskbar restore incomplete state={stateBack} shown={shown}; its mark is kept"));
        return false;
    }
}
