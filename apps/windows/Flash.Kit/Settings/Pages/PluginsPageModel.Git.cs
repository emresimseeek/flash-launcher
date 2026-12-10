using Flash.Core;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Installing from a git URL and updating a git plugin. The clone runs off the UI thread; one runs at a
/// time. A result that arrives after its reason went away (the sheet closed, the plugin was removed, the
/// page was dropped) is thrown away, so a late review can never put a removed plugin back.
/// </summary>
public sealed partial class PluginsPageModel
{
    /// <summary>The line when a git plugin is already at its remote's latest commit.</summary>
    public const string UpToDateText = "Already up to date.";

    /// <summary>The line while a clone runs.</summary>
    public const string FetchingText = "Fetching repository…";

    /// <summary>The line when a fetch is asked for while another one runs.</summary>
    public const string BusyText = "Another fetch is still running. Try again when it finishes.";

    // Moves on with each fetch and with each event that makes the running one's result unwanted; a result
    // whose number is no longer current is dropped.
    private int _fetchGeneration;
    private bool _isGitSheetOpen;

    /// <summary>Whether a git clone is running.</summary>
    public bool IsFetching { get; private set; }

    /// <summary>The plugin the running clone updates; null for an install from the sheet or when idle.</summary>
    public string? FetchingPluginId { get; private set; }

    /// <summary>The sheet's red line: the fetch failed or was refused.</summary>
    public string? GitError { get; private set; }

    /// <summary>The sheet's other line: the repository is already current.</summary>
    public string? GitNote { get; private set; }

    /// <summary>The install-from-git sheet opened: its lines start empty.</summary>
    public void OpenGitFetch()
    {
        _isGitSheetOpen = true;
        GitError = null;
        GitNote = null;
    }

    /// <summary>The sheet closed: a clone it started is no longer wanted.</summary>
    public void CloseGitFetch()
    {
        _isGitSheetOpen = false;
        if (IsFetching && FetchingPluginId is null)
        {
            _fetchGeneration++;
        }
    }

    /// <summary>Clones <paramref name="url"/> for the install sheet, then opens the review of what arrived;
    /// its outcome is told in the sheet.</summary>
    public Task<bool> FetchFromSheet(string url) => Fetch(url, null);

    /// <summary>Fetches the git plugin <paramref name="pluginId"/>'s remote again, then reviews the update;
    /// its outcome is told on the page.</summary>
    public Task<bool> UpdatePlugin(string pluginId)
    {
        var source = Plugins.FirstOrDefault(p => string.Equals(p.Id, pluginId, StringComparison.Ordinal) && p.IsGit)?.Source;
        return source is { Length: > 0 } ? Fetch(source, pluginId) : Task.FromResult(false);
    }

    private async Task<bool> Fetch(string url, string? pluginId)
    {
        var target = url.Trim();
        if (target.Length == 0)
        {
            return false;
        }
        var isFromSheet = pluginId is null;
        if (IsFetching)
        {
            Tell(isFromSheet, BusyText, isError: true);
            RaiseChanged();
            return false;
        }
        IsFetching = true;
        FetchingPluginId = pluginId;
        GitError = null;
        GitNote = null;
        StatusLine = null;
        ErrorLine = null;
        var generation = ++_fetchGeneration;
        RaiseChanged();
        try
        {
            var folder = await Task.Run(() => Core.GitFetchPlugin(target));
            if (generation != _fetchGeneration || (isFromSheet && !_isGitSheetOpen))
            {
                return false;
            }
            if (folder.Length == 0)
            {
                Tell(isFromSheet, UpToDateText, isError: false);
                return true;
            }
            return ReviewFolder(folder);
        }
        catch (FlashException e)
        {
            if (generation == _fetchGeneration)
            {
                Tell(isFromSheet, SettingErrors.Text(e), isError: true);
            }
            return false;
        }
        finally
        {
            // Any end, an unexpected fault included, gives the fetch buttons back.
            IsFetching = false;
            FetchingPluginId = null;
            // A refusal said while this fetch ran is no longer true once it ended.
            if (GitError == BusyText)
            {
                GitError = null;
            }
            RaiseChanged();
        }
    }

    private void Tell(bool isFromSheet, string line, bool isError)
    {
        if (isFromSheet)
        {
            GitError = isError ? line : null;
            GitNote = isError ? null : line;
        }
        else
        {
            ErrorLine = isError ? line : null;
            StatusLine = isError ? null : line;
        }
    }

    // A removal of the plugin being updated makes its update unwanted.
    private void ForgetFetchOf(string pluginId)
    {
        if (IsFetching && string.Equals(FetchingPluginId, pluginId, StringComparison.Ordinal))
        {
            _fetchGeneration++;
        }
    }

    /// <inheritdoc />
    protected override void Released() => _fetchGeneration++;
}
