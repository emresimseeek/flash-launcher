using Flash.App.Launcher;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>What the clipboard inspector needs from the app: a clip by id (read off the UI thread), a source's
/// display name from the app catalog, and the screen pin for an image file.</summary>
/// <param name="Read">Reads a clip from the core; it may block on the disk.</param>
/// <param name="NameOf">The display name of a clip's recorded source.</param>
/// <param name="PinImage">Pins an image file to the screen.</param>
internal sealed record ClipInspectorSource(Func<string, Clip> Read, Func<string?, string?> NameOf, Action<string> PinImage);

// The launcher's built-in surfaces at the Mac app's parity: the emoji grid, the calculator hero over the rows,
// and the clipboard history's studio (the list beside an inspector, and the kind filter in the search row).
public sealed partial class LauncherWindow
{
    private readonly EmojiGridHost _emojiHost = new();
    private readonly CalcHeroView _calcHero = new();
    private readonly ClipInspectorView _clipInspector = new();
    private ComboBox? _kindFilter;
    private Grid? _listColumns;
    private ClipPreviewLoader? _clipLoader;
    private bool _areSurfacesReady;
    private bool _isUpdatingKind;
    private IReadOnlyList<string> _kindFilterTags = [];
    private bool _isCalcHeroShown;
    private bool _isStudioShown;
    private string? _inspectedClip;
    private string _inspectedSubtitle = "";

    /// <summary>The clipboard inspector's reads and pin; the app connects it.</summary>
    internal ClipInspectorSource? ClipSource { get; set; }

    // The parts live beside the XAML's own: the inspector in the list's second column, the kind filter in the
    // search row's trailing slot, where the Clipboard hint is when the scope is not open.
    private void EnsureSurfaces()
    {
        if (_areSurfacesReady)
        {
            return;
        }
        _areSurfacesReady = true;
        if (Results.Parent is Grid columns)
        {
            _listColumns = columns;
            Grid.SetColumn(_clipInspector.Root, 1);
            columns.Children.Add(_clipInspector.Root);
        }
        _clipInspector.PinImage = path => ClipSource?.PinImage(path);
        _clipInspector.Root.PreviewKeyDown += OnSelectableTextKeyDown;
        var filter = new ComboBox
        {
            MinWidth = FlashTokens.RichUi.FilterMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        foreach (var kind in ClipKindFilters.All)
        {
            filter.Items.Add(ClipKindFilters.Title(kind));
        }
        filter.SelectedIndex = 0;
        AutomationProperties.SetAutomationId(filter, "flash.clipboard.filter");
        AutomationProperties.SetName(filter, ClipKindFilters.PickerName);
        filter.SelectionChanged += (_, _) =>
        {
            var index = filter.SelectedIndex;
            if (_isUpdatingKind || index < 0)
            {
                return;
            }
            if (index < ClipKindFilters.All.Count)
            {
                _session?.SetClipFilter(ClipKindFilters.All[index]);
            }
            else if (ClipTagFilter.TagAt(index, _kindFilterTags) is { } tag)
            {
                _session?.SetClipTag(tag);
            }
        };
        // The list closed by Enter, Esc or a click hands the keys back to the search field.
        filter.DropDownClosed += (_, _) => _ = DispatcherQueue.TryEnqueue(() => _ = Query.Focus(FocusState.Programmatic));
        Grid.SetColumn(filter, 4);
        SearchRow.Children.Add(filter);
        _kindFilter = filter;
        Panel.SizeChanged += (_, _) =>
        {
            if (_isStudioShown)
            {
                SizeStudio();
            }
        };
    }

    // Selecting the inspector's or a split detail's text with the pointer gives it the focus, and the keys would
    // stay there. Ctrl+C copies the selection where it is; every other key goes back to the search field and is
    // handled as if pressed there.
    private void OnSelectableTextKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (SurfaceKeys.KeepsInSelectedText((int)e.Key, Down(VirtualKey.Control)))
        {
            return;
        }
        _ = Query.Focus(FocusState.Programmatic);
        OnQueryKeyDown(Query, e);
    }

    /// <summary>Whether Tab on a typed root query opens Quick AI (<c>ai.quick_ai_tab</c>).</summary>
    internal Func<bool>? QuickAiTab { get; set; }

    /// <summary>Opens Quick AI asking the typed query.</summary>
    internal Action<string>? OpenQuickAi { get; set; }

    // The surface keys run before the field's own; what each does is the Kit's to decide.
    private bool SurfaceKey(KeyRoutedEventArgs e, bool control)
    {
        if (_session is not { } session)
        {
            return false;
        }
        var key = e.Key switch
        {
            VirtualKey.Tab => SurfaceKeyName.Tab,
            VirtualKey.P => SurfaceKeyName.P,
            _ => SurfaceKeyName.Other,
        };
        var state = new SurfaceKeyState(Down(VirtualKey.Shift), control, Down(VirtualKey.Menu), ActionsOpen?.Invoke() == true,
            _kindFilter is { IsDropDownOpen: true }, QuickAiTab?.Invoke() == true);
        switch (SurfaceKeys.Decide(key, state, session))
        {
            case SurfaceKeyAction.StepForward:
            case SurfaceKeyAction.StepBack:
                _ = session.StepFilter(backwards: state.IsShiftDown);
                _timing.Line("key name=tab to=filter");
                return true;
            case SurfaceKeyAction.OpenKindFilter:
                EnsureSurfaces();
                // The list takes the focus, so its arrows and Enter choose a kind; closing it gives the focus back.
                _ = _kindFilter!.Focus(FocusState.Keyboard);
                _kindFilter.IsDropDownOpen = true;
                _timing.Line("key name=ctrl-p to=filter");
                return true;
            case SurfaceKeyAction.OpenClipboard:
                _ = session.Tab();
                _timing.Line("key name=tab");
                return true;
            case SurfaceKeyAction.OpenQuickAi:
                OpenQuickAi?.Invoke(session.Text.Trim());
                _timing.Line("key name=tab to=quick-ai");
                return true;
            case SurfaceKeyAction.Swallow:
                return true;
            default:
                return false;
        }
    }

    // The emoji scope draws its grid in the plugin surface, the way the store does: the list and its banner give way.
    // A category or query with no emoji keeps the grid, so its pills stay and Tab can step on.
    private bool RenderEmoji()
    {
        if (_session is not { InEmojiScope: true } session)
        {
            return false;
        }
        EnsureSurfaces();
        session.EmojiColumns = EmojiGrid.Columns(_windowSize);
        _richUiHost.Clear();
        _heroBanner.Clear();
        SetHeroSlot(null);
        _gridHost.Reset();
        _pluginHost.Clear();
        // Set only when it changes: setting a border's child again takes the grid out of the tree and back.
        if (!ReferenceEquals(PluginSurface.Child, _emojiHost.Root))
        {
            PluginSurface.Child = _emojiHost.Root;
        }
        _emojiHost.Show(session);
        PluginSurface.Height = FlashTokens.Launcher.MaxVisibleRows * FlashTokens.Launcher.RowHeight;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        ShowSearchHint();
        ShowFooterWords(session.View == SessionView.Rows ? session.SelectedActions() : Array.Empty<RowAction>());
        Reframe(ContentNow());
        return true;
    }

    // The list's own surfaces, after its rows are filled: the calculator hero over them, or the studio beside them.
    private void ApplySurfaces(int calcRow, IReadOnlyList<RowAction> actions)
    {
        EnsureSurfaces();
        _emojiHost.Reset();
        // The studio first: leaving it puts the list's height back, which a hero shown now then shortens.
        ShowStudio();
        ShowCalcHero(calcRow, actions);
    }

    // The row the calculator hero shows, or -1; decided before the banner slot is filled, so the slot changes only
    // when its hero does.
    private int CalcHeroRow(bool listHero) =>
        listHero || _session is not { View: SessionView.Rows } session ? -1 : CalcHero.RowOf(session);

    // Setting a border's child again takes it out of the tree and back, so the slot is set only when it changes.
    private void SetHeroSlot(UIElement? hero)
    {
        if (!ReferenceEquals(PluginHeroSlot.Child, hero))
        {
            PluginHeroSlot.Child = hero;
        }
        PluginHeroSlot.Visibility = hero is null ? Visibility.Collapsed : Visibility.Visible;
    }

    // The hero shows the answer row and leaves the rows under it, including that row, as the Mac app does; the
    // rows give the hero its row slots, so the panel keeps its height.
    private void ShowCalcHero(int row, IReadOnlyList<RowAction> actions)
    {
        var session = _session!;
        if (row >= 0 && session.Block is { } block)
        {
            // The hint names the answer row's own actions, which are the footer's while that row is selected.
            var own = row == session.Selection ? actions : Array.Empty<RowAction>();
            var words = FooterWords.From(own, own.Any(a => a.NamesFrontApp) ? FrontAppName() : null);
            _calcHero.Show(CalcHero.From(block.Record(row), session.Text), CalcHero.Hint(words));
            Results.Height = Math.Min(block.Count, PluginHero.ListRowsBelow) * FlashTokens.Launcher.RowHeight;
            _isCalcHeroShown = true;
            return;
        }
        if (!_isCalcHeroShown)
        {
            return;
        }
        // The rows were filled while the hero was up; without it they take the standard height again.
        _isCalcHeroShown = false;
        if (session is { View: SessionView.Rows, IsHome: false, InPluginScope: false, Block: { } rows })
        {
            Results.Height = Math.Min(rows.Count, FlashTokens.Launcher.MaxVisibleRows) * FlashTokens.Launcher.RowHeight;
        }
    }

    // The clipboard history with rows is the studio: the list at its share of the panel beside the inspector, both
    // as tall as the studio panel leaves them.
    private void ShowStudio()
    {
        var session = _session!;
        var studio = session is { InClipboardScope: true, View: SessionView.Rows };
        if (studio != _isStudioShown && _listColumns is { } columns && columns.ColumnDefinitions.Count > 1)
        {
            columns.ColumnDefinitions[1].Width = studio ? new GridLength(1, GridUnitType.Star) : GridLength.Auto;
            if (!studio)
            {
                columns.ColumnDefinitions[0].Width = new GridLength(1, GridUnitType.Star);
            }
        }
        _clipInspector.Root.Visibility = studio ? Visibility.Visible : Visibility.Collapsed;
        var left = _isStudioShown && !studio;
        _isStudioShown = studio;
        if (studio)
        {
            SizeStudio();
            InspectSelection(session);
            return;
        }
        _inspectedClip = null;
        // The read clips are kept while the history is open, as on the Mac; leaving it or hiding lets them go.
        if (session.InClipboardScope)
        {
            _clipLoader?.Forget();
        }
        else
        {
            _clipLoader?.Clear();
        }
        if (left && session is { View: SessionView.Rows, IsHome: false, InPluginScope: false, Block: { } rows })
        {
            Results.Height = Math.Min(rows.Count, FlashTokens.Launcher.MaxVisibleRows) * FlashTokens.Launcher.RowHeight;
        }
    }

    private void SizeStudio()
    {
        if (_listColumns is { } columns && columns.ColumnDefinitions.Count > 1)
        {
            columns.ColumnDefinitions[0].Width = new GridLength(ClipStudio.ListWidth(Panel.ActualWidth));
        }
        var body = ClipStudio.BodyHeight(Panel.ActualHeight);
        Results.Height = body;
        _clipInspector.Root.Height = body;
    }

    // The inspector shows a kept clip at once, and otherwise the selected row until the clip is read. The read may
    // wait on the disk, so it runs off the UI thread, one at a time and latest first. Clip contents are never
    // logged.
    private void InspectSelection(SearchSession session)
    {
        if (session.Block is not { } block || session.Selection < 0 || session.Selection >= block.Count)
        {
            return;
        }
        var key = _itemKeyOf?.Invoke(block.QueryNo, block.BlockNo, (uint)session.Selection) ?? "";
        var id = RowActionRunner.ClipId(key);
        if (id is not null && id == _inspectedClip)
        {
            return;
        }
        _inspectedClip = id;
        var record = block.Record(session.Selection);
        _inspectedSubtitle = record.Subtitle;
        if (id is not null && ClipLoader() is { } loader)
        {
            if (loader.Request(id) is { } read)
            {
                ShowClip(read);
                return;
            }
        }
        else
        {
            _clipLoader?.Forget();
        }
        _clipInspector.Show(ClipPreviews.Placeholder(record.Title, record.Subtitle), InspectorFit);
    }

    // The inspector's width from the panel's, which is laid out before the inspector is when the studio first
    // shows a kept image.
    private ImageFit InspectorFit => new(
        Math.Max(Panel.ActualWidth - ClipStudio.ListWidth(Panel.ActualWidth), 0),
        Panel.XamlRoot?.RasterizationScale ?? 1.0);

    private ClipPreviewLoader? ClipLoader()
    {
        if (_clipLoader is not null || ClipSource is not { } source)
        {
            return _clipLoader;
        }
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var queue = DispatcherQueue;
        _clipLoader = new ClipPreviewLoader(
            id => ReadClip(source, id, home),
            work => _ = Task.Run(work),
            done =>
            {
                if (!queue.TryEnqueue(() => done()))
                {
                    AppLog.Info("clip preview dropped: the window's queue is shut down");
                }
            });
        _clipLoader.Ready += (_, read) => ShowClip(read);
        return _clipLoader;
    }

    // Only the source's display name and the age are filled in here: the app catalog lives on the UI thread, and
    // the age is the selected row's.
    private void ShowClip(ClipRead read)
    {
        var preview = ClipPreviews.Shown(read, ClipSource?.NameOf(read.SourceApp), ClipPreviews.CopiedAge(_inspectedSubtitle));
        _clipInspector.Show(preview, InspectorFit);
    }

    // Runs off the UI thread: the clip, its image's size and the whole preview are built here.
    private static ClipRead? ReadClip(ClipInspectorSource source, string id, string home)
    {
        Clip clip;
        try
        {
            clip = source.Read(id);
        }
        catch (FlashException e)
        {
            AppLog.Info($"clip preview not read kind={e.Kind}");
            return null;
        }
        var pixels = clip.Kind == ClipKind.Image ? PngPixels(clip.ImagePath) : null;
        return ClipPreviews.From(clip, new ClipFacts(pixels, home));
    }

    // Only the PNG header is read: the size is in its first chunk. A file that cannot be read has no size, and the
    // inspector then says the image is unavailable.
    private static (int Width, int Height)? PngPixels(string? path)
    {
        if (path is null || !File.Exists(path))
        {
            return null;
        }
        try
        {
            using var file = File.OpenRead(path);
            Span<byte> head = stackalloc byte[ClipPreviews.PngHeadLength];
            var read = file.ReadAtLeast(head, head.Length, throwOnEndOfStream: false);
            return ClipPreviews.PngSize(head[..read]);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info("clip preview image size not read");
            return null;
        }
    }

    // The kind filter shows in the clipboard scope only, on its current filter; a change from the session is not
    // the user's pick.
    private void ShowKindFilter()
    {
        if (_kindFilter is not { } filter)
        {
            return;
        }
        var shown = _session is { InClipboardScope: true } && !_multilineUp;
        filter.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        var tags = _session?.ClipTags ?? [];
        _isUpdatingKind = true;
        // The tag entries follow the rules read on scope entry; the kind entries never change.
        if (!tags.SequenceEqual(_kindFilterTags, StringComparer.Ordinal))
        {
            while (filter.Items.Count > ClipKindFilters.All.Count)
            {
                filter.Items.RemoveAt(filter.Items.Count - 1);
            }
            foreach (var tag in tags)
            {
                filter.Items.Add(ClipTagFilter.Title(tag));
            }
            _kindFilterTags = tags;
        }
        var index = _session is null ? 0 : ClipTagFilter.PickerIndex(_session.ClipFilter, _session.ClipTag, tags);
        if (filter.SelectedIndex != index)
        {
            filter.SelectedIndex = index;
        }
        _isUpdatingKind = false;
    }
}
