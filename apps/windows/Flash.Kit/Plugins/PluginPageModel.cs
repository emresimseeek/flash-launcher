using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>The kind of one record of a form page (<c>FlashFormRecordKind</c>).</summary>
public enum PageFormRecordKind : uint
{
    /// <summary>The form's title.</summary>
    Title = 1,
    /// <summary>The submit button's words.</summary>
    Submit = 2,
    /// <summary>One field.</summary>
    Field = 3,
    /// <summary>One option of the choice or tags field it names by number.</summary>
    Option = 4,
}

/// <summary>The kind of one form field (<c>FlashFieldKind</c>).</summary>
public enum PageFieldKind : uint
{
    /// <summary>One line of text.</summary>
    Text = 1,
    /// <summary>Several lines of text.</summary>
    TextArea = 2,
    /// <summary>A number.</summary>
    Number = 3,
    /// <summary>On or off, sent as <c>1</c> or <c>0</c>.</summary>
    Toggle = 4,
    /// <summary>One of the field's options.</summary>
    Choice = 5,
    /// <summary>Several of the field's options, one value per line.</summary>
    Tags = 6,
    /// <summary>A date, or a date and time.</summary>
    Date = 7,
    /// <summary>Addresses, one per line.</summary>
    Recipients = 8,
    /// <summary>Files to attach, one path per line.</summary>
    Attachments = 9,
    /// <summary>Read-only words, never sent.</summary>
    Description = 10,
    /// <summary>A secret, never shown as text.</summary>
    Password = 11,
    /// <summary>Picked files or folders, one path per line.</summary>
    FilePicker = 12,
}

/// <summary>The kind of one page-state record (<c>FlashPageStateKind</c>).</summary>
public enum PageStateKind : uint
{
    /// <summary>An error, for one field or for the whole form.</summary>
    Error = 1,
    /// <summary>A suggestion for a recipients field.</summary>
    Suggestion = 2,
    /// <summary>The submitted form is being sent.</summary>
    Submitting = 3,
}

/// <summary>One field of an open form page, read from its field record and its option records.</summary>
/// <param name="FieldNo">The number page-state records name the field by.</param>
/// <param name="Id">The key its value is submitted under.</param>
/// <param name="Kind">What the field holds.</param>
/// <param name="Title">The label.</param>
/// <param name="Hint">The placeholder or description.</param>
/// <param name="Options">A choice or tags field's options as (value, label).</param>
public sealed record PageFormField(
    uint FieldNo,
    string Id,
    PageFieldKind Kind,
    string Title,
    string Hint,
    IReadOnlyList<(string Value, string Label)> Options)
{
    /// <summary>Whether the user can type or pick a value; a description only shows words.</summary>
    public bool IsInput => Kind != PageFieldKind.Description;
}

/// <summary>
/// Headless state model for the top of a plugin's pushed page stack. A <see cref="PageKind.Detail"/>,
/// <see cref="PageKind.Reading"/> or <see cref="PageKind.Form"/> page is drawn by the document host over
/// the scope's rows; a <see cref="PageKind.List"/> page is only tracked here (so its stack can be closed)
/// while the search session lists its rows.
/// </summary>
public sealed class PluginPageModel(ICoreClient core)
{
    // A page-state record that belongs to the whole form, not one field (FLASH_PAGE_STATE_NO_FIELD).
    private const uint NoField = uint.MaxValue;

    /// <summary>The status line while the core sends a submitted form.</summary>
    public const string SendingLine = "Sending…";

    private readonly Dictionary<string, string> _formValues = new(StringComparer.Ordinal);
    private readonly Dictionary<uint, string> _fieldErrors = [];
    private readonly Dictionary<uint, List<(string Label, string Value)>> _suggestions = [];
    private List<PageFormField> _fields = [];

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

    /// <summary>The form's title, or empty.</summary>
    public string FormTitle { get; private set; } = "";

    /// <summary>The submit button's words, or empty for the host's own.</summary>
    public string SubmitTitle { get; private set; } = "";

    /// <summary>The form's fields in the core's order; option records are folded into their field.</summary>
    public IReadOnlyList<PageFormField> Fields => _fields;

    /// <summary>Whether the core is sending the submitted form.</summary>
    public bool IsSubmitting { get; private set; }

    /// <summary>The error the core gave one field, or null.</summary>
    public string? FieldError(uint fieldNo) => _fieldErrors.GetValueOrDefault(fieldNo);

    /// <summary>A recipients field's live suggestions as (label, value).</summary>
    public IReadOnlyList<(string Label, string Value)> Suggestions(uint fieldNo) =>
        _suggestions.TryGetValue(fieldNo, out var list) ? list : Array.Empty<(string, string)>();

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

            var seeds = ReadForm(payload.Form);
            if (!samePage)
            {
                // Only fields are values: an option record's id is an option's value, and the core refuses a
                // submit that names anything but a field.
                _formValues.Clear();
                foreach (var (id, value) in seeds)
                {
                    _formValues[id] = value;
                }
            }
            ApplyState(state);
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
            ApplyState(StateRecords);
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

    /// <summary>A recipients field's text with its last, partly typed line replaced by a picked value.</summary>
    public static string WithSuggestion(string text, string value)
    {
        var cut = text.LastIndexOf('\n');
        return string.Concat(cut < 0 ? "" : text[..(cut + 1)], value, "\n");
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
            core.FormSubmit(PluginId, PageNo, SubmittedValues());
            ErrorLine = null;
            StatusLine = null;
            StateRecords = core.PageState(PluginId, PageNo);
            ApplyState(StateRecords);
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
        _fields = [];
        _fieldErrors.Clear();
        _suggestions.Clear();
        FormTitle = "";
        SubmitTitle = "";
        IsSubmitting = false;
        ErrorLine = null;
        StatusLine = null;
    }

    // Reads the fields with their options, and returns each input field's starting value.
    private List<(string Id, string Value)> ReadForm(IReadOnlyList<FormRecord> records)
    {
        FormTitle = "";
        SubmitTitle = "";
        var options = new Dictionary<uint, List<(string, string)>>();
        foreach (var rec in records.Where(r => r.Kind == (uint)PageFormRecordKind.Option))
        {
            if (!options.TryGetValue(rec.FieldNo, out var list))
            {
                list = [];
                options[rec.FieldNo] = list;
            }
            list.Add((rec.Id, rec.Title));
        }
        var fields = new List<PageFormField>();
        var seeds = new List<(string, string)>();
        foreach (var rec in records)
        {
            switch ((PageFormRecordKind)rec.Kind)
            {
                case PageFormRecordKind.Title:
                    FormTitle = rec.Title;
                    break;
                case PageFormRecordKind.Submit:
                    SubmitTitle = rec.Title;
                    break;
                case PageFormRecordKind.Field when rec.Id.Length > 0 && Enum.IsDefined((PageFieldKind)rec.FieldKind):
                    var field = new PageFormField(
                        rec.FieldNo,
                        rec.Id,
                        (PageFieldKind)rec.FieldKind,
                        rec.Title,
                        rec.Hint,
                        options.TryGetValue(rec.FieldNo, out var opts) ? opts : Array.Empty<(string, string)>());
                    fields.Add(field);
                    if (field.IsInput)
                    {
                        seeds.Add((rec.Id, rec.Value));
                    }
                    break;
                default:
                    break;
            }
        }
        _fields = fields;
        return seeds;
    }

    // What the core reads: every input field and nothing else, so a value set for a key the form does not
    // have can never make the core refuse the whole submit.
    private Dictionary<string, string> SubmittedValues() =>
        _fields.Where(f => f.IsInput).ToDictionary(f => f.Id, f => _formValues.GetValueOrDefault(f.Id, ""), StringComparer.Ordinal);

    private void ApplyState(IReadOnlyList<PageStateRecord> records)
    {
        _fieldErrors.Clear();
        _suggestions.Clear();
        IsSubmitting = false;
        foreach (var rec in records)
        {
            switch ((PageStateKind)rec.Kind)
            {
                case PageStateKind.Error when rec.Text.Length > 0:
                    if (rec.FieldNo != NoField && _fields.Any(f => f.FieldNo == rec.FieldNo))
                    {
                        _fieldErrors[rec.FieldNo] = rec.Text;
                    }
                    else
                    {
                        ErrorLine = rec.Text;
                    }
                    break;
                case PageStateKind.Suggestion:
                    if (!_suggestions.TryGetValue(rec.FieldNo, out var list))
                    {
                        list = [];
                        _suggestions[rec.FieldNo] = list;
                    }
                    list.Add((rec.Text, rec.Value));
                    break;
                case PageStateKind.Submitting:
                    IsSubmitting = true;
                    StatusLine = SendingLine;
                    break;
                default:
                    break;
            }
        }
    }
}
