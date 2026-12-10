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
    Func<SettingsPageHost, ISettingsPageModel, object> CreateView);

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

    /// <summary>Gives the gate back.</summary>
    public void Close() => IsOpen = false;
}
