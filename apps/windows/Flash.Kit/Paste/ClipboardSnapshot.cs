namespace Flash.Kit.Paste;

/// <summary>Why the clipboard before a temporary paste was not saved.</summary>
public enum CannotSave
{
    /// <summary>Saved.</summary>
    None,
    /// <summary>A format whose data is not plain bytes and has no byte conversion.</summary>
    Unsavable,
    /// <summary>The formats together pass the size cap.</summary>
    TooBig,
    /// <summary>The clipboard owner does not respond, so a delayed render would hang.</summary>
    HungOwner,
    /// <summary>The time bound passed between formats.</summary>
    Slow,
}

/// <summary>One saved format.</summary>
public sealed record SavedFormat(uint Format, byte[] Data);

/// <summary>
/// The clipboard as it was before a temporary paste, in memory only and never logged. The system
/// converts between members of a family on request and lists the original first, so only the first
/// member of each family is kept: writing the others back would turn a conversion into an original.
/// </summary>
public sealed class ClipboardSnapshot
{
    /// <summary>The size cap for one save.</summary>
    public const long MaxBytes = 50L << 20;

    /// <summary>The wall-time bound, checked between formats (one delayed render cannot be cut short).</summary>
    public static readonly TimeSpan TimeBound = TimeSpan.FromMilliseconds(250);

    private ClipboardSnapshot(IReadOnlyList<SavedFormat> formats, bool marked)
    {
        Formats = formats;
        Marked = marked;
    }

    /// <summary>The saved formats in the clipboard's order.</summary>
    public IReadOnlyList<SavedFormat> Formats { get; }

    /// <summary>Whether a password manager marked it private and it is not Flash's own earlier restore:
    /// such a save is never written back, so the manager's own timed clear still finds its copy.</summary>
    public bool Marked { get; }

    /// <summary>The total size in bytes.</summary>
    public long Size => Formats.Sum(f => (long)f.Data.Length);

    private static int Family(uint format) => format switch
    {
        StandardFormats.Text or StandardFormats.OemText or StandardFormats.UnicodeText => 1,
        StandardFormats.Bitmap or StandardFormats.Dib or StandardFormats.DibV5 => 2,
        StandardFormats.MetafilePict or StandardFormats.EnhMetafile => 3,
        _ => 0,
    };

    /// <summary>Saves the open clipboard; returns the snapshot, or null with the reason.</summary>
    public static ClipboardSnapshot? Take(IClipboardIo io, ClipFormats ids, Func<TimeSpan> clock, out CannotSave reason)
    {
        var started = clock();
        var formats = io.Formats();
        if (formats.Count > 0 && io.OwnerHung())
        {
            reason = CannotSave.HungOwner;
            return null;
        }
        var seenFamilies = new HashSet<int>();
        var hasDib = formats.Any(f => Family(f) == 2);
        var saved = new List<SavedFormat>();
        long total = 0;
        foreach (var format in formats)
        {
            if (clock() - started > TimeBound)
            {
                reason = CannotSave.Slow;
                return null;
            }
            var family = Family(format);
            if (family != 0 && !seenFamilies.Add(family))
            {
                continue;
            }
            uint read;
            if (format == StandardFormats.Palette && hasDib)
            {
                // A palette beside a bitmap is the system's conversion of it.
                continue;
            }
            else if (format == StandardFormats.Bitmap)
            {
                // A GDI bitmap is never bytes; its block conversion is.
                read = StandardFormats.DibV5;
            }
            else if (IsBytes(format))
            {
                read = format;
            }
            else
            {
                reason = CannotSave.Unsavable;
                return null;
            }
            var result = io.Read(read, MaxBytes - total, out var data);
            if (result == FormatRead.TooBig)
            {
                reason = CannotSave.TooBig;
                return null;
            }
            if (result == FormatRead.Missing)
            {
                if (read != format)
                {
                    reason = CannotSave.Unsavable;
                    return null;
                }
                continue;
            }
            total += data.Length;
            saved.Add(new SavedFormat(read, data));
        }
        // The exclusion markers count by their presence: a password manager may put one with no data,
        // or one the system cannot render, and that read comes back missing.
        var own = formats.Contains(ids.Own);
        var marker = formats.Contains(ids.Exclude) || formats.Contains(ids.ViewerIgnore)
            || saved.Any(f => f.Format == ids.History && f.Data.Length >= 4 && BitConverter.ToUInt32(f.Data) == 0);
        reason = CannotSave.None;
        return new ClipboardSnapshot(saved, marker && !own);
    }

    private static bool IsBytes(uint format) => format is StandardFormats.Text or StandardFormats.OemText
        or StandardFormats.UnicodeText or StandardFormats.Dib or StandardFormats.DibV5 or StandardFormats.HDrop
        or StandardFormats.Locale || format >= StandardFormats.RegisteredFirst;
}
