namespace Flash.Kit.Settings;

/// <summary>A settings page's model: it reads its values from the core when created, writes each change at
/// once, and reloads when a section it declared changes.</summary>
public interface ISettingsPageModel : IDisposable
{
    /// <summary>Reads every value again (a hand edit of config.toml, or another write).</summary>
    void Reload();

    /// <summary>Raised after a reload or a write, so the view redraws.</summary>
    event Action? Changed;
}

/// <summary>What a page view is given besides its model: the window's own services.</summary>
/// <param name="Sheets">The one-sheet-at-a-time gate of the app.</param>
/// <param name="CoreMissing">True when the core could not start: every control is disabled.</param>
/// <param name="OpenSheet">Shows a sheet (a view) over the page; false when another sheet is open.</param>
/// <param name="CloseSheet">Closes the open sheet.</param>
/// <param name="Announce">Speaks a status to a screen reader.</param>
/// <param name="ShowPage">Shows another page by its id (the account page's way to backup and sync).</param>
public sealed record SettingsPageHost(SheetGate Sheets, bool CoreMissing, Func<object, bool> OpenSheet, Action CloseSheet, Action<string> Announce, Action<string>? ShowPage = null);

/// <summary>
/// The one list of settings pages. The window builds its sidebar from it and never names a page, so a
/// later page (a plugin's, say) is one more <see cref="Register"/> call and no edit of the window.
/// </summary>
public sealed class SettingsPageRegistry
{
    private readonly List<SettingsPageEntry> _entries = [];

    /// <summary>The pages in sidebar order.</summary>
    public IReadOnlyList<SettingsPageEntry> Entries => _entries;

    /// <summary>Adds a page at the end; an id may be registered once.</summary>
    public void Register(SettingsPageEntry entry)
    {
        if (_entries.Any(e => e.Id == entry.Id))
        {
            throw new InvalidOperationException($"settings page registered twice: {entry.Id}");
        }
        _entries.Add(entry);
    }

    /// <summary>The start-up check: every glyph name must be known, or the registry is refused.</summary>
    public void Check(Func<string, bool> isSymbol)
    {
        foreach (var entry in _entries)
        {
            if (!isSymbol(entry.SymbolName))
            {
                throw new InvalidOperationException($"settings page {entry.Id} names an unknown symbol");
            }
        }
    }

    /// <summary>The entry with <paramref name="id"/>, or the first one when the id is unknown.</summary>
    public SettingsPageEntry Resolve(string? id) => _entries.FirstOrDefault(e => e.Id == id) ?? _entries[0];
}
