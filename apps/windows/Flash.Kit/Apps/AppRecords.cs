using System.Text;
using Flash.Core;

namespace Flash.Kit.Apps;

/// <summary>Turns a shell entry into the record the core takes, inside the core's limits.</summary>
public static class AppRecords
{
    /// <summary>The longest name or alternative name, in UTF-8 bytes, the core accepts.</summary>
    public const int MaxTextBytes = 4096;

    /// <summary>The most alternative names one record carries.</summary>
    public const int MaxAltNames = 32;

    /// <summary>The record for <paramref name="entry"/>, or null when its name or id is over the limit.</summary>
    public static AppRecord? From(AppEntry entry, IEnumerable<string>? extraAltNames = null)
    {
        if (!Fits(entry.Name) || !Fits(entry.Id) || entry.Name.Trim().Length == 0)
        {
            return null;
        }
        var candidates = new List<string>();
        // A classic shortcut's target file stem is how people often know the app ("charmap").
        if (entry.Kind == AppKind.Classic && entry.TargetPath is { } target)
        {
            candidates.Add(Path.GetFileNameWithoutExtension(target));
        }
        if (extraAltNames is not null)
        {
            candidates.AddRange(extraAltNames);
        }
        return new AppRecord(entry.Id, entry.Name, AltNames(entry.Name, candidates), entry.Id, entry.Id, entry.ModifiedMs);
    }

    /// <summary>Trimmed, without blanks, the name or repeats (any case), within the byte limit, at most 32.</summary>
    public static IReadOnlyList<string> AltNames(string name, IEnumerable<string> candidates)
    {
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { name.Trim() };
        var result = new List<string>();
        foreach (var raw in candidates)
        {
            var alt = raw.Trim();
            if (alt.Length == 0 || !Fits(alt) || !seen.Add(alt))
            {
                continue;
            }
            result.Add(alt);
            if (result.Count == MaxAltNames)
            {
                break;
            }
        }
        return result;
    }

    private static bool Fits(string text) => Encoding.UTF8.GetByteCount(text) <= MaxTextBytes;
}
