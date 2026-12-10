using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>
/// Headless state model for the top of a plugin's pushed page stack. A <see cref="PageKind.Detail"/>,
/// <see cref="PageKind.Reading"/> or <see cref="PageKind.Form"/> page is drawn by the document host over
/// the scope's rows; a <see cref="PageKind.List"/> page is only tracked here (so its stack can be closed)
/// while the search session lists its rows.
/// </summary>
public sealed class PluginPageModel(ICoreClient core)
{
    private readonly Dictionary<string, string> _formValues = new(StringComparer.Ordinal);

    /// <summary>Raised whenever the open page, its actions, form values, or state banner changes.</summary>
    public event Action? Changed;

    /// <summary>Whether a document or form page is open above the scope list.</summary>
    public bool IsOpen => Info is { Kind: not PageKind.List } && PluginId.Length > 0 && PageNo > 0;

    /// <summary>Whether the top page is a pushed list page, whose rows the search session lists.</summary>
    public bool IsListPage => Info is { Kind: PageKind.List } && PluginId.Length > 0 && PageNo > 0;

    /// <summary>The plugin id that owns the open page, or empty when closed.</summary>
    public string PluginId { get; private set; } = "";

    /// <summary>The active page number, or 0 when closed.</summary>
    public uint PageNo { get; private set; }

    /// <summary>Page metadata returned by <see cref="ICoreClient.PageGet"/>, or null when closed.</summary>
    public PageInfo? Info { get; private set; }

    /// <summary>Compiled document runs for Detail and Reading pages.</summary>
    public IReadOnlyList<DocRun> Document { get; private set; } = [];

    /// <summary>Structured form field records for Form pages.</summary>
    public IReadOnlyList<FormRecord> Form { get; private set; } = [];

    /// <summary>Page-level actions for the active page.</summary>
    public IReadOnlyList<RowAction> Actions { get; private set; } = [];

    /// <summary>Live page-state records (validation errors, busy/status lines, suggestions).</summary>
    public IReadOnlyList<PageStateRecord> StateRecords { get; private set; } = [];

    /// <summary>Current draft values keyed by form field id.</summary>
    public IReadOnlyDictionary<string, string> FormValues => _formValues;

    /// <summary>Last error message from loading, submitting, or activating the page; null when clean.</summary>
    public string? ErrorLine { get; private set; }

    /// <summary>Last informational status line from the page state; null when absent.</summary>
    public string? StatusLine { get; private set; }

    /// <summary>
    /// Opens pushed page <paramref name="pageNo"/> for <paramref name="pluginId"/>;
    /// passing <c>0</c> closes all pages for the plugin and returns to scope rows.
    /// </summary>
    public void Open(string pluginId, uint pageNo) => _ = TryOpen(pluginId, pageNo);

    // False when the core could not give the page; the state shown before it stays, with the error line.
    private bool TryOpen(string pluginId, uint pageNo)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pluginId);
        if (pageNo == 0)
        {
            CloseAll();
            return true;
        }
        try
        {
            var payload = core.PageGet(pluginId, pageNo);
            if (payload.Info.Kind == PageKind.List)
            {
                // The document drawn so far goes without a core close (the list page is above it in the
                // stack), and the rows come from a page-scope search: only the stack top is kept here.
                ResetLocal();
                PluginId = pluginId;
                PageNo = payload.Info.PageNo > 0 ? payload.Info.PageNo : pageNo;
                Info = payload.Info;
                Changed?.Invoke();
                return true;
            }
            var actions = core.PageActions(pluginId, pageNo);
            var state = core.PageState(pluginId, pageNo);

            var samePage = string.Equals(PluginId, pluginId, StringComparison.Ordinal) && PageNo == pageNo;
            PluginId = pluginId;
            PageNo = payload.Info.PageNo > 0 ? payload.Info.PageNo : pageNo;
            Info = payload.Info;
            Document = payload.Document;
            Form = payload.Form;
            Actions = actions;
            StateRecords = state;
            ErrorLine = null;
            StatusLine = null;

            if (!samePage)
            {
                _formValues.Clear();
                foreach (var record in payload.Form)
                {
                    if (record.Id.Length > 0 && !_formValues.ContainsKey(record.Id))
                    {
                        _formValues[record.Id] = record.Value;
                    }
                }
            }
            ApplyStateSummary(state);
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin page open failed kind={e.Kind}");
            ErrorLine = e.Message;
            Changed?.Invoke();
            return false;
        }
        Changed?.Invoke();
        return true;
    }

    /// <summary>Refreshes live state records when a <see cref="PageStateEvent"/> arrives for the open page.</summary>
    public void RefreshState(string pluginId, uint pageNo)
    {
        if (!IsOpen || !string.Equals(PluginId, pluginId, StringComparison.Ordinal) || PageNo != pageNo)
        {
            return;
        }
        try
        {
            StateRecords = core.PageState(pluginId, pageNo);
            ErrorLine = null;
            StatusLine = null;
            ApplyStateSummary(StateRecords);
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin page state read failed kind={e.Kind}");
            ErrorLine = e.Message;
        }
        Changed?.Invoke();
    }

    /// <summary>Updates one draft form field value without submitting yet.</summary>
    public void SetFormValue(string fieldId, string value)
    {
        ArgumentNullException.ThrowIfNull(fieldId);
        ArgumentNullException.ThrowIfNull(value);
        _formValues[fieldId] = value;
        ErrorLine = null;
        Changed?.Invoke();
    }

    /// <summary>Updates a file-picker form field with newline-delimited paths.</summary>
    public void SetFormAttachments(string fieldId, IReadOnlyList<string> paths)
    {
        ArgumentNullException.ThrowIfNull(fieldId);
        ArgumentNullException.ThrowIfNull(paths);
        SetFormValue(fieldId, string.Join('\n', paths));
    }

    /// <summary>Submits the active form page's values through the core.</summary>
    public bool SubmitForm()
    {
        if (!IsOpen || Info?.Kind != PageKind.Form)
        {
            return false;
        }
        try
        {
            core.FormSubmit(PluginId, PageNo, _formValues);
            ErrorLine = null;
            StateRecords = core.PageState(PluginId, PageNo);
            ApplyStateSummary(StateRecords);
            Changed?.Invoke();
            return true;
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin form submit failed kind={e.Kind}");
            ErrorLine = e.Message;
            Changed?.Invoke();
            return false;
        }
    }

    /// <summary>Activates page-level action <paramref name="pick"/> on the open page.</summary>
    public FlashAction? ActivateAction(uint pick)
    {
        if (!IsOpen)
        {
            return null;
        }
        try
        {
            var action = core.PageActivate(PluginId, PageNo, pick);
            ErrorLine = null;
            return action;
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin page activate failed kind={e.Kind}");
            ErrorLine = e.Message;
            Changed?.Invoke();
            return null;
        }
    }

    /// <summary>
    /// Handles Escape: closes the active page; if an underlying page remains on the stack, opens it,
    /// otherwise returns to scope rows. Returns true when a page was open and handled the key.
    /// </summary>
    public bool Escape() => IsOpen && CloseTop();

    /// <summary>
    /// Closes the top page of either kind in the core and opens the page under it, or clears the model when
    /// none is left; false when no page is on top.
    /// </summary>
    public bool CloseTop()
    {
        if (!IsOpen && !IsListPage)
        {
            return false;
        }
        var pluginId = PluginId;
        var pageNo = PageNo;
        uint nextTop = 0;
        try
        {
            nextTop = core.PageClose(pluginId, pageNo);
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin page close failed kind={e.Kind}");
        }
        // The closed page is gone from the core: if the one under it cannot be read either, nothing of it
        // may stay here, or the next Esc would close a page number the core no longer knows.
        if (nextTop == 0 || !TryOpen(pluginId, nextTop))
        {
            ResetLocal();
            Changed?.Invoke();
        }
        return true;
    }

    /// <summary>Closes every pushed page for the active plugin (called on panel hide or scope leave).</summary>
    public void CloseAll()
    {
        if (PluginId.Length > 0 && PageNo > 0)
        {
            try
            {
                _ = core.PageClose(PluginId, 0);
            }
            catch (FlashException e)
            {
                AppLog.Info($"plugin page close-all failed kind={e.Kind}");
            }
        }
        var wasOpen = IsOpen || ErrorLine is not null;
        ResetLocal();
        if (wasOpen)
        {
            Changed?.Invoke();
        }
    }

    private void ResetLocal()
    {
        PluginId = "";
        PageNo = 0;
        Info = null;
        Document = [];
        Form = [];
        Actions = [];
        StateRecords = [];
        _formValues.Clear();
        ErrorLine = null;
        StatusLine = null;
    }

    private void ApplyStateSummary(IReadOnlyList<PageStateRecord> records)
    {
        foreach (var rec in records)
        {
            if (rec.Text.Length == 0)
            {
                continue;
            }
            // PageStateRecord.Kind == 2 carries a validation/submission error; other kinds carry status lines.
            if (rec.Kind == 2)
            {
                ErrorLine = rec.Text;
            }
            else if (StatusLine is null)
            {
                StatusLine = rec.Text;
            }
        }
    }
}
