namespace Flash.Kit.Settings.Pages;

/// <summary>The Web Panel group, as on the Mac: keeping web history, clearing it, and clearing website data.</summary>
public sealed partial class AdvancedPageModel
{
    /// <summary>The question before the history goes.</summary>
    public const string ClearWebHistoryQuestion = "Clear all web panel history? This cannot be undone.";

    /// <summary>The question before the website data goes.</summary>
    public const string ClearWebsiteDataQuestion = "Clear all cookies, caches, and site data stored by Flash's web panel?";

    /// <summary>The line when the website data could not be cleared.</summary>
    public const string WebsiteDataFailedText = "Could not clear website data.";

    /// <summary>Whether the web panel records the pages it opens.</summary>
    public bool KeepWebHistory { get; private set; } = true;

    /// <summary>"Cleared N entries." after a history clear, else null.</summary>
    public string? WebHistoryLine { get; private set; }

    /// <summary>"Website data cleared." after a clear, else null.</summary>
    public string? WebsiteDataLine { get; private set; }

    /// <summary>Whether this app can clear website data.</summary>
    public bool CanClearWebsiteData => services.ClearWebsiteData is not null;

    /// <summary>Turns web history on or off.</summary>
    public void SetKeepWebHistory(bool on) => Write("web", () => Core.SetSetting("web.history", on ? "true" : "false"));

    /// <summary>Deletes the web panel's history.</summary>
    public void ClearWebHistory()
    {
        WebHistoryLine = null;
        ulong removed = 0;
        if (Write("web", () => removed = Core.WebHistoryClear()))
        {
            WebHistoryLine = removed == 1 ? "Cleared 1 entry." : $"Cleared {removed} entries.";
            RaiseChanged();
        }
    }

    /// <summary>Clears the web panel's cookies, caches and site data.</summary>
    public async Task ClearWebsiteDataAsync()
    {
        if (services.ClearWebsiteData is not { } clear)
        {
            return;
        }
        WebsiteDataLine = null;
        SetError("web", null);
        RaiseChanged();
        if (await clear())
        {
            WebsiteDataLine = "Website data cleared.";
        }
        else
        {
            SetError("web", WebsiteDataFailedText);
        }
        RaiseChanged();
    }
}
