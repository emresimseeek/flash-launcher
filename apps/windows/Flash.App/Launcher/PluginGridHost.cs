using Flash.App.Look;
using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Flash.App.Launcher;

/// <summary>
/// The virtualized grid for plugin blocks with a grid or dashboard layout. One <see cref="ItemsRepeater"/>
/// stacks the visual lines (a full-width section header, the dashboard's hero, or one row of cells or KPI
/// cards), so only the lines near the viewport exist and recycled lines are rebound by index. A render with
/// the same block only restyles the parts whose selection changed, and a live update of the same shape
/// refills the lines on screen in place; the search field keeps keyboard focus throughout, as no part can
/// take it. A dashboard with visual primitives draws its own line kinds through the same lines, under a
/// backdrop tint, and its countdowns tick from one timer here, never from the plugin.
/// </summary>
internal sealed class PluginGridHost
{
    // Decoded bitmaps kept for lines scrolled back into view; each is at most one cell's size.
    private const int BitmapCapacity = 128;

    // Previews decode at full size, so only the few a dashboard shows at once are kept.
    private const int PreviewCapacity = 8;

    private readonly Grid _root;
    private readonly Border _backdrop;
    private readonly LinearGradientBrush _backdropTint = new() { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(0, 1) };
    private readonly ScrollViewer _scroll;
    private readonly ItemsRepeater _repeater;
    private readonly BulkObservableList<DisplayLine> _lines = new();
    private readonly PluginGridModel _model = new();
    private readonly Dictionary<Grid, LineView> _views = [];
    private readonly IconMemory<BitmapImage> _bitmaps = new(BitmapCapacity);
    private IconMemory<BitmapImage> _previews = new(PreviewCapacity);
    private GridImages? _images;
    private MetricAnnouncer? _announcer;
    private IHighContrastSettings? _contrast;
    private Symbol? _heroSymbol;
    private Action<int> _onPick = _ => { };
    private double _wellHeight;
    private int _decodePixels = 1;
    private DispatcherQueueTimer? _ticker;
    // Read at each bind: the user can turn animations off while the launcher is open.
    private readonly Windows.UI.ViewManagement.UISettings _uiSettings = new();
    private SpeedTestSurfaceView? _speedTest;
    private readonly SpeedTestNarrator _narrator = new();

    public PluginGridHost()
    {
        _repeater = new ItemsRepeater
        {
            Layout = new StackLayout { Spacing = FlashTokens.Grid.Gap },
            ItemsSource = _lines,
            Margin = new Thickness(
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.S,
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.M),
        };
        // Read through the settings helper: its cast attribute keeps the template usable in the trimmed app.
        _repeater.ItemTemplate = SettingsUi.TemplateOf("PluginGridLineTemplate");
        _repeater.ElementPrepared += OnElementPrepared;
        _repeater.ElementClearing += OnElementClearing;
        _repeater.SizeChanged += (_, e) =>
        {
            if (e.NewSize.Width != e.PreviousSize.Width)
            {
                Measure();
            }
        };
        _scroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = _repeater,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
        };
        AutomationProperties.SetAutomationId(_scroll, "flash.plugin.grid");
        _backdropTint.GradientStops.Add(new GradientStop { Offset = 0 });
        _backdropTint.GradientStops.Add(new GradientStop { Offset = 1 });
        // The tint washes the top of the panel and fades out; the cards scroll over it.
        _backdrop = new Border
        {
            Height = PluginHero.Height,
            VerticalAlignment = VerticalAlignment.Top,
            // No design value names a wash's strength yet; the quarter used for the panel's top stands in.
            Opacity = FlashTokens.Launcher.TopFraction,
            IsHitTestVisible = false,
            Visibility = Visibility.Collapsed,
            Background = _backdropTint,
        };
        _root = new Grid();
        _root.Children.Add(_backdrop);
        _root.Children.Add(_scroll);
        // Code-painted colours are picked for the panel's theme, so a theme switch paints them again.
        _root.ActualThemeChanged += (_, _) =>
        {
            ApplyBackdrop();
            RebindRealized();
            RepaintSpeedTest();
        };
    }

    private bool SpeedTestShown => _speedTest is { Root.Visibility: Visibility.Visible };

    /// <summary>The element placed in the launcher's plugin surface slot.</summary>
    public UIElement Root => _root;

    /// <summary>Connects the image resolver; a resolved reference redraws only the cells showing it.</summary>
    public void AttachImages(GridImages images)
    {
        _images = images;
        images.Resolved += OnImageResolved;
    }

    /// <summary>Connects the pacing of live value announcements; the window speaks what it passes on.</summary>
    public void AttachAnnouncer(MetricAnnouncer announcer) => _announcer = announcer;

    /// <summary>Follows the contrast theme, which changes how a swatch cell is painted.</summary>
    public void AttachContrast(IHighContrastSettings contrast)
    {
        _contrast = contrast;
        contrast.Changed += (_, _) =>
        {
            ApplyBackdrop();
            RebindRealized();
            RepaintSpeedTest();
        };
    }

    /// <summary>
    /// The launcher was hidden: nothing on it ticks until it shows a grid again, and a needle mid-swing is
    /// put on its reading.
    /// </summary>
    public void Pause()
    {
        _ticker?.Stop();
        _speedTest?.Settle();
    }

    /// <summary>The core finished fetching a plugin image that may be on screen.</summary>
    public void ImageReady(string plugin, string imageRef)
    {
        if (_images is null)
        {
            return;
        }
        var basePlugin = SearchSession.BasePluginId(plugin);
        // A refetch can land in the same file, so the bitmap decoded from it before is stale.
        if (string.Equals(basePlugin, _images.Plugin, StringComparison.Ordinal) && _images.KnownPath(imageRef) is { Length: > 0 } path)
        {
            _bitmaps.Forget(BitmapKey(path));
            _previews.Forget(path);
        }
        _ = _images.ImageReady(basePlugin, imageRef);
    }

    /// <summary>Shows the session's grid or dashboard block: binds it once, then only moves the highlight.</summary>
    public void Show(SearchSession session, Action<int> onPick)
    {
        _onPick = onPick;
        if (session.Block is not { Count: > 0 } block)
        {
            Reset();
            return;
        }
        var basePluginId = SearchSession.BasePluginId(session.PluginId);
        if (_images is not null)
        {
            _images.Plugin = basePluginId;
        }
        var update = _model.Update(session.PluginId, block, session.LayoutInfo, session.LayoutRecords, session.Selection, session.LiveRefresh);
        if (update is GridUpdate.Values or GridUpdate.Refresh or GridUpdate.Rebind)
        {
            _heroSymbol = _model.HeroRow >= 0 ? HeroView.SymbolOf(block.Record(_model.HeroRow)) : null;
            ApplyBackdrop();
        }
        if (_model.Geometry.SpeedTest is { } speed)
        {
            ShowSpeedTest(speed, update, session.LiveRefresh);
            return;
        }
        // A block that is no longer a speed test changed shape, so the switch below binds its lines again.
        LeaveSpeedTest();
        switch (update)
        {
            case GridUpdate.Rebind:
                _announcer?.Reset();
                Rebind(keepOffset: false);
                break;
            case GridUpdate.Refresh:
                Rebind(keepOffset: true);
                break;
            case GridUpdate.Values:
                RebindRealized();
                AnnounceChanges();
                break;
            case GridUpdate.Selection:
                Restyle(_model.PreviousSelection);
                Restyle(_model.Selection);
                BringSelectionIntoView();
                break;
            default:
                break;
        }
        // A countdown that ended while the panel was hidden reads done as soon as it shows again.
        Tick();
    }

    /// <summary>Drops the grid shown, so the next grid block binds from scratch.</summary>
    public void Reset()
    {
        _ticker?.Stop();
        _backdrop.Visibility = Visibility.Collapsed;
        LeaveSpeedTest();
        if (_model.Cells.Count == 0)
        {
            return;
        }
        _model.Reset();
        _lines.ClearAll();
        _images?.Clear();
        _previews = new(PreviewCapacity);
        _announcer?.Reset();
    }

    // The speed test replaces the lines: they are dropped while it shows, so the repeater holds nothing the
    // arrows could bring into view. A new block or plugin starts the surface over, which announces nothing
    // and places the needle without a swing; a refresh of the one shown swings it and announces what changed.
    private void ShowSpeedTest(SpeedTestRows speed, GridUpdate update, bool live)
    {
        if (_speedTest is null)
        {
            _speedTest = new SpeedTestSurfaceView(row => _onPick(row));
            _root.Children.Add(_speedTest.Root);
        }
        var view = _speedTest;
        if (!SpeedTestShown)
        {
            foreach (var line in _views.Values)
            {
                line.Unbind();
            }
            _lines.ClearAll();
            _scroll.Visibility = Visibility.Collapsed;
            view.Root.Visibility = Visibility.Visible;
        }
        switch (update)
        {
            case GridUpdate.None:
                return;
            case GridUpdate.Selection:
                view.Select(_model.Selection);
                return;
            case GridUpdate.Rebind:
                _announcer?.Reset();
                _narrator.Forget();
                view.Reset();
                break;
            default:
                break;
        }
        var cells = _model.Cells;
        var reading = SpeedTestReading.Read(
            speed,
            _model.RichUi.Visuals,
            _model.Metrics,
            row => row < cells.Count ? cells[row].Title : "",
            row => row < cells.Count ? cells[row].Subtitle : "");
        view.Bind(reading, speed.Dial, _model.Selection, Theme, animate: _uiSettings.AnimationsEnabled);
        if (_narrator.Show(reading, live) is { } text)
        {
            _announcer?.Offer(text);
        }
    }

    // A phase still waiting in the announcer belongs to the surface being left, so it is dropped with it.
    private void LeaveSpeedTest()
    {
        if (!SpeedTestShown)
        {
            return;
        }
        _narrator.Forget();
        _announcer?.Reset();
        _speedTest!.Reset();
        _speedTest.Root.Visibility = Visibility.Collapsed;
        _scroll.Visibility = Visibility.Visible;
    }

    private void RepaintSpeedTest()
    {
        if (SpeedTestShown)
        {
            _speedTest!.Repaint(Theme, animate: _uiSettings.AnimationsEnabled);
        }
    }

    // A Reset makes the repeater start again at offset 0, so a refreshed block of the same plugin and layout
    // puts the offset back (the Mac grid keeps it across a reload too), and only then shows the selection.
    // Every line is unbound first: until the repeater prepares them again they must not resolve images of the
    // old block.
    private void Rebind(bool keepOffset)
    {
        var offset = keepOffset ? _scroll.VerticalOffset : 0;
        foreach (var view in _views.Values)
        {
            view.Unbind();
        }
        Measure();
        _lines.ReplaceAll(Enumerable.Range(0, _model.Geometry.Lines.Count).Select(i => new DisplayLine(i)));
        _repeater.UpdateLayout();
        _ = _scroll.ChangeView(null, offset, null, true);
        _ = _scroll.DispatcherQueue.TryEnqueue(BringSelectionIntoView);
    }

    // The same lines with new contents: every realized line takes its new data where it stands, so a live
    // update neither rebuilds the tree nor moves the scroll; lines out of view bind when they are prepared.
    private void RebindRealized()
    {
        foreach (var view in _views.Values)
        {
            if (view.Index >= 0)
            {
                Bind(view, view.Index);
            }
        }
    }

    private void AnnounceChanges()
    {
        if (_announcer is null)
        {
            return;
        }
        var cells = _model.Cells;
        var text = PluginMetrics.ChangedAnnouncement(
            _model.PreviousMetrics,
            _model.Metrics,
            row => row < cells.Count ? cells[row].Title : "",
            _model.Selection,
            _model.HeroRow);
        if (text is not null)
        {
            _announcer.Offer(text);
        }
    }

    // Cell sizes follow the repeater's width and the core's columns and aspect; realized lines resize in place.
    private void Measure()
    {
        var cellWidth = GridMetrics.CellWidth(_repeater.ActualWidth, _model.Geometry.Columns, FlashTokens.Grid.Gap);
        var well = Math.Max(cellWidth - (2 * (FlashTokens.Space.S + FlashTokens.Launcher.DividerWidth)), 0);
        _wellHeight = GridMetrics.ImageHeight(well, _model.Info.AspectW, _model.Info.AspectH);
        var decode = GridMetrics.DecodePixels(well, _wellHeight, _scroll.XamlRoot?.RasterizationScale ?? 1.0);
        // The first show can measure before the repeater has a width; images decoded then are redone at the real size.
        var redecode = decode != _decodePixels;
        _decodePixels = decode;
        foreach (var view in _views.Values)
        {
            view.SetWellHeight(_wellHeight);
            if (redecode && view.Index >= 0)
            {
                foreach (var cell in view.Cells)
                {
                    if (cell.Row >= 0)
                    {
                        ApplyImage(cell);
                    }
                }
            }
        }
    }

    private void OnElementPrepared(ItemsRepeater sender, ItemsRepeaterElementPreparedEventArgs args)
    {
        if (args.Element is not Grid root)
        {
            AppLog.Warn($"grid line not prepared type={args.Element?.GetType().Name}");
            return;
        }
        if (!_views.TryGetValue(root, out var view))
        {
            view = new LineView(root, row => _onPick(row));
            _views[root] = view;
        }
        Bind(view, args.Index);
    }

    private VisualTheme Theme => new(_root.ActualTheme == ElementTheme.Dark, _contrast?.HighContrast ?? false);

    private static long Now() => DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();

    private VisualContext Context() =>
        new(_model.Cells, _model.Metrics, _model.RichUi, _model.Selection, Theme, Now(), VisualImage);

    // The backdrop's tint fades from the token colour to the same colour fully transparent, so the fade
    // never darkens on its way out.
    private void ApplyBackdrop()
    {
        var theme = Theme;
        if (_model.Geometry.IsVisualDashboard
            && !theme.HighContrast
            && _model.RichUi.Visuals.Backdrop is { } backdrop
            && VisualPalette.Backdrop(backdrop.TokenId, theme.Dark) is { } rgb)
        {
            var tint = TokenColor.FromRgb(rgb);
            var clear = tint;
            clear.A = 0;
            _backdropTint.GradientStops[0].Color = tint;
            _backdropTint.GradientStops[1].Color = clear;
            _backdrop.Visibility = Visibility.Visible;
        }
        else
        {
            _backdrop.Visibility = Visibility.Collapsed;
        }
    }

    // One timer serves every countdown on screen. It runs only while a realized line shows one that still
    // counts, and it is armed for the moment the soonest of them changes its seconds; a new interval
    // restarts a running timer from now, so each arming counts from the time it was read.
    private void UpdateTicker()
    {
        var shown = _views.Values.Where(view => view.Index >= 0).SelectMany(view => view.Countdowns);
        if (CountdownClock.NextDelayMs(shown, Now()) is not { } delay)
        {
            _ticker?.Stop();
            return;
        }
        if (_ticker is null)
        {
            _ticker = _root.DispatcherQueue.CreateTimer();
            _ticker.Tick += (_, _) => Tick();
        }
        _ticker.Interval = TimeSpan.FromMilliseconds(delay);
        if (!_ticker.IsRunning)
        {
            _ticker.Start();
        }
    }

    private void Tick()
    {
        var now = Now();
        foreach (var view in _views.Values)
        {
            if (view.Index >= 0)
            {
                view.Tick(now);
            }
        }
        UpdateTicker();
    }

    // A preview's reference opens through the same resolver as a grid cell's image. The core only reports a
    // file ready once it sniffs as PNG, GIF or JPEG, so a bitmap reads every one. Previews keep their own
    // memory: they decode at full size, and a grid thumbnail of the same file must not take that bitmap.
    private ImageSource? VisualImage(string imageRef)
    {
        if (_images is null || _images.State(imageRef, out var path) != GridImageState.Ready)
        {
            return null;
        }
        return _previews.Get(path, _ => new BitmapImage { AutoPlay = false, UriSource = new Uri(path) });
    }

    private void OnElementClearing(ItemsRepeater sender, ItemsRepeaterElementClearingEventArgs args)
    {
        if (args.Element is Grid root && _views.TryGetValue(root, out var view))
        {
            view.Unbind();
        }
    }

    private void Bind(LineView view, int index)
    {
        var geometry = _model.Geometry;
        if (index < 0 || index >= geometry.Lines.Count)
        {
            view.Unbind();
            return;
        }
        view.Index = index;
        var line = geometry.Lines[index];
        if (geometry.IsVisualDashboard
            && (line.Kind != GridLineKind.Plain
                || (line.IsHero && DashboardVisuals.HasVisual(_model.RichUi.Visuals, geometry.RowAt(line.FirstRow)))))
        {
            view.ShowVisual(line, geometry, Context());
            // A countdown scrolled into view wakes the timer; one that is done or off screen does not.
            if (view.Countdowns.Any())
            {
                UpdateTicker();
            }
            return;
        }
        if (line.IsHero)
        {
            var row = geometry.RowAt(line.FirstRow);
            var metric = _model.Metrics.GetValueOrDefault(row);
            view.ShowHero(new HeroBinding(_model.Cells[row], metric, _heroSymbol, VisualIcons.ForDashboardHero(_model.RichUi, row, metric, Theme), row == _model.Selection), _onPick);
            return;
        }
        var dashboard = _model.Info.Kind == BlockLayoutKind.Dashboard;
        view.EnsureColumns(geometry.Columns, dashboard);
        view.SetWellHeight(_wellHeight);
        if (line.IsHeader)
        {
            view.ShowHeader(line.Title);
            return;
        }
        view.ShowCells(line.Count);
        var fit = GridMetrics.FitOf(_model.Info) == GridImageFit.Fill ? Stretch.UniformToFill : Stretch.Uniform;
        var highContrast = _contrast?.HighContrast ?? false;
        for (var c = 0; c < line.Count; c++)
        {
            var data = _model.Cells[geometry.RowAt(line.FirstRow + c)];
            var selected = data.Row == _model.Selection;
            if (dashboard)
            {
                var metric = _model.Metrics.GetValueOrDefault(data.Row);
                view.Cards[c].Bind(data, metric, RowIcons.ForCard(_model.RichUi, data.Row, metric), selected);
                continue;
            }
            var cell = view.Cells[c];
            cell.Bind(data, fit, highContrast);
            cell.SetSelected(selected);
            // Before the first width is known no image is opened; the measure that follows applies them.
            if (_decodePixels > 1)
            {
                ApplyImage(cell);
            }
        }
    }

    private void ApplyImage(CellView cell)
    {
        if (_images is null || _images.State(cell.ImageRef, out var path) != GridImageState.Ready)
        {
            cell.Image.Source = null;
            return;
        }
        cell.Image.Source = _bitmaps.Get(BitmapKey(path), _ => new BitmapImage
        {
            DecodePixelWidth = _decodePixels,
            AutoPlay = false,
            UriSource = new Uri(path),
        });
    }

    private string BitmapKey(string path) => $"{_decodePixels}|{path}";

    private void OnImageResolved(string imageRef)
    {
        foreach (var view in _views.Values)
        {
            if (view.Index < 0)
            {
                continue;
            }
            view.Visual?.ImageResolved(imageRef, VisualImage);
            foreach (var cell in view.Cells)
            {
                if (cell.Row >= 0 && string.Equals(cell.ImageRef, imageRef, StringComparison.Ordinal))
                {
                    ApplyImage(cell);
                }
            }
        }
    }

    private void Restyle(int row)
    {
        if (row < 0 || row >= _model.Cells.Count)
        {
            return;
        }
        var line = _model.Geometry.LineOf(row);
        if (_repeater.TryGetElement(line) is Grid root && _views.TryGetValue(root, out var view) && view.Index == line)
        {
            view.SetSelected(_model.Geometry.ColumnOf(row), row == _model.Selection);
        }
    }

    // The documented way for a virtualized item: realize its line, lay it out, then ask the scroller.
    // Only a line partly outside the viewport scrolls, to the edge it left by.
    private void BringSelectionIntoView()
    {
        // A queued call can land after the speed test took the lines away.
        if (_model.Cells.Count == 0 || SpeedTestShown)
        {
            return;
        }
        var element = _repeater.GetOrCreateElement(_model.Geometry.LineOf(_model.Selection));
        element.UpdateLayout();
        var top = element.TransformToVisual(_scroll).TransformPoint(default).Y;
        var bottom = top + element.ActualSize.Y;
        if (top >= 0 && bottom <= _scroll.ViewportHeight)
        {
            return;
        }
        element.StartBringIntoView(new BringIntoViewOptions
        {
            AnimationDesired = false,
            VerticalAlignmentRatio = top < 0 ? 0 : 1,
        });
    }

    /// <summary>The parts of one recycled line element: a header, the hero, or a row of cells or cards.</summary>
    private sealed class LineView
    {
        private readonly Grid _root;
        private readonly TextBlock _header;
        private readonly Action<int> _onPick;
        private HeroView? _hero;
        private VisualLineView? _visual;

        public LineView(Grid root, Action<int> onPick)
        {
            _root = root;
            _onPick = onPick;
            _root.ColumnSpacing = FlashTokens.Grid.Gap;
            _header = new TextBlock
            {
                Style = SettingsUi.StyleOf("PluginGridHeaderStyle"),
                Height = FlashTokens.Launcher.SectionHeaderHeight,
            };
            _root.Children.Add(_header);
        }

        public int Index { get; set; } = -1;

        public List<CellView> Cells { get; } = [];

        public List<MetricCardView> Cards { get; } = [];

        /// <summary>The visual dashboard parts, made the first time this line shows one.</summary>
        public VisualLineView? Visual => _visual;

        /// <summary>The countdowns this line shows, running or done.</summary>
        public IEnumerable<PluginCountdown> Countdowns => _visual is { Active: true } visual ? visual.Countdowns : [];

        public void ShowVisual(GridLine line, GridGeometry geometry, VisualContext context)
        {
            if (_visual is null)
            {
                _visual = new VisualLineView(_onPick);
                Grid.SetColumnSpan(_visual.Root, Math.Max(_root.ColumnDefinitions.Count, 1));
                _root.Children.Add(_visual.Root);
            }
            _hero?.Unbind();
            HideHeaderAndCells();
            _visual.Bind(line, geometry, context);
        }

        public void Tick(long nowEpochMs) => _visual?.Tick(nowEpochMs);

        public void EnsureColumns(int columns, bool cards)
        {
            if (cards ? Cards.Count == columns && Cells.Count == 0 : Cells.Count == columns && Cards.Count == 0)
            {
                return;
            }
            foreach (var cell in Cells)
            {
                _ = _root.Children.Remove(cell.Card);
            }
            foreach (var card in Cards)
            {
                _ = _root.Children.Remove(card.Card);
            }
            Cells.Clear();
            Cards.Clear();
            _root.ColumnDefinitions.Clear();
            for (var c = 0; c < columns; c++)
            {
                _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                FrameworkElement element;
                if (cards)
                {
                    var card = new MetricCardView(_onPick);
                    Cards.Add(card);
                    element = card.Card;
                }
                else
                {
                    var cell = new CellView(_onPick);
                    Cells.Add(cell);
                    element = cell.Card;
                }
                Grid.SetColumn(element, c);
                _root.Children.Add(element);
            }
            Grid.SetColumnSpan(_header, columns);
            if (_hero is not null)
            {
                Grid.SetColumnSpan(_hero.Card, columns);
            }
            if (_visual is not null)
            {
                Grid.SetColumnSpan(_visual.Root, columns);
            }
        }

        public void SetWellHeight(double height)
        {
            foreach (var cell in Cells)
            {
                cell.Well.Height = height;
            }
        }

        public void ShowHero(HeroBinding binding, Action<int> onPick)
        {
            if (_hero is null)
            {
                _hero = new HeroView();
                Grid.SetColumnSpan(_hero.Card, Math.Max(_root.ColumnDefinitions.Count, 1));
                _root.Children.Add(_hero.Card);
            }
            HideHeaderAndCells();
            HideVisual();
            _hero.Bind(binding, onPick);
        }

        public void ShowHeader(string title)
        {
            _hero?.Unbind();
            HideVisual();
            _header.Text = title;
            _header.Visibility = Visibility.Visible;
            ShowParts(0);
        }

        public void ShowCells(int count)
        {
            _hero?.Unbind();
            HideVisual();
            _header.Visibility = Visibility.Collapsed;
            _header.Text = "";
            ShowParts(count);
        }

        public void SetSelected(int column, bool selected)
        {
            if (_visual is { Active: true } visual)
            {
                visual.SetSelected(column, selected);
            }
            else if (_hero is { Row: >= 0 } hero)
            {
                hero.SetSelected(selected);
            }
            else if (column < Cards.Count && Cards[column].Row >= 0)
            {
                Cards[column].SetSelected(selected);
            }
            else if (column < Cells.Count && Cells[column].Row >= 0)
            {
                Cells[column].SetSelected(selected);
            }
        }

        public void Unbind()
        {
            Index = -1;
            HideVisual();
            _hero?.Unbind();
            foreach (var cell in Cells)
            {
                cell.Unbind();
            }
            foreach (var card in Cards)
            {
                card.Unbind();
            }
        }

        private void HideVisual() => _visual?.Unbind();

        private void HideHeaderAndCells()
        {
            _header.Visibility = Visibility.Collapsed;
            _header.Text = "";
            ShowParts(0);
        }

        // The first count cells or cards show; the rest of a recycled line drop what they held.
        private void ShowParts(int count)
        {
            for (var c = count; c < Cells.Count; c++)
            {
                Cells[c].Unbind();
            }
            for (var c = count; c < Cards.Count; c++)
            {
                Cards[c].Unbind();
            }
        }
    }

    /// <summary>The parts of one cell: a card with a well (an image, a glyph or a swatch) and a title.</summary>
    private sealed class CellView
    {
        // Styles carry the theme brushes, so a selection change only swaps which style a part uses.
        private static readonly Style _cardStyle = SettingsUi.StyleOf("PluginGridCardStyle");
        private static readonly Style _cardSelectedStyle = SettingsUi.StyleOf("PluginGridCardSelectedStyle");
        private static readonly Style _swatchCardStyle = SettingsUi.StyleOf("PluginGridSwatchCardStyle");
        private static readonly Style _swatchCardSelectedStyle = SettingsUi.StyleOf("PluginGridSwatchCardSelectedStyle");
        private static readonly Style _wellStyle = SettingsUi.StyleOf("PluginGridWellStyle");
        private static readonly Style _swatchWellStyle = SettingsUi.StyleOf("PluginGridSwatchWellStyle");
        private static readonly Style _titleStyle = SettingsUi.StyleOf("PluginGridTitleStyle");
        private static readonly Style _titleSelectedStyle = SettingsUi.StyleOf("PluginGridTitleSelectedStyle");
        private static readonly Style _lightInkStyle = SettingsUi.StyleOf("PluginGridTitleLightInkStyle");
        private static readonly Style _darkInkStyle = SettingsUi.StyleOf("PluginGridTitleDarkInkStyle");

        private readonly TextBlock _glyph;
        private SolidColorBrush? _swatchBrush;
        private (SwatchPaint Paint, SwatchInk Ink) _look = (SwatchPaint.None, SwatchInk.Theme);

        public CellView(Action<int> onPick)
        {
            Image = new Image { Stretch = Stretch.Uniform };
            _glyph = new TextBlock { Style = SettingsUi.StyleOf("PluginGridGlyphStyle"), Visibility = Visibility.Collapsed };
            var content = new Grid();
            content.Children.Add(Image);
            content.Children.Add(_glyph);
            Well = new Border { Style = _wellStyle, Child = content };
            Title = new TextBlock { Height = FlashTokens.Grid.TitleHeight };
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            stack.Children.Add(Well);
            stack.Children.Add(Title);
            Card = new Border
            {
                BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
                Padding = new Thickness(FlashTokens.Space.S),
                Child = stack,
                IsTabStop = false,
                AllowFocusOnInteraction = false,
            };
            // A tap selects and opens like Enter; the card never takes focus, so typing goes on in the field.
            Card.Tapped += (_, e) =>
            {
                if (Row >= 0)
                {
                    e.Handled = true;
                    onPick(Row);
                }
            };
            SetSelected(false);
        }

        public Border Card { get; }

        public Border Well { get; }

        public Image Image { get; }

        public TextBlock Title { get; }

        public int Row { get; private set; } = -1;

        public string ImageRef { get; private set; } = "";

        public void Bind(GridCell cell, Stretch fit, bool highContrast)
        {
            Row = cell.Row;
            ImageRef = cell.ImageRef;
            Title.Text = cell.Title;
            Image.Stretch = fit;
            Card.Visibility = Visibility.Visible;
            _glyph.Text = cell.GlyphText;
            _glyph.Visibility = cell.GlyphText.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            _look = SwatchLook.For(cell, highContrast);
            // One brush per cell, recoloured on every bind, so a recycled cell never keeps an old swatch.
            if (cell.Swatch is { } rgb)
            {
                _swatchBrush ??= TokenColor.Brush(rgb);
                _swatchBrush.Color = TokenColor.FromRgb(rgb);
            }
            // A local background outranks the style's, and clearing it hands the theme brush back.
            Well.Style = _look.Paint == SwatchPaint.None ? _wellStyle : _swatchWellStyle;
            Paint(Well, _look.Paint != SwatchPaint.None);
            Paint(Card, _look.Paint == SwatchPaint.Card);
            AutomationProperties.SetName(Card, cell.Subtitle.Length > 0 ? $"{cell.Title}, {cell.Subtitle}" : cell.Title);
        }

        public void Unbind()
        {
            Row = -1;
            ImageRef = "";
            Image.Source = null;
            _glyph.Text = "";
            _glyph.Visibility = Visibility.Collapsed;
            _look = (SwatchPaint.None, SwatchInk.Theme);
            Well.Style = _wellStyle;
            Well.ClearValue(Border.BackgroundProperty);
            Card.ClearValue(Border.BackgroundProperty);
            Card.Visibility = Visibility.Collapsed;
        }

        private void Paint(Border part, bool swatch)
        {
            if (swatch)
            {
                part.Background = _swatchBrush;
            }
            else
            {
                part.ClearValue(Border.BackgroundProperty);
            }
        }

        public void SetSelected(bool selected)
        {
            var swatchCard = _look.Paint == SwatchPaint.Card;
            Card.Style = swatchCard
                ? selected ? _swatchCardSelectedStyle : _swatchCardStyle
                : selected ? _cardSelectedStyle : _cardStyle;
            Title.Style = _look.Ink switch
            {
                SwatchInk.Light => _lightInkStyle,
                SwatchInk.Dark => _darkInkStyle,
                _ => selected ? _titleSelectedStyle : _titleStyle,
            };
        }
    }
}
