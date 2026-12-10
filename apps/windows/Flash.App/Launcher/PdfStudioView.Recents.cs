using System.Collections.ObjectModel;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.PdfStudio;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

internal sealed partial class PdfStudioView
{
    // Previews kept for files the selection passes over again; a file's path and write time name its picture.
    private const int PreviewCacheLimit = 16;

    private readonly Grid _recentsPane = new() { ColumnSpacing = FlashTokens.Grid.Gap };
    private readonly ListView _recentList = new() { SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true, Width = FlashTokens.RichUi.SplitListWidth };
    private readonly Image _preview = new() { Stretch = Stretch.Uniform };
    private readonly TextBlock _previewName = SettingsUi.Text("", "SettingsBodyMedium");
    private readonly TextBlock _previewDetail = SettingsUi.Text("", "SettingsNote");
    private readonly TextBlock _recentsEmpty = SettingsUi.Text("No PDFs found in Desktop, Downloads or Documents. Browse or drop one here.", "SettingsNote");
    private readonly Dictionary<(string Path, DateTime Modified), ImageSource> _previews = [];
    private IDisposable? _previewSettle;
    private int _previewGeneration;

    private void BuildRecents()
    {
        WireDrawerKeys();
        _recentList.ItemTemplate = SettingsUi.TemplateOf("SettingsListRowTemplate");
        _recentList.ItemContainerStyle = SettingsUi.StyleOf("SettingsListItem");
        AutomationProperties.SetAutomationId(_recentList, "flash.pdfstudio.recents");
        AutomationProperties.SetName(_recentList, "Recent PDFs");
        _recentList.ContainerContentChanging += (_, args) =>
        {
            if (args.InRecycleQueue || args.Item is not int index || index >= _model.VisibleRecents.Count
                || args.ItemContainer?.ContentTemplateRoot is not Grid grid || grid.Children.Count != 2)
            {
                return;
            }
            var recent = _model.VisibleRecents[index];
            grid.Margin = new Thickness(SettingsLayout.RowPadding, 0, SettingsLayout.RowPadding, 0);
            if (grid.Children[0] is TextBlock title)
            {
                title.Text = recent.Name;
            }
            if (grid.Children[1] is TextBlock caption)
            {
                caption.Text = recent.Detail;
            }
            AutomationProperties.SetName(args.ItemContainer, $"{recent.Name}, {recent.Detail}");
            args.Handled = true;
        };
        _recentList.SelectionChanged += (_, _) =>
        {
            if (_recentList.SelectedIndex >= 0 && _recentList.SelectedIndex != _model.SelectedRecent)
            {
                _model.SelectRecent(_recentList.SelectedIndex);
                UpdatePreview();
            }
        };
        _recentList.ItemClick += (sender, e) =>
        {
            if (e.ClickedItem is int index && index < _model.VisibleRecents.Count)
            {
                _model.SelectRecent(index);
                _ = OpenAsync(_model.VisibleRecents[index].Path);
            }
        };
        var preview = new Grid { RowSpacing = FlashTokens.Space.Xs };
        preview.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        preview.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        preview.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var well = new Border { Style = VisualPaint.Well, Child = _preview, Padding = new Thickness(FlashTokens.Space.S) };
        AutomationProperties.SetName(_preview, "Preview");
        Grid.SetRow(_previewName, 1);
        Grid.SetRow(_previewDetail, 2);
        preview.Children.Add(well);
        preview.Children.Add(_previewName);
        preview.Children.Add(_previewDetail);
        _recentsPane.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _recentsPane.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(preview, 1);
        _recentsPane.Children.Add(_recentList);
        _recentsPane.Children.Add(_recentsEmpty);
        _recentsPane.Children.Add(preview);
        _body.Children.Add(_recentsPane);
    }

    private void ScanRecents()
    {
        var roots = _services.Roots();
        _ = Task.Run(() => PdfRecents.Scan(roots)).ContinueWith(
            done =>
            {
                if (done.IsCompletedSuccessfully)
                {
                    _model.SetRecents(done.Result);
                    FillRecents();
                }
            },
            TaskScheduler.FromCurrentSynchronizationContext());
    }

    private void FillRecents()
    {
        var items = new ObservableCollection<object>();
        for (var i = 0; i < _model.VisibleRecents.Count; i++)
        {
            items.Add(i);
        }
        _recentList.ItemsSource = items;
        _recentsEmpty.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        SyncRecentSelection();
    }

    private void SyncRecentSelection()
    {
        if (_model.VisibleRecents.Count > 0)
        {
            _recentList.SelectedIndex = _model.SelectedRecent;
            _recentList.ScrollIntoView(_recentList.SelectedItem);
        }
        UpdatePreview();
    }

    // The selected recent's first page. Arrowing through the list waits for the selection to settle, so the
    // files it only passes over are not read at all.
    private void UpdatePreview()
    {
        var generation = ++_previewGeneration;
        var recent = _model.HasDocument ? null : _model.SelectedRecentFile;
        _previewName.Text = recent?.Name ?? "";
        _previewDetail.Text = recent?.Detail ?? "";
        _previewSettle?.Dispose();
        _previewSettle = null;
        if (recent is null)
        {
            _preview.Source = null;
            return;
        }
        if (_previews.TryGetValue((recent.Path, recent.Modified), out var cached))
        {
            _preview.Source = cached;
            return;
        }
        _preview.Source = null;
        _previewSettle = _services.Timers.Once(PdfZoom.RenderSettle, () => _ = PreviewAsync(recent, generation));
    }

    private async Task PreviewAsync(PdfRecentFile recent, int generation)
    {
        try
        {
            var bytes = await Task.Run(() =>
            {
                var info = new FileInfo(recent.Path);
                return PdfRecents.CanPreview(info.Attributes, info.Length) ? File.ReadAllBytes(recent.Path) : null;
            });
            if (bytes is null || generation != _previewGeneration)
            {
                return;
            }
            using var renderer = await PdfPageRenderer.LoadAsync(bytes);
            if (renderer is null || generation != _previewGeneration)
            {
                return;
            }
            var size = renderer.PageSize(1);
            var wanted = Math.Max(_preview.ActualWidth, FlashTokens.RichUi.SplitDetailMinWidth) * RasterScale;
            var image = await renderer.RenderAsync(1, PdfZoom.RenderWidth(size.Width, size.Height, wanted));
            if (image is null)
            {
                return;
            }
            if (_previews.Count >= PreviewCacheLimit)
            {
                _previews.Clear();
            }
            _previews[(recent.Path, recent.Modified)] = image;
            if (generation == _previewGeneration)
            {
                _preview.Source = image;
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            AppLog.Info($"pdf studio preview failed kind={e.GetType().Name}");
        }
    }
}
