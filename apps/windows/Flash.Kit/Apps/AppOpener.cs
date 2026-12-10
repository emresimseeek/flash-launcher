using Flash.Kit.Support;

namespace Flash.Kit.Apps;

/// <summary>How one open went.</summary>
public enum OpenOutcome
{
    /// <summary>The app was started or brought forward.</summary>
    Opened,
    /// <summary>The launch failed; a rescan checks whether the entry is gone.</summary>
    Failed,
}

/// <summary>
/// Opens an app row (UI thread). Packaged apps are activated by app id, classic ones through the shell's
/// app list. When packaged ids are only recognised by their shape, a failed activation retries once
/// through the shell, and an id that opens that way is classic from then on.
/// </summary>
public sealed class AppOpener(AppCatalog catalog, IAppLauncher launcher, Action rescanNow)
{
    private string? _failedId;

    // Ids whose activation failed and whose retry through the shell has not reported yet: only a shell
    // launch that really worked makes them classic.
    private readonly HashSet<string> _retrying = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The last open's result, for the status line: null after a success or before any open.</summary>
    public OpenStatus? Status { get; private set; }

    /// <summary>The kind of the last launch, and its result, for the timing file.</summary>
    public (AppKind Kind, int Result) Last { get; private set; }

    /// <summary>The last open's packaged activation result, or null when it did not activate; kept even
    /// when the open then went on through the shell, so a failed activation is still on record.</summary>
    public int? LastActivation { get; private set; }

    /// <summary>Opens <paramref name="id"/>. A shell launch reports later through <see cref="ShellDone"/>.</summary>
    public OpenOutcome Open(string id)
    {
        var kind = catalog.Find(id)?.Kind ?? AppKinds.Classify(id, null);
        LastActivation = null;
        var result = kind == AppKind.Packaged ? launcher.ActivatePackaged(id) : launcher.OpenThroughShell(id);
        if (kind == AppKind.Packaged)
        {
            LastActivation = result;
        }
        if (result != 0 && kind == AppKind.Packaged)
        {
            AppLog.Warn($"launch packaged hr=0x{result:X8}, retried through the shell");
            _ = _retrying.Add(id);
            kind = AppKind.Classic;
            result = launcher.OpenThroughShell(id);
            if (result != 0)
            {
                _ = _retrying.Remove(id);
            }
        }
        Last = (kind, result);
        if (result == 0)
        {
            _failedId = null;
            Status = null;
            return OpenOutcome.Opened;
        }
        Failed(id, kind, result);
        return OpenOutcome.Failed;
    }

    /// <summary>
    /// A shell launch that runs off the UI thread finished after <see cref="Open"/> returned. A failure is
    /// handled like a direct one; a success after a failed activation makes the id classic from now on.
    /// </summary>
    public void ShellDone(string id, int result)
    {
        var retried = _retrying.Remove(id);
        if (result != 0)
        {
            Failed(id, AppKind.Classic, result);
            return;
        }
        if (retried)
        {
            catalog.MarkClassic(id);
        }
    }

    /// <summary>A rescan was applied: a failed entry that is no longer listed is reported as gone.</summary>
    public void AfterRescan()
    {
        if (_failedId is { } id && catalog.Find(id) is null)
        {
            Status = OpenStatus.Gone;
            _failedId = null;
        }
    }

    private void Failed(string id, AppKind kind, int result)
    {
        AppLog.Error($"launch failed kind={kind} hr=0x{result:X8}");
        _failedId = id;
        Status = OpenStatus.CouldNotOpen;
        rescanNow();
    }
}

/// <summary>The open problem the status line shows.</summary>
public enum OpenStatus
{
    /// <summary>The launch failed.</summary>
    CouldNotOpen,
    /// <summary>The app vanished.</summary>
    Gone,
}
