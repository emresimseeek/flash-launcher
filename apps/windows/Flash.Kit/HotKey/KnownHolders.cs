using Flash.Kit.Support;

namespace Flash.Kit.HotKey;

/// <summary>An app that registers a combo out of the box, so Flash can say who it shares a shortcut with.</summary>
/// <param name="Entry">A short id for the "shown once" key; never logged with a name or combo.</param>
/// <param name="DisplayName">The name the note uses.</param>
/// <param name="AumidPrefixes">App id prefixes, compared without case like the catalog's ids.</param>
/// <param name="NamePrefix">The catalog name the app is listed under (a prefix, as versions append to it).</param>
/// <param name="Combos">The defaults, in the core's combo grammar.</param>
public sealed record KnownHolder(string Entry, string DisplayName, IReadOnlyList<string> AumidPrefixes, string NamePrefix, IReadOnlyList<string> Combos)
{
    /// <summary>Whether the installed app (<paramref name="id"/>, <paramref name="name"/>) is this holder.</summary>
    public bool Matches(string id, string name) =>
        AumidPrefixes.Any(p => id.StartsWith(p, StringComparison.OrdinalIgnoreCase))
        || name.StartsWith(NamePrefix, StringComparison.OrdinalIgnoreCase);
}

/// <summary>One note: its text and the key that records it as shown.</summary>
public sealed record KnownHolderNote(string Text, string StoreKey);

/// <summary>
/// The apps known to hold a launcher combo by default. RegisterHotKey reports a conflict only to the
/// second app that asks, so when Flash got the combo first the other app is the one left silent; a
/// note tells the user once per app and combo.
/// </summary>
public static class KnownHolders
{
    /// <summary>Every default is quoted from the vendor's own page; the order decides which app a note
    /// names when several are installed.</summary>
    public static IReadOnlyList<KnownHolder> Table { get; } =
    [
        // learn.microsoft.com/windows/powertoys/run, General keyboard shortcuts: "Alt+Space (default) |
        // Show or hide PowerToys Run". Run is part of the PowerToys app, which Start lists as PowerToys.
        new("powertoys-run", "PowerToys Run", [], "PowerToys", ["alt+Space"]),
    ];

    /// <summary>
    /// The note for the registered <paramref name="combo"/>, given the installed apps (id, name), or
    /// null when none of them uses it by default or the note was shown before.
    /// </summary>
    public static KnownHolderNote? Note(Combo combo, IEnumerable<(string Id, string Name)> installed, IKeyValueStore shown, IReadOnlyList<KnownHolder>? table = null)
    {
        var apps = installed.ToList();
        foreach (var holder in table ?? Table)
        {
            var uses = holder.Combos.Any(text => Combo.Parse(text) is { } other && other.Code == combo.Code && other.Modifiers == combo.Modifiers);
            if (!uses || !apps.Any(a => holder.Matches(a.Id, a.Name)))
            {
                continue;
            }
            var key = $"knownHotkeyNote.{holder.Entry}.{combo.Code}.{(uint)combo.Modifiers}";
            if (shown.Get(key) is not null)
            {
                continue;
            }
            return new($"{holder.DisplayName} also uses {combo.Display}. Choose another shortcut in one of them.", key);
        }
        return null;
    }

    /// <summary>Records <paramref name="note"/> as shown, so it never comes back for this app and combo.</summary>
    public static void MarkShown(KnownHolderNote note, IKeyValueStore shown) => shown.Set(note.StoreKey, "shown");
}
