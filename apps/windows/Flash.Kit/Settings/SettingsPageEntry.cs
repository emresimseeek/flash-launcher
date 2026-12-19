using Flash.Kit.Support;

namespace Flash.Kit.Settings;

/// <summary>One page of the settings sidebar.</summary>
/// <param name="Id">The stable id ("general"), used in AutomationIds and the stored last page.</param>
/// <param name="Title">The sidebar title.</param>
/// <param name="SymbolName">The sidebar glyph, a name of the WinUI Symbol enum.</param>
/// <param name="CreateModel">Builds the page's model over the core.</param>
/// <param name="CoreSections">The core settings sections whose change reloads the page.</param>
/// <param name="CreateView">Builds the page's view for a model.</param>
public sealed record SettingsPageEntry(
    string Id,
    string Title,
    string SymbolName,
    Func<ICoreClient, ISettingsPageModel> CreateModel,
    IReadOnlyList<string> CoreSections,
    Func<SettingsPageHost, ISettingsPageModel, object> CreateView)
{
    /// <summary>Whether the page scrolls its own parts (the Plugins page's two columns); the window then sizes it
    /// to the viewport instead of scrolling it as a whole.</summary>
    public bool IsSelfScrolling { get; init; }

    /// <summary>The sidebar group the page sits in; one of <see cref="SettingsGroups"/> for Flash's own pages.</summary>
    public string Group { get; init; } = SettingsGroups.General;

    /// <summary>The one line under the page title in the detail header; null shows none.</summary>
    public string? Description { get; init; }

    /// <summary>Whether the sidebar's account card opens this page (where backup and sync live); the first
    /// such page wins, and without one the card is hidden.</summary>
    public bool HoldsAccount { get; init; }

    /// <summary>Whether the page has a line in the sidebar's list; the account page has none, since the sidebar's
    /// account card above the list opens it, as the Mac's account row does.</summary>
    public bool InSidebar { get; init; } = true;

    /// <summary>Whether the page remains interactive when Flash core is unavailable (Recovery Mode and updates).</summary>
    public bool AvailableWithoutCore { get; init; }

    /// <summary>Additional setting labels and topics this page owns, matched by the sidebar search box.</summary>
    public IReadOnlyList<string> Keywords { get; init; } = [];
}

/// <summary>Only one sheet at a time in the whole app: every window shares the UI thread.</summary>
public sealed class SheetGate
{
    /// <summary>Whether a sheet is open.</summary>
    public bool IsOpen { get; private set; }

    /// <summary>Takes the gate; false (a no-op) while another sheet is open.</summary>
    public bool TryOpen()
    {
        if (IsOpen)
        {
            return false;
        }
        IsOpen = true;
        return true;
    }

    /// <summary>Raised when a sheet closed, so a page whose sheet had to wait can open it now.</summary>
    public event Action? Closed;

    /// <summary>Gives the gate back.</summary>
    public void Close()
    {
        IsOpen = false;
        Closed?.Invoke();
    }
}
