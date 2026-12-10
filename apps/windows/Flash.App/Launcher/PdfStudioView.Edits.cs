using System.Text;
using Flash.Kit.PdfStudio;
using Flash.Kit.Support;

namespace Flash.App.Launcher;

internal sealed partial class PdfStudioView
{
    private readonly List<Action> _afterText = [];
    private bool _isReadingText;

    /// <summary>
    /// Queues an edit of the open document. <paramref name="build"/> runs when the edit's turn comes, so it reads the
    /// page and page count every earlier edit left; it returns the request and how the pages change, or null when
    /// the edit no longer applies.
    /// </summary>
    private void Edit(string label, Func<(PdfToolRequest Request, PdfPageChange Change, int FocusPage)?> build)
    {
        if (!_model.HasDocument)
        {
            return;
        }
        PdfPageChange change = PdfPageChange.None;
        var focus = 1;
        _edits.Enqueue(new PdfEdit(
            label,
            () =>
            {
                if (!_model.CanEdit || build() is not { } built)
                {
                    return null;
                }
                change = built.Change;
                focus = built.FocusPage;
                return built.Request;
            },
            (outcome, stillCounts) => EditDoneAsync(outcome, change, focus, stillCounts)));
        Refresh();
    }

    private async Task EditDoneAsync(PdfToolOutcome outcome, PdfPageChange change, int focusPage, Func<bool> stillCounts)
    {
        if (outcome.OutputPath is not { } output)
        {
            ShowLine(outcome.Error ?? "The edit failed", isError: true);
            return;
        }
        var bytes = await ReadOutputAsync(output);
        if (bytes is null || !stillCounts() || !_model.HasDocument)
        {
            return;
        }
        _ = await ShowBytesAsync(bytes, new PdfOpenedDocument(_model.DocumentName, _model.OriginalPath, focusPage, change), stillCounts);
    }

    private void Rotate(bool isClockwise) => Edit("Rotating page…", () =>
    {
        var page = _model.CurrentPage;
        return (PdfStudioForms.Rotate(WorkPath, page, isClockwise), PdfPageChange.Turned(page), page);
    });

    // The page order is worked out when the edit runs, from the page count and current page earlier edits left.
    private void Reorder(Func<int, int, PdfPageEdit?> order, string label)
    {
        if (order(_model.PageCount, _model.CurrentPage) is null)
        {
            ShowLine(_model.PageCount <= 1 ? "A PDF keeps at least one page" : "The page is already at that end", isError: false);
            return;
        }
        Edit(label, () => order(_model.PageCount, _model.CurrentPage) is { } edit
            ? (PdfStudioForms.Reorder(WorkPath, edit, label), PdfPageChange.Reordered(edit), edit.FocusPage)
            : null);
    }

    /// <summary>Several PDFs joined into a new document, or appended to the open one.</summary>
    private void Merge(IReadOnlyList<string> paths)
    {
        var isAppend = _model.HasDocument;
        var picked = paths.Take(PdfStudioForms.MaxMergeFiles - (isAppend ? 1 : 0)).ToArray();
        if (picked.Length < (isAppend ? 1 : 2))
        {
            ShowLine("Pick at least two PDFs to merge", isError: true);
            return;
        }
        if (picked.Length < paths.Count)
        {
            ShowLine($"Up to {PdfStudioForms.MaxMergeFiles} PDFs merge at once; the first ones are used", isError: false);
        }
        if (isAppend && !_model.CanEdit)
        {
            ShowLine(PdfStudioLimits.TooLargeLine, isError: false);
            return;
        }
        var sizes = picked.Select(SizeOf).ToList();
        if (isAppend)
        {
            sizes.Add(_model.ByteSize);
        }
        if (PdfStudioLimits.MergeError(sizes) is { } tooLarge)
        {
            ShowLine(tooLarge, isError: true);
            return;
        }
        if (!isAppend)
        {
            var revision = 0;
            _edits.Enqueue(new PdfEdit(
                "Merging…",
                () =>
                {
                    revision = _model.Revision;
                    return PdfStudioForms.Merge(picked);
                },
                (outcome, stillCounts) => MergeDoneAsync(outcome, revision, stillCounts)));
            Refresh();
            return;
        }
        var before = 0;
        var focus = 1;
        _edits.Enqueue(new PdfEdit(
            "Appending…",
            () =>
            {
                if (!_model.CanEdit)
                {
                    return null;
                }
                before = _model.PageCount;
                focus = _model.CurrentPage;
                return PdfStudioForms.Merge((string[])[WorkPath, .. picked]);
            },
            (outcome, stillCounts) => EditDoneAsync(outcome, PdfPageChange.Appended(before), focus, stillCounts)));
        Refresh();
    }

    // Every waiting edit and text read is dropped with the document they were for.
    private void DropEdits()
    {
        _edits.Clear();
        _isReadingText = false;
        _afterText.Clear();
    }

    private static long SizeOf(string path)
    {
        try
        {
            return new FileInfo(path).Length;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return 0;
        }
    }

    private async Task MergeDoneAsync(PdfToolOutcome outcome, int revision, Func<bool> stillCounts)
    {
        if (outcome.OutputPath is not { } output)
        {
            ShowLine(outcome.Error ?? "The merge failed", isError: true);
            return;
        }
        var bytes = await ReadOutputAsync(output);
        // A document opened (or opened and closed) while the merge ran wins; the merge result is not forced over it.
        if (bytes is null || !stillCounts() || _model.HasDocument || revision != _model.Revision)
        {
            return;
        }
        _ = await ShowBytesAsync(bytes, new PdfOpenedDocument("Merged PDF", null, 1, null), stillCounts);
    }

    /// <summary>Reads the page texts once per version, then runs <paramref name="then"/>.</summary>
    private void EnsureTexts(Action then)
    {
        if (!_model.HasDocument)
        {
            return;
        }
        if (!_model.CanEdit)
        {
            ShowLine(PdfStudioLimits.TooLargeLine, isError: false);
            return;
        }
        if (_model.Texts is not null)
        {
            then();
            return;
        }
        _afterText.Add(then);
        if (_isReadingText)
        {
            return;
        }
        _isReadingText = true;
        var revision = 0;
        _edits.Enqueue(new PdfEdit(
            "Reading text…",
            () =>
            {
                if (!_model.CanEdit || _model.Texts is not null)
                {
                    _isReadingText = false;
                    RunAfterText();
                    return null;
                }
                revision = _model.Revision;
                return PdfStudioForms.Text(WorkPath);
            },
            (outcome, stillCounts) => TextsDoneAsync(outcome, revision, stillCounts)));
        Refresh();
    }

    private async Task TextsDoneAsync(PdfToolOutcome outcome, int revision, Func<bool> stillCounts)
    {
        _isReadingText = false;
        if (outcome.OutputPath is not { } output)
        {
            _afterText.Clear();
            ShowLine(outcome.Error ?? "The text could not be read", isError: true);
            return;
        }
        string? text = null;
        try
        {
            text = await File.ReadAllTextAsync(output, Encoding.UTF8);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"pdf studio text read failed kind={e.GetType().Name}");
        }
        // The extract holds the whole document's text; it does not stay on disk after it is read.
        DeleteQuietly(output);
        if (text is null)
        {
            _afterText.Clear();
            ShowLine("The text could not be read", isError: true);
            return;
        }
        if (!stillCounts() || revision != _model.Revision)
        {
            return;
        }
        _model.SetTexts(PdfPageTexts.Parse(text));
        RunAfterText();
        Refresh();
    }

    private void RunAfterText()
    {
        var waiting = _afterText.ToList();
        _afterText.Clear();
        foreach (var then in waiting)
        {
            then();
        }
    }

    private void CopyPageText() => EnsureTexts(() =>
    {
        var text = _model.Texts?.Of(_model.CurrentPage) ?? "";
        if (text.Length == 0)
        {
            ShowLine($"Page {_model.CurrentPage} has no text to copy", isError: false);
            return;
        }
        _services.Files.CopyText(text);
    });

    private void CopyAllText() => EnsureTexts(() =>
    {
        var text = _model.Texts?.All ?? "";
        if (text.Length == 0)
        {
            ShowLine("This PDF has no text to copy", isError: false);
            return;
        }
        _services.Files.CopyText(text);
    });

    // The plugin's output is read once and removed, so no copy of the document lingers in its data folder.
    private async Task<byte[]?> ReadOutputAsync(string path)
    {
        try
        {
            return await File.ReadAllBytesAsync(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"pdf studio output read failed kind={e.GetType().Name}");
            ShowLine("The PDF tool's output could not be read", isError: true);
            Refresh();
            return null;
        }
        finally
        {
            DeleteQuietly(path);
        }
    }

    private static void DeleteQuietly(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            AppLog.Info($"pdf studio cleanup failed kind={e.GetType().Name}");
        }
    }
}
