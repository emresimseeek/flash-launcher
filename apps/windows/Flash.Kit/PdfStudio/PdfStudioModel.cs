using System.Globalization;
using Flash.Kit.Launcher;

namespace Flash.Kit.PdfStudio;

/// <summary>The drawer shown under the studio's toolbar.</summary>
public enum PdfDrawer
{
    /// <summary>No drawer.</summary>
    None,
    /// <summary>The split range drawer.</summary>
    Split,
    /// <summary>The stamp drawer.</summary>
    Stamp,
    /// <summary>The metadata drawer.</summary>
    Metadata,
    /// <summary>The go-to-page drawer.</summary>
    GoToPage,
}

/// <summary>
/// The studio's state with no XAML: the recents and their filter, the open document's page, zoom and drawer,
/// and the text search. The window draws it and does the file work.
/// </summary>
public sealed class PdfStudioModel
{
    private readonly Dictionary<long, string> _textByKey = [];
    private IReadOnlyList<PdfRecentFile> _recents = [];

    /// <summary>The recents the filter lets through.</summary>
    public IReadOnlyList<PdfRecentFile> VisibleRecents { get; private set; } = [];

    /// <summary>The selected recent's index in <see cref="VisibleRecents"/>.</summary>
    public int SelectedRecent { get; private set; }

    /// <summary>The selected recent, or null when the list is empty.</summary>
    public PdfRecentFile? SelectedRecentFile => SelectedRecent < VisibleRecents.Count ? VisibleRecents[SelectedRecent] : null;

    /// <summary>The text in the search field: a recents filter without a document, a text search with one.</summary>
    public string FieldText { get; private set; } = "";

    /// <summary>The file the document was opened from, or null when it was made by a merge.</summary>
    public string? OriginalPath { get; private set; }

    /// <summary>The document's name in the toolbar.</summary>
    public string DocumentName { get; private set; } = "";

    /// <summary>Whether a document is open.</summary>
    public bool HasDocument { get; private set; }

    /// <summary>The number of pages.</summary>
    public int PageCount { get; private set; }

    /// <summary>The working copy's size in bytes.</summary>
    public long ByteSize { get; private set; }

    /// <summary>Whether the plugin can take the document, which every edit and the text search need.</summary>
    public bool CanEdit => HasDocument && PdfStudioLimits.CanEdit(ByteSize);

    /// <summary>The 1-based page shown.</summary>
    public int CurrentPage { get; private set; } = 1;

    /// <summary>The zoom scale; <see cref="IsFitting"/> says whether it follows the view's size.</summary>
    public double Zoom { get; private set; } = 1.0;

    /// <summary>Whether the page is fitted to the view, which re-fits when the view changes size.</summary>
    public bool IsFitting { get; private set; } = true;

    /// <summary>Whether the document has edits not saved yet.</summary>
    public bool IsDirty { get; private set; }

    /// <summary>Whether other PDFs were merged in, whose bookmarks, forms and tags the merge does not carry.</summary>
    public bool HasMergedFiles { get; private set; }

    /// <summary>Whether the thumbnail rail shows.</summary>
    public bool IsSidebarVisible { get; private set; } = true;

    /// <summary>The open drawer.</summary>
    public PdfDrawer Drawer { get; private set; }

    /// <summary>Counts document changes, so a slow render or text read of an older version is dropped.</summary>
    public int Revision { get; private set; }

    /// <summary>Which pages kept their look and text across edits, for the thumbnail cache and the page texts.</summary>
    public PdfPageKeys Keys { get; } = new();

    /// <summary>The text search over the document.</summary>
    public PdfTextSearch Search { get; } = new();

    /// <summary>The page texts, once read.</summary>
    public PdfPageTexts? Texts { get; private set; }

    /// <summary>The page count line, such as <c>3 / 12</c>.</summary>
    public string PageLine => HasDocument ? string.Create(CultureInfo.InvariantCulture, $"{CurrentPage} / {PageCount}") : "";

    /// <summary>The recents, freshly scanned.</summary>
    public void SetRecents(IReadOnlyList<PdfRecentFile> recents)
    {
        _recents = recents ?? [];
        ApplyFilter();
    }

    /// <summary>New text in the search field.</summary>
    public void SetFieldText(string text)
    {
        FieldText = text ?? "";
        if (HasDocument)
        {
            Search.Search(FieldText, CurrentPage);
        }
        else
        {
            ApplyFilter();
        }
    }

    /// <summary>Moves the recents selection by <paramref name="by"/>, staying in the list.</summary>
    public void MoveRecentSelection(int by)
    {
        if (VisibleRecents.Count > 0)
        {
            SelectedRecent = Math.Clamp(SelectedRecent + by, 0, VisibleRecents.Count - 1);
        }
    }

    /// <summary>Selects recent <paramref name="index"/>.</summary>
    public void SelectRecent(int index)
    {
        if (index >= 0 && index < VisibleRecents.Count)
        {
            SelectedRecent = index;
        }
    }

    /// <summary>A document opened, or the open one replaced by an edit, with <paramref name="pageCount"/> pages
    /// and <paramref name="byteSize"/> bytes.</summary>
    public void SetDocument(PdfOpenedDocument document, int pageCount, long byteSize)
    {
        ArgumentNullException.ThrowIfNull(document);
        var isEdit = document.Change is not null && HasDocument;
        HasDocument = true;
        PageCount = Math.Max(pageCount, 1);
        ByteSize = Math.Max(byteSize, 0);
        CurrentPage = Math.Clamp(document.FocusPage, 1, PageCount);
        Revision++;
        if (isEdit)
        {
            Keys.Apply(document.Change!, PageCount);
            IsDirty = true;
            HasMergedFiles |= document.Change!.Kind == PdfPageChangeKind.Appended;
            Texts = TextsFromKeys();
            Search.SetTexts(Texts, CurrentPage);
            return;
        }
        Keys.Reset(PageCount);
        _textByKey.Clear();
        Texts = null;
        OriginalPath = document.OriginalPath;
        DocumentName = document.Name;
        IsDirty = document.OriginalPath is null;
        HasMergedFiles = document.OriginalPath is null;
        Drawer = PdfDrawer.None;
        IsFitting = true;
        FieldText = "";
        Search.SetTexts(null, CurrentPage);
        Search.Search("", 1);
    }

    /// <summary>The page texts arrived for the current revision.</summary>
    public void SetTexts(PdfPageTexts texts)
    {
        ArgumentNullException.ThrowIfNull(texts);
        _textByKey.Clear();
        for (var page = 1; page <= PageCount && page <= Keys.Text.Count; page++)
        {
            _textByKey[Keys.Text[page - 1]] = texts.Of(page);
        }
        Texts = texts;
        Search.SetTexts(texts, CurrentPage);
    }

    /// <summary>The document was saved to <paramref name="path"/>.</summary>
    public void MarkSaved(string path)
    {
        IsDirty = false;
        HasMergedFiles = false;
        OriginalPath = path;
        DocumentName = Path.GetFileName(path);
    }

    /// <summary>Closes the document; the recents show again.</summary>
    public void CloseDocument()
    {
        HasDocument = false;
        OriginalPath = null;
        DocumentName = "";
        PageCount = 0;
        ByteSize = 0;
        CurrentPage = 1;
        IsDirty = false;
        HasMergedFiles = false;
        Drawer = PdfDrawer.None;
        Texts = null;
        _textByKey.Clear();
        Keys.Reset(0);
        Revision++;
        FieldText = "";
        Search.SetTexts(null);
        Search.Search("");
        ApplyFilter();
    }

    /// <summary>Shows 1-based <paramref name="page"/>, kept within the document; true when the page changed.</summary>
    public bool GoTo(int page)
    {
        if (!HasDocument)
        {
            return false;
        }
        var target = Math.Clamp(page, 1, PageCount);
        if (target == CurrentPage)
        {
            return false;
        }
        CurrentPage = target;
        return true;
    }

    /// <summary>Reads a typed page number; null when it is not a page of the document.</summary>
    public int? ParsePage(string text) =>
        int.TryParse((text ?? "").Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out var page) && page >= 1 && page <= PageCount
            ? page
            : null;

    /// <summary>One zoom step in.</summary>
    public void ZoomIn() => SetZoom(PdfZoom.In(Zoom));

    /// <summary>One zoom step out.</summary>
    public void ZoomOut() => SetZoom(PdfZoom.Out(Zoom));

    /// <summary>Fits the page to the view from now on.</summary>
    public void ZoomToFit() => IsFitting = true;

    /// <summary>The fitted scale for the view's size, applied while fitting.</summary>
    public void Fit(double pageWidth, double pageHeight, double viewWidth, double viewHeight)
    {
        if (IsFitting)
        {
            Zoom = PdfZoom.Fit(pageWidth, pageHeight, viewWidth, viewHeight);
        }
    }

    /// <summary>Opens <paramref name="drawer"/>, or closes it when it is already open.</summary>
    public void ToggleDrawer(PdfDrawer drawer) => Drawer = Drawer == drawer ? PdfDrawer.None : drawer;

    /// <summary>Closes the drawer.</summary>
    public void CloseDrawer() => Drawer = PdfDrawer.None;

    /// <summary>Shows or hides the thumbnail rail.</summary>
    public void ToggleSidebar() => IsSidebarVisible = !IsSidebarVisible;

    // An edit that kept every page's text (a turn, new metadata, a reorder) needs no new read of the text.
    private PdfPageTexts? TextsFromKeys()
    {
        if (_textByKey.Count == 0)
        {
            return null;
        }
        var pages = new List<string>(PageCount);
        foreach (var key in Keys.Text)
        {
            if (!_textByKey.TryGetValue(key, out var text))
            {
                return null;
            }
            pages.Add(text);
        }
        var kept = Keys.Text.ToHashSet();
        foreach (var gone in _textByKey.Keys.Where(k => !kept.Contains(k)).ToList())
        {
            _ = _textByKey.Remove(gone);
        }
        return PdfPageTexts.FromPages(pages);
    }

    private void SetZoom(double scale)
    {
        IsFitting = false;
        Zoom = PdfZoom.Clamp(scale);
    }

    private void ApplyFilter()
    {
        var keep = SelectedRecentFile?.Path;
        VisibleRecents = PdfRecents.Filter(_recents, HasDocument ? "" : FieldText);
        var again = keep is null ? -1 : VisibleRecents.ToList().FindIndex(r => r.Path == keep);
        SelectedRecent = again >= 0 ? again : 0;
    }
}

/// <summary>A document the studio shows.</summary>
/// <param name="Name">Its name in the toolbar.</param>
/// <param name="OriginalPath">The file it was opened from, or null when a merge made it.</param>
/// <param name="FocusPage">The 1-based page to show.</param>
/// <param name="Change">How an edit changed the open document's pages, or null for a newly opened document.</param>
public sealed record PdfOpenedDocument(string Name, string? OriginalPath, int FocusPage, PdfPageChange? Change);

/// <summary>When the launcher shows the studio in place of a plugin's rows.</summary>
public static class PdfStudioHosting
{
    /// <summary>The plugin the studio stands in for, and the only one its edits and files go to.</summary>
    public const string PluginId = "flash/pdf-tools";

    /// <summary>The document visual's address the pdf-tools plugin sends when no file is named yet.</summary>
    public const string OpenAddress = "studio://open";

    /// <summary>Whether <paramref name="pluginId"/> (with or without a command suffix) is the pdf-tools plugin.</summary>
    public static bool IsStudioPlugin(string pluginId) =>
        string.Equals(SearchSession.BasePluginId(pluginId ?? ""), PluginId, StringComparison.Ordinal);

    /// <summary>
    /// The file a pdf-tools block's document visual names: empty for the studio's open address, null when the
    /// scope is another plugin or the block has no PDF studio visual (a document preview stays a preview).
    /// </summary>
    public static string? StudioPath(string pluginId, IReadOnlyDictionary<int, Plugins.PluginDocumentPage> pages)
    {
        ArgumentNullException.ThrowIfNull(pages);
        if (!IsStudioPlugin(pluginId))
        {
            return null;
        }
        foreach (var row in pages.Keys.Order())
        {
            var path = pages[row].Path;
            if (string.Equals(path, OpenAddress, StringComparison.Ordinal))
            {
                return "";
            }
            if (PdfRecents.IsPdf(path))
            {
                return path;
            }
        }
        return null;
    }
}
