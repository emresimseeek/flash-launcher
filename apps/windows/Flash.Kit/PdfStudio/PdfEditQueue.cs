using System.Globalization;

namespace Flash.Kit.PdfStudio;

/// <summary>One studio edit waiting its turn.</summary>
/// <param name="Label">What the status line calls it while it runs.</param>
/// <param name="Build">Builds the plugin request from the document as it is when the edit's turn comes, so it
/// sees every edit before it; null when the edit no longer applies (the document was closed).</param>
/// <param name="Apply">Takes the outcome in: reads the plugin's file and rewrites the working copy. Its second
/// argument says whether the edit still counts; once false (the document was closed), nothing may change.</param>
public sealed record PdfEdit(string Label, Func<PdfToolRequest?> Build, Func<PdfToolOutcome, Func<bool>, Task> Apply);

/// <summary>
/// Runs the studio's edits strictly one after another. Every edit reads and rewrites the same working copy, so
/// the next one is built only after the previous one has been read back and written out; built earlier, it
/// would act on the old copy, and its result would be dropped as stale. A hidden launcher suspends the queue:
/// the plugin cannot answer then, so the running edit is stopped and put back first in line.
/// </summary>
public sealed class PdfEditQueue(Action<PdfToolRequest, Action<PdfToolOutcome>> run, Action cancelRun)
{
    private readonly LinkedList<PdfEdit> _pending = new();
    private PdfEdit? _current;
    private bool _isApplying;
    private bool _isSuspended;
    private int _generation;

    /// <summary>The queue started, finished or dropped an edit.</summary>
    public event Action? Changed;

    /// <summary>Whether an edit runs or waits.</summary>
    public bool IsBusy => _current is not null || _pending.Count > 0;

    /// <summary>The status line while busy, such as <c>Rotating page… (2 more waiting)</c>, or null.</summary>
    public string? Status
    {
        get
        {
            var label = _current?.Label ?? _pending.First?.Value.Label;
            if (label is null)
            {
                return null;
            }
            var waiting = _pending.Count - (_current is null ? 1 : 0);
            return waiting > 0 ? string.Create(CultureInfo.InvariantCulture, $"{label} ({waiting} more waiting)") : label;
        }
    }

    /// <summary>Adds <paramref name="edit"/> after every edit already waiting.</summary>
    public void Enqueue(PdfEdit edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        _ = _pending.AddLast(edit);
        Pump();
    }

    /// <summary>Stops the plugin side of the running edit and keeps it first in line, until <see cref="Resume"/>.</summary>
    public void Suspend()
    {
        _isSuspended = true;
        if (_current is { } current && !_isApplying)
        {
            cancelRun();
            _generation++;
            _current = null;
            _ = _pending.AddFirst(current);
        }
        Changed?.Invoke();
    }

    /// <summary>The plugin can answer again: the waiting edits run.</summary>
    public void Resume()
    {
        _isSuspended = false;
        Pump();
    }

    /// <summary>Drops every edit; a running one's late outcome is ignored and its apply step told it no longer counts.</summary>
    public void Clear()
    {
        _pending.Clear();
        if (_current is not null && !_isApplying)
        {
            cancelRun();
        }
        _generation++;
        _current = null;
        _isApplying = false;
        Changed?.Invoke();
    }

    private void Pump()
    {
        while (!_isSuspended && _current is null && _pending.First is { } first)
        {
            _pending.RemoveFirst();
            var edit = first.Value;
            if (edit.Build() is not { } request)
            {
                continue;
            }
            _current = edit;
            var generation = _generation;
            run(request, outcome => _ = FinishAsync(edit, outcome, generation));
        }
        Changed?.Invoke();
    }

    private async Task FinishAsync(PdfEdit edit, PdfToolOutcome outcome, int generation)
    {
        if (generation != _generation || !ReferenceEquals(edit, _current))
        {
            return;
        }
        _isApplying = true;
        try
        {
            await edit.Apply(outcome, () => generation == _generation);
        }
        finally
        {
            if (generation == _generation)
            {
                _isApplying = false;
                _current = null;
                Pump();
            }
        }
    }
}

/// <summary>
/// A second press that confirms a step losing unsaved edits: the first press of a command only warns, the same
/// command again goes ahead, and any other command forgets the warning.
/// </summary>
public sealed class PdfConfirmGuard
{
    private PdfStudioCommand? _armed;

    /// <summary>Whether <paramref name="command"/> may go ahead now; false the first time while
    /// <paramref name="isNeeded"/>, which arms the guard for a second press.</summary>
    public bool Confirm(PdfStudioCommand command, bool isNeeded)
    {
        if (!isNeeded || _armed == command)
        {
            _armed = null;
            return true;
        }
        _armed = command;
        return false;
    }

    /// <summary>Another command ran: the warning is forgotten.</summary>
    public void Disarm(PdfStudioCommand command)
    {
        if (_armed != command)
        {
            _armed = null;
        }
    }

    /// <summary>Something else happened (typing, a new document): the warning is forgotten.</summary>
    public void Reset() => _armed = null;
}

/// <summary>The size limits the studio meets because its edits run through plugin forms.</summary>
public static class PdfStudioLimits
{
    /// <summary>The host's cap on one form's attachments together, which every edit's working copy must fit.</summary>
    public const long AttachBytes = 25L * 1024 * 1024;

    /// <summary>Why edits and text search are off for a larger document; viewing, export and Save As still work.</summary>
    public const string TooLargeLine = "Edits and text search need a PDF of 25 MB or less; viewing, PNG export and Save As still work";

    /// <summary>Whether a document of <paramref name="byteSize"/> bytes can go to the plugin.</summary>
    public static bool CanEdit(long byteSize) => byteSize >= 0 && byteSize <= AttachBytes;

    /// <summary>Whether <paramref name="command"/> runs through the plugin, and so needs a document it can take.</summary>
    public static bool NeedsPlugin(PdfStudioCommand command) => command is PdfStudioCommand.RotateClockwise
        or PdfStudioCommand.RotateCounterClockwise or PdfStudioCommand.SplitRange or PdfStudioCommand.Stamp
        or PdfStudioCommand.Metadata or PdfStudioCommand.DuplicatePage or PdfStudioCommand.MovePageUp
        or PdfStudioCommand.MovePageDown or PdfStudioCommand.DeletePage or PdfStudioCommand.CopyPageText
        or PdfStudioCommand.CopyAllText;

    /// <summary>Why files of <paramref name="byteSizes"/> cannot merge in one form, or null when they can.</summary>
    public static string? MergeError(IReadOnlyList<long> byteSizes)
    {
        ArgumentNullException.ThrowIfNull(byteSizes);
        long total = 0;
        foreach (var size in byteSizes)
        {
            total += Math.Max(size, 0);
        }
        return total > AttachBytes ? "The PDFs add up to more than 25 MB, more than the PDF tools take at once" : null;
    }
}
