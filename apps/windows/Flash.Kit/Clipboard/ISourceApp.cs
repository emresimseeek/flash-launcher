namespace Flash.Kit.Clipboard;

/// <summary>The app a copy came from, read when the update arrives (the owner may change after it).</summary>
public interface ISourceApp
{
    /// <summary>The AUMID of a packaged app, the lowercase exe name of another, or null.</summary>
    string? Identity();
}

/// <summary>The process facts the identity is built from; the app reads them from Win32.</summary>
public interface IProcessLookup
{
    /// <summary>The process of the clipboard owner's window, or 0 without an owner.</summary>
    uint OwnerProcess();

    /// <summary>The process of the foreground window, or 0.</summary>
    uint ForegroundProcess();

    /// <summary>The application user model id, or null without package identity.</summary>
    string? Aumid(uint process);

    /// <summary>The exe file name (no folder), or null when the process cannot be opened.</summary>
    string? ExeName(uint process);
}

/// <summary>
/// The copy's source: the clipboard owner's process, or the foreground's when there is no owner. Some
/// packaged apps copy through a shared broker process, whose name would make every such copy look the
/// same, so a broker owner is replaced by the foreground app read at the same moment.
/// </summary>
public sealed class SourceIdentity(IProcessLookup lookup) : ISourceApp
{
    private static readonly HashSet<string> _brokers = new(StringComparer.OrdinalIgnoreCase)
    {
        "runtimebroker.exe",
        "applicationframehost.exe",
    };

    /// <inheritdoc />
    public string? Identity()
    {
        var process = lookup.OwnerProcess();
        if (process == 0)
        {
            process = lookup.ForegroundProcess();
        }
        if (process == 0)
        {
            return null;
        }
        var identity = Of(process);
        if (identity is not null && _brokers.Contains(identity))
        {
            var front = lookup.ForegroundProcess();
            return front == 0 || front == process ? identity : Of(front);
        }
        return identity;
    }

    private string? Of(uint process) => lookup.Aumid(process) ?? lookup.ExeName(process)?.ToLowerInvariant();
}
