using Flash.Kit.Paste;

namespace Flash.Kit.Clipboard;

/// <summary>Why a copy did not reach the core; the names are the timing line's words.</summary>
public enum SkipReason
{
    /// <summary>Kept.</summary>
    None,
    /// <summary>Flash's own temporary write or restore.</summary>
    Own,
    /// <summary>A "do not record" marker format.</summary>
    Marker,
    /// <summary>The history DWORD says 0.</summary>
    History0,
    /// <summary>The copy came from an ignored app.</summary>
    Ignored,
    /// <summary>Over a size cap.</summary>
    TooBig,
    /// <summary>The clipboard could not be opened or read.</summary>
    Timeout,
}

/// <summary>The registered formats the capture reads besides the markers, each registered once.</summary>
/// <param name="Png">The registered "PNG" format.</param>
/// <param name="Html">"HTML Format", UTF-8 bytes.</param>
/// <param name="Rtf">"Rich Text Format".</param>
public sealed record CaptureFormats(uint Png, uint Html, uint Rtf)
{
    /// <summary>Registers the names through <paramref name="io"/>.</summary>
    public static CaptureFormats Register(IClipboardIo io) =>
        new(io.Register("PNG"), io.Register("HTML Format"), io.Register("Rich Text Format"));
}

/// <summary>
/// The skip rules, in order. The presence checks need no open, so a password manager's marked copy is
/// never read at all; only the history DWORD needs the clipboard open, because its value decides.
/// </summary>
public static class SkipRules
{
    /// <summary>The words of the timing line.</summary>
    public static string Word(SkipReason reason) => reason switch
    {
        SkipReason.Own => "own",
        SkipReason.Marker => "marker",
        SkipReason.History0 => "history0",
        SkipReason.Ignored => "ignored",
        SkipReason.TooBig => "too_big",
        SkipReason.Timeout => "timeout",
        _ => "-",
    };

    /// <summary>Rules 1 and 2: Flash's own sequence numbers, then the marker formats, none opened.</summary>
    public static SkipReason BeforeOpen(IClipboardIo io, ClipFormats ids, OwnWrites own, uint sequence)
    {
        if (own.IsOwn(sequence))
        {
            return SkipReason.Own;
        }
        return io.Has(ids.Own) || io.Has(ids.Exclude) || io.Has(ids.ViewerIgnore) ? SkipReason.Marker : SkipReason.None;
    }

    /// <summary>Rule 3 (the clipboard is open): a history DWORD of 0 skips; a missing or short block keeps.
    /// The cloud DWORD alone never skips: it only stops the sync.</summary>
    public static SkipReason History(IClipboardIo io, ClipFormats ids)
    {
        if (!io.Has(ids.History))
        {
            return SkipReason.None;
        }
        return io.Read(ids.History, 64, out var data) == FormatRead.Read && data.Length >= 4 && BitConverter.ToUInt32(data) == 0
            ? SkipReason.History0
            : SkipReason.None;
    }

    /// <summary>Rule 5: the source identity against the ignored set, ignoring case.</summary>
    public static SkipReason Source(string? identity, IReadOnlySet<string> ignored) =>
        identity is not null && ignored.Contains(identity) ? SkipReason.Ignored : SkipReason.None;

    /// <summary>The ignored set from the setting's list, compared without case.</summary>
    public static IReadOnlySet<string> IgnoredSet(IEnumerable<string> identities) =>
        new HashSet<string>(identities.Where(i => i.Length > 0), StringComparer.OrdinalIgnoreCase);
}
