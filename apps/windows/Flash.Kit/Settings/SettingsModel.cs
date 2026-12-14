using Flash.Kit.Support;

namespace Flash.Kit.Settings;

/// <summary>
/// The settings window's state (UI thread): the selected page and the models of the pages shown so far.
/// A core settings change reaches only the pages that declared its section. Closing drops every model;
/// the same model serves the next open of the kept window, from the last page with fresh page models.
/// </summary>
public sealed class SettingsModel(SettingsPageRegistry registry, ICoreClient core, IKeyValueStore store)
{
    /// <summary>The app-local key of the last page shown.</summary>
    public const string LastPageKey = "settings.lastPage";

    private readonly Dictionary<string, ISettingsPageModel> _models = new(StringComparer.Ordinal);

    /// <summary>The page shown first: the last one, or the first page.</summary>
    public SettingsPageEntry Initial => registry.Resolve(store.Get(LastPageKey));

    /// <summary>The page shown now.</summary>
    public SettingsPageEntry? Selected { get; private set; }

    /// <summary>The pages.</summary>
    public IReadOnlyList<SettingsPageEntry> Entries => registry.Entries;

    /// <summary>Shows <paramref name="id"/> and returns its model, created on first show.</summary>
    public ISettingsPageModel Select(string id)
    {
        var entry = registry.Resolve(id);
        Selected = entry;
        store.Set(LastPageKey, entry.Id);
        if (!_models.TryGetValue(entry.Id, out var model))
        {
            model = entry.CreateModel(core);
            _models[entry.Id] = model;
        }
        return model;
    }

    /// <summary>The sidebar account card's lines: the core's in-memory account snapshot, which reads neither the
    /// network nor the secret store; without an account service the card reads as local only.</summary>
    public Pages.AccountSummary AccountSummary()
    {
        try
        {
            return Pages.AccountSummary.Of(core.Account());
        }
        catch (Flash.Core.FlashException)
        {
            return Pages.AccountSummary.Of(null);
        }
    }

    /// <summary>The created model of a page, or null.</summary>
    public ISettingsPageModel? ModelOf(string id) => _models.GetValueOrDefault(id);

    /// <summary>A core settings section changed: the pages that declared it read again.</summary>
    public void OnSettingsChanged(string section)
    {
        foreach (var entry in registry.Entries)
        {
            if (entry.CoreSections.Contains(section) && _models.TryGetValue(entry.Id, out var model))
            {
                model.Reload();
            }
        }
    }

    /// <summary>The window closed (hidden, or destroyed on quit): every page model is released.</summary>
    public void Close()
    {
        foreach (var model in _models.Values)
        {
            model.Dispose();
        }
        _models.Clear();
        Selected = null;
    }
}
