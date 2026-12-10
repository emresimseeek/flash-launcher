using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.PdfStudio;

/// <summary>A tool row of the plugin's shown block.</summary>
/// <param name="QueryNo">The block's query.</param>
/// <param name="BlockNo">The block.</param>
/// <param name="Row">The row in the block.</param>
public readonly record struct PdfToolRow(ulong QueryNo, ulong BlockNo, uint Row);

/// <summary>The core calls the studio's edits go through.</summary>
public interface IPdfStudioCore
{
    /// <summary>Whether the plugin's block is shown, so a missing tool row is really missing.</summary>
    bool IsBlockShown { get; }

    /// <summary>The shown row with id <paramref name="toolId"/>, or null when the block does not show it.</summary>
    PdfToolRow? FindToolRow(string toolId);

    /// <summary>Runs the row's action <paramref name="actionIndex"/>; the push answers with a show-page action.</summary>
    FlashAction ActivateRow(PdfToolRow row, uint actionIndex);

    /// <summary>The field ids of form page <paramref name="pageNo"/>; empty when it is not a form.</summary>
    IReadOnlyCollection<string> FormFieldIds(string plugin, uint pageNo);

    /// <summary>Submits a form page.</summary>
    void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values);

    /// <summary>A form page's state records.</summary>
    IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo);

    /// <summary>Runs a page's action <paramref name="pick"/>.</summary>
    FlashAction PageActivate(string plugin, uint pageNo, uint pick);

    /// <summary>Closes page <paramref name="pageNo"/> and every page above it.</summary>
    void PageClose(string plugin, uint pageNo);
}

/// <summary>How an edit ended.</summary>
/// <param name="OutputPath">The absolute path of the file the plugin wrote, or null when it failed.</param>
/// <param name="Error">Why it failed, or null.</param>
public sealed record PdfToolOutcome(string? OutputPath, string? Error)
{
    /// <summary>Whether the plugin wrote its file.</summary>
    public bool IsSuccess => OutputPath is not null;
}

/// <summary>
/// Runs studio edits through the plugin's own forms, one at a time: the tool row pushes its form, the form is
/// submitted with the working copy attached, and the result page's save action names the file the plugin
/// wrote. While the studio is hosted every page of the plugin is the driver's: the launcher never draws one,
/// a page the running edit does not expect (a late one from an edit given up on) is closed, and the pages an
/// edit opened are closed when it ends.
/// </summary>
public sealed class PdfStudioDriver(IPdfStudioCore core, IUiTimers timers, Action<FlashAction> perform)
{
    /// <summary>How long one edit may take before it is given up.</summary>
    public static readonly TimeSpan Deadline = TimeSpan.FromSeconds(60);

    private const uint ErrorRecord = 1;

    // Only the pdf-tools plugin gets the studio's files: another plugin that sends a PDF document visual must
    // never have the user's document attached to its forms.
    private const string PluginId = PdfStudioHosting.PluginId;

    private readonly Queue<(PdfToolRequest Request, Action<PdfToolOutcome> Done)> _queue = new();
    private (PdfToolRequest Request, Action<PdfToolOutcome> Done)? _running;
    private Step _step = Step.Idle;
    private uint _formPage;
    private IDisposable? _deadline;
    private int _messagesOwed;

    private enum Step
    {
        Idle,
        AwaitingRows,
        AwaitingForm,
        AwaitingResult,
    }

    /// <summary>Whether the studio is on screen, which makes every page of the plugin the driver's.</summary>
    public bool IsHosted { get; private set; }

    /// <summary>A line the plugin showed for one of the driver's edits.</summary>
    public event Action<string>? Message;

    /// <summary>The studio is on screen.</summary>
    public void Host() => IsHosted = true;

    /// <summary>The studio left the screen: every edit is dropped and the plugin's pages are closed.</summary>
    public void Unhost()
    {
        var wasHosted = IsHosted;
        IsHosted = false;
        Cancel();
        if (wasHosted)
        {
            Close(1);
        }
    }

    /// <summary>Queues <paramref name="request"/>; <paramref name="done"/> runs on the UI thread when it ends.</summary>
    public void Run(PdfToolRequest request, Action<PdfToolOutcome> done)
    {
        ArgumentNullException.ThrowIfNull(request);
        ArgumentNullException.ThrowIfNull(done);
        _queue.Enqueue((request, done));
        if (_running is null)
        {
            StartNext();
        }
    }

    /// <summary>The plugin's block changed; an edit waiting for its tool row looks again.</summary>
    public void RowsChanged()
    {
        if (_step == Step.AwaitingRows)
        {
            Activate();
        }
    }

    /// <summary>A show-page action; true when the page is the driver's and the launcher must not draw it.</summary>
    public bool TakePage(string plugin, uint pageNo)
    {
        if (!IsOurs(plugin) || (!IsHosted && _running is null))
        {
            return false;
        }
        if (pageNo == 0)
        {
            return true;
        }
        if (_running is { } running && _step == Step.AwaitingForm)
        {
            Submit(running.Request, pageNo);
            return true;
        }
        if (_running is not null && _step == Step.AwaitingResult && pageNo > _formPage)
        {
            Finish(ReadResult(pageNo));
            return true;
        }
        if (pageNo != _formPage)
        {
            Close(pageNo);
        }
        return true;
    }

    /// <summary>A form page's state changed; a validation or plugin error ends the edit.</summary>
    public void OnPageState(string plugin, uint pageNo)
    {
        if (_step != Step.AwaitingResult || !IsOurs(plugin) || pageNo != _formPage)
        {
            return;
        }
        IReadOnlyList<PageStateRecord> records;
        try
        {
            records = core.PageState(PluginId, pageNo);
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio state read failed kind={e.Kind}");
            return;
        }
        if (records.FirstOrDefault(r => r.Kind == ErrorRecord && r.Text.Length > 0) is { } error)
        {
            Finish(new PdfToolOutcome(null, error.Text));
        }
    }

    /// <summary>An inline message; true when it is the reply to one of the driver's edits.</summary>
    public bool TakeMessage(string line)
    {
        if (_running is null && _messagesOwed == 0)
        {
            return false;
        }
        if (_messagesOwed > 0)
        {
            _messagesOwed--;
        }
        Message?.Invoke(line);
        return true;
    }

    /// <summary>Drops the running and queued edits; their callbacks never run.</summary>
    public void Cancel()
    {
        _queue.Clear();
        _messagesOwed = 0;
        if (_running is null)
        {
            return;
        }
        _running = null;
        CloseForm();
        Reset();
    }

    /// <summary>The written file's absolute path from a save action's argument (<c>path</c>, a newline, the name).</summary>
    public static string? SavedPath(string argument)
    {
        var text = argument ?? "";
        var nl = text.IndexOf('\n', StringComparison.Ordinal);
        var path = nl < 0 ? text : text[..nl];
        return path.Length > 0 && Path.IsPathFullyQualified(path) ? path : null;
    }

    private static bool IsOurs(string plugin) => PdfStudioHosting.IsStudioPlugin(plugin);

    private void StartNext()
    {
        if (!_queue.TryDequeue(out var next))
        {
            return;
        }
        _running = next;
        _deadline = timers.Once(Deadline, () => Finish(new PdfToolOutcome(null, "The PDF tool did not answer in time")));
        Activate();
    }

    private void Activate()
    {
        if (_running is not { } running)
        {
            return;
        }
        if (core.FindToolRow(running.Request.ToolId) is not { } row)
        {
            if (core.IsBlockShown)
            {
                Finish(new PdfToolOutcome(null, "The PDF tools plugin does not offer this tool; update it from the store"));
            }
            else
            {
                // Just after the scope opens or re-queries there is no block yet; the next one is awaited.
                _step = Step.AwaitingRows;
            }
            return;
        }
        _step = Step.AwaitingForm;
        try
        {
            perform(core.ActivateRow(row, 0));
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio tool failed kind={e.Kind}");
            Finish(new PdfToolOutcome(null, e.Message));
        }
    }

    private void Submit(PdfToolRequest request, uint pageNo)
    {
        IReadOnlyCollection<string> fields;
        try
        {
            fields = core.FormFieldIds(PluginId, pageNo);
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio form read failed kind={e.Kind}");
            fields = [];
        }
        if (!request.Values.Keys.All(fields.Contains))
        {
            // Not the form this edit pushed: a late page of an edit given up on, which is closed and not filled.
            Close(pageNo);
            return;
        }
        _formPage = pageNo;
        _step = Step.AwaitingResult;
        try
        {
            core.FormSubmit(PluginId, pageNo, request.Values);
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio submit failed kind={e.Kind}");
            Finish(new PdfToolOutcome(null, e.Message));
        }
    }

    private PdfToolOutcome ReadResult(uint pageNo)
    {
        try
        {
            var action = core.PageActivate(PluginId, pageNo, _running!.Value.Request.SavePick);
            if (SavedPath(action.Argument) is { } path)
            {
                _messagesOwed++;
                return new PdfToolOutcome(path, null);
            }
            return new PdfToolOutcome(null, "The PDF tool did not write a file");
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio result failed kind={e.Kind}");
            return new PdfToolOutcome(null, e.Message);
        }
    }

    private void Finish(PdfToolOutcome outcome)
    {
        if (_running is not { } running)
        {
            return;
        }
        _running = null;
        CloseForm();
        Reset();
        running.Done(outcome);
        StartNext();
    }

    private void CloseForm()
    {
        if (_formPage != 0)
        {
            Close(_formPage);
        }
    }

    private void Close(uint pageNo)
    {
        try
        {
            core.PageClose(PluginId, pageNo);
        }
        catch (FlashException e)
        {
            AppLog.Info($"pdf studio page close failed kind={e.Kind}");
        }
    }

    private void Reset()
    {
        _deadline?.Dispose();
        _deadline = null;
        _step = Step.Idle;
        _formPage = 0;
    }
}
