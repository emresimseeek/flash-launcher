using System.Collections.ObjectModel;
using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.PdfStudio;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

internal sealed partial class PdfStudioView
{
    private static readonly double _railWidth = FlashTokens.PdfStudio.ThumbRailWidth;

    // Thumbnails kept for pages an edit did not change; a page's look key names its picture.
    private const int ThumbnailCacheLimit = 400;

    private readonly Grid _documentPane = new() { ColumnSpacing = FlashTokens.Grid.Gap };
    private readonly ListView _rail = new() { SelectionMode = ListViewSelectionMode.Single, Width = _railWidth };
    private readonly ObservableCollection<object> _railPages = [];
    private readonly Dictionary<long, ImageSource> _thumbnails = [];
    private readonly ScrollViewer _scroller = new()
    {
        HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        ZoomMode = ZoomMode.Disabled,
        IsTabStop = false,
    };
    private readonly Border _pageFrame = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    private readonly Image _page = new() { Stretch = Stretch.Fill };
    private PdfPageRenderer? _renderer;
    private byte[] _bytes = [];
    private int _renderGeneration;
    private IDisposable? _settle;
    private bool _isRailSyncing;

    private string WorkPath => Path.Combine(_services.WorkFolder, PdfStudioForms.WorkName);

    private double RasterScale => _root.XamlRoot?.RasterizationScale is > 0 and var scale ? scale : 1.0;

    private void BuildDocument()
    {
        _pageFrame.Style = VisualPaint.Card;
        _pageFrame.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        _pageFrame.Child = _page;
        AutomationProperties.SetName(_page, "PDF page");
        _scroller.Content = _pageFrame;
        _scroller.SizeChanged += (_, _) =>
        {
            if (_model.IsFitting)
            {
                ApplyZoom(isSettling: true);
            }
        };
        BuildRail();
        _documentPane.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _documentPane.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var well = new Border { Style = VisualPaint.Well, Child = _scroller };
        Grid.SetColumn(well, 1);
        _documentPane.Children.Add(_rail);
        _documentPane.Children.Add(well);
        _body.Children.Add(_documentPane);
    }

    // The rail lists page numbers and builds a page's entry only when the list shows it, so a long document
    // opens at once and only the thumbnails in view are drawn.
    private void BuildRail()
    {
        _rail.ItemTemplate = SettingsUi.TemplateOf("PluginGridLineTemplate");
        _rail.ItemContainerStyle = SettingsUi.StyleOf("SettingsListItem");
        _rail.ItemsSource = _railPages;
        AutomationProperties.SetAutomationId(_rail, "flash.pdfstudio.pages");
        AutomationProperties.SetName(_rail, "Pages");
        _rail.ContainerContentChanging += (sender, args) =>
        {
            if (args.InRecycleQueue || args.Item is not int page || args.ItemContainer?.ContentTemplateRoot is not Grid grid)
            {
                return;
            }
            var (image, number) = RailEntry(grid);
            number.Text = page.ToString(CultureInfo.InvariantCulture);
            AutomationProperties.SetName(args.ItemContainer, $"Page {page}");
            image.Tag = page;
            image.Source = LookKey(page) is { } key && _thumbnails.TryGetValue(key, out var cached) ? cached : null;
            if (image.Source is null)
            {
                _ = DrawThumbnailAsync(image, page, _model.Revision);
            }
            args.Handled = true;
        };
        _rail.SelectionChanged += (_, _) =>
        {
            if (!_isRailSyncing && _rail.SelectedIndex >= 0 && _model.GoTo(_rail.SelectedIndex + 1))
            {
                ShowPage();
            }
        };
        // A click on the rail leaves the focus there; the field takes it back so the studio's keys keep working.
        _rail.ItemClick += (_, _) => FocusField?.Invoke();
        _rail.IsItemClickEnabled = true;
    }

    // The template is an empty grid; its image and number are added the first time a container is used.
    private static (Image Image, TextBlock Number) RailEntry(Grid grid)
    {
        if (grid.Children.Count == 1 && grid.Children[0] is StackPanel { Children.Count: 2 } built
            && built.Children[0] is Image builtImage && built.Children[1] is TextBlock builtNumber)
        {
            return (builtImage, builtNumber);
        }
        grid.Children.Clear();
        var image = new Image { Stretch = Stretch.Uniform, Width = _railWidth - FlashTokens.Space.L };
        var number = SettingsUi.Text("", "SettingsNote");
        var entry = new StackPanel { Spacing = FlashTokens.Space.Xs, Padding = new Thickness(FlashTokens.Space.Xs) };
        entry.Children.Add(image);
        entry.Children.Add(number);
        grid.Children.Add(entry);
        return (image, number);
    }

    private long? LookKey(int page) => page >= 1 && page <= _model.Keys.Look.Count ? _model.Keys.Look[page - 1] : null;

    private async Task DrawThumbnailAsync(Image image, int page, int revision)
    {
        if (_renderer is not { } renderer || LookKey(page) is not { } key)
        {
            return;
        }
        var size = renderer.PageSize(page);
        var width = PdfZoom.RenderWidth(size.Width, size.Height, image.Width * RasterScale);
        var picture = await renderer.RenderAsync(page, width);
        if (picture is null || _model.Revision != revision || !ReferenceEquals(renderer, _renderer))
        {
            return;
        }
        if (_thumbnails.Count >= ThumbnailCacheLimit)
        {
            _thumbnails.Clear();
        }
        _thumbnails[key] = picture;
        // The container may have been reused for another page while this one was drawing.
        if (image.Tag is int shown && shown == page)
        {
            image.Source = picture;
        }
    }

    /// <summary>Opens <paramref name="path"/>: its bytes become the working copy the edits run on.</summary>
    private async Task OpenAsync(string path)
    {
        byte[] bytes;
        try
        {
            bytes = await Task.Run(() => File.ReadAllBytes(path));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            AppLog.Info($"pdf studio open failed kind={e.GetType().Name}");
            ShowLine($"Could not read {Path.GetFileName(path)}", isError: true);
            return;
        }
        DropEdits();
        _ = await ShowBytesAsync(bytes, new PdfOpenedDocument(Path.GetFileName(path), path, 1, null), () => true);
    }

    /// <summary>
    /// Draws <paramref name="bytes"/> as the document and writes them as the working copy, unless
    /// <paramref name="stillCounts"/> says the edit that made them was dropped meanwhile.
    /// </summary>
    private async Task<bool> ShowBytesAsync(byte[] bytes, PdfOpenedDocument document, Func<bool> stillCounts)
    {
        var renderer = await PdfPageRenderer.LoadAsync(bytes);
        if (renderer is null)
        {
            ShowLine($"{document.Name} cannot be shown (damaged or password-protected)", isError: true);
            return false;
        }
        try
        {
            Directory.CreateDirectory(_services.WorkFolder);
            if (stillCounts())
            {
                await File.WriteAllBytesAsync(WorkPath, bytes);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"pdf studio work copy failed kind={e.GetType().Name}");
            renderer.Dispose();
            ShowLine("The studio could not write its working copy", isError: true);
            return false;
        }
        if (!stillCounts())
        {
            renderer.Dispose();
            return false;
        }
        _renderer?.Dispose();
        _renderer = renderer;
        _bytes = bytes;
        _model.SetDocument(document, renderer.PageCount, bytes.LongLength);
        _guard.Reset();
        if (document.Change is null)
        {
            ShowLine(null, isError: false);
        }
        FillRail();
        ShowPage();
        if (_model.CanEdit && _model.FieldText.Trim().Length > 0)
        {
            EnsureTexts(JumpToMatch);
        }
        Refresh();
        FocusField?.Invoke();
        return true;
    }

    private void CloseDocument()
    {
        DropEdits();
        _settle?.Dispose();
        _settle = null;
        _renderer?.Dispose();
        _renderer = null;
        _bytes = [];
        _page.Source = null;
        _railPages.Clear();
        _thumbnails.Clear();
        _model.CloseDocument();
        DeleteQuietly(WorkPath);
        Refresh();
        UpdatePreview();
    }

    // Pictures of pages that no longer exist are dropped; the rest stay for the pages the edit did not change.
    private void FillRail()
    {
        var keep = _model.Keys.Look.ToHashSet();
        foreach (var gone in _thumbnails.Keys.Where(k => !keep.Contains(k)).ToList())
        {
            _ = _thumbnails.Remove(gone);
        }
        _isRailSyncing = true;
        _railPages.Clear();
        for (var page = 1; page <= _model.PageCount; page++)
        {
            _railPages.Add(page);
        }
        _rail.SelectedIndex = _model.CurrentPage - 1;
        _isRailSyncing = false;
    }

    /// <summary>Draws the current page at the zoom, dropping a render an edit or a page change overtook.</summary>
    private void ShowPage()
    {
        if (_renderer is null)
        {
            return;
        }
        _isRailSyncing = true;
        _rail.SelectedIndex = _model.CurrentPage - 1;
        if (_rail.SelectedItem is { } selected)
        {
            _rail.ScrollIntoView(selected);
        }
        _isRailSyncing = false;
        ApplyZoom(isSettling: false);
        Refresh();
    }

    // The page takes its new size at once and shows the bitmap it has, scaled; the sharp redraw for a zoom
    // step or a resize waits until they settle, so a run of steps draws once.
    private void ApplyZoom(bool isSettling)
    {
        if (_renderer is not { } renderer)
        {
            return;
        }
        var size = renderer.PageSize(_model.CurrentPage);
        _model.Fit(size.Width, size.Height, _scroller.ViewportWidth - FlashTokens.Space.L, _scroller.ViewportHeight - FlashTokens.Space.L);
        _page.Width = size.Width * _model.Zoom;
        _page.Height = size.Height * _model.Zoom;
        _zoomLine.Text = PdfZoom.Percent(_model.Zoom);
        _settle?.Dispose();
        _settle = null;
        var generation = ++_renderGeneration;
        if (!isSettling)
        {
            _page.Source = null;
            _ = RenderCurrentAsync(renderer, generation);
            return;
        }
        _settle = _services.Timers.Once(PdfZoom.RenderSettle, () => _ = RenderCurrentAsync(renderer, generation));
    }

    private async Task RenderCurrentAsync(PdfPageRenderer renderer, int generation)
    {
        if (generation != _renderGeneration || !ReferenceEquals(renderer, _renderer))
        {
            return;
        }
        var size = renderer.PageSize(_model.CurrentPage);
        var width = PdfZoom.RenderWidth(size.Width, size.Height, _page.Width * RasterScale);
        var image = await renderer.RenderAsync(_model.CurrentPage, width);
        if (image is not null && generation == _renderGeneration && ReferenceEquals(renderer, _renderer))
        {
            _page.Source = image;
        }
    }

    private void GoTo(int page)
    {
        if (_model.GoTo(page))
        {
            ShowPage();
        }
    }

    private void JumpToMatch()
    {
        if (_model.HasDocument && _model.Search.CurrentPage is { } page)
        {
            GoTo(page);
        }
        Refresh();
    }
}
