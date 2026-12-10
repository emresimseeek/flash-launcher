using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

/// <summary>
/// Manages M6b rich plugin UI surfaces inside <see cref="LauncherWindow"/> using only shared
/// Space Black Matte design tokens: split-view detail pane, header filter dropdown and pagination bar,
/// custom empty view, and non-blocking toast banner.
/// </summary>
internal sealed class PluginRichUiHost
{
    private readonly Border _splitContainer;
    private readonly StackPanel _splitBody;
    private readonly StackPanel _filterBar;
    private readonly ComboBox _filterBox;
    private readonly Button _loadMoreButton;
    private readonly Grid _emptyView;
    private readonly RowIconView _emptyIcon = new(FlashTokens.RichUi.EmptyIconSize);
    private readonly TextBlock _emptyTitle;
    private readonly TextBlock _emptyDescription;
    private readonly Border _toastBanner;
    private readonly ProgressRing _toastSpinner;
    private readonly TextBlock _toastTitle;
    private readonly TextBlock _toastMessage;

    private readonly List<string> _filterValues = [];
    private string _paginationCursor = "";
    private bool _updatingFilter;

    public PluginRichUiHost()
    {
        _splitBody = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            Padding = new Thickness(
                FlashTokens.Space.M,
                FlashTokens.Space.S,
                FlashTokens.Space.M,
                FlashTokens.Space.M),
        };
        var splitScroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = _splitBody,
        };
        _splitContainer = new Border
        {
            Width = FlashTokens.RichUi.SplitDetailMinWidth,
            Background = BrushOf("FlashBgWindowBrush"),
            BorderBrush = BrushOf("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0),
            Visibility = Visibility.Collapsed,
            Child = splitScroll,
        };
        AutomationProperties.SetAutomationId(_splitContainer, "flash.plugin.splitDetail");

        _filterBox = new ComboBox
        {
            MinWidth = FlashTokens.RichUi.FilterMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(_filterBox, "flash.plugin.filter");
        _filterBox.SelectionChanged += (_, _) =>
        {
            if (_updatingFilter)
            {
                return;
            }
            var idx = _filterBox.SelectedIndex;
            if (idx >= 0 && idx < _filterValues.Count)
            {
                FilterSelected?.Invoke(_filterValues[idx]);
            }
        };

        _loadMoreButton = SettingsUi.Button(
            "Load More",
            () =>
            {
                if (_paginationCursor.Length > 0)
                {
                    LoadMoreRequested?.Invoke(_paginationCursor);
                }
            },
            automationId: "flash.plugin.loadMore");
        _loadMoreButton.Visibility = Visibility.Collapsed;

        _filterBar = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(_filterBar, "flash.plugin.filterBar");
        _filterBar.Children.Add(_filterBox);
        _filterBar.Children.Add(_loadMoreButton);

        _emptyTitle = SettingsUi.Text("", "SettingsHeading");
        _emptyTitle.HorizontalAlignment = HorizontalAlignment.Center;
        _emptyDescription = SettingsUi.Note("");
        _emptyDescription.HorizontalAlignment = HorizontalAlignment.Center;
        _emptyDescription.TextAlignment = TextAlignment.Center;
        var emptyStack = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(FlashTokens.Space.M),
        };
        emptyStack.Children.Add(_emptyIcon.Root);
        emptyStack.Children.Add(_emptyTitle);
        emptyStack.Children.Add(_emptyDescription);
        _emptyView = new Grid
        {
            Background = BrushOf("FlashBgWindowBrush"),
            Visibility = Visibility.Collapsed,
        };
        _emptyView.Children.Add(emptyStack);
        AutomationProperties.SetAutomationId(_emptyView, "flash.plugin.emptyView");

        _toastSpinner = new ProgressRing
        {
            Width = FlashTokens.Space.M,
            Height = FlashTokens.Space.M,
            IsActive = false,
            Visibility = Visibility.Collapsed,
        };
        _toastTitle = new TextBlock
        {
            FontFamily = FontOf(FlashTokens.Font.Family.Ui),
            FontSize = FlashTokens.Font.Size.Footer,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Foreground = BrushOf("FlashToastTitleBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        _toastMessage = new TextBlock
        {
            FontFamily = FontOf(FlashTokens.Font.Family.Ui),
            FontSize = FlashTokens.Font.Size.Footer,
            Foreground = BrushOf("FlashToastMessageBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        var toastRow = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
            VerticalAlignment = VerticalAlignment.Center,
        };
        toastRow.Children.Add(_toastSpinner);
        toastRow.Children.Add(_toastTitle);
        toastRow.Children.Add(_toastMessage);
        _toastBanner = new Border
        {
            Height = FlashTokens.RichUi.ToastHeight,
            Padding = new Thickness(FlashTokens.RichUi.ToastPaddingH, 0, FlashTokens.RichUi.ToastPaddingH, 0),
            Margin = new Thickness(
                FlashTokens.Launcher.ContentInset,
                0,
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.S),
            Background = BrushOf("FlashToastBgBrush"),
            BorderBrush = BrushOf("FlashToastBorderBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.RichUi.ToastRadius),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Bottom,
            Visibility = Visibility.Collapsed,
            Child = toastRow,
        };
        AutomationProperties.SetAutomationId(_toastBanner, "flash.plugin.toast");
    }

    /// <summary>Raised when the user picks a filter option from the header dropdown.</summary>
    public event Action<string>? FilterSelected;

    /// <summary>Raised when the user clicks Load More for cursor pagination.</summary>
    public event Action<string>? LoadMoreRequested;

    /// <summary>Right-side split-view detail panel.</summary>
    public FrameworkElement SplitDetailRoot => _splitContainer;

    /// <summary>Header filter dropdown and pagination bar.</summary>
    public FrameworkElement FilterBarRoot => _filterBar;

    /// <summary>Custom empty-state overlay.</summary>
    public FrameworkElement EmptyViewRoot => _emptyView;

    /// <summary>Non-blocking in-launcher toast banner.</summary>
    public FrameworkElement ToastBannerRoot => _toastBanner;

    /// <summary>
    /// Applies the active plugin block's rich UI state and split detail runs; the filter dropdown shows
    /// <paramref name="pendingFilter"/> while the answer to that choice is on its way.
    /// </summary>
    public void Apply(PluginRichUiState state, int rowCount, IReadOnlyList<DocRun> detailRuns, string? pendingFilter = null)
    {
        SyncFilterBar(state, pendingFilter);
        SyncEmptyView(state, rowCount);
        SyncSplitDetail(state, rowCount, detailRuns);
    }

    /// <summary>Updates the non-blocking toast banner from <paramref name="toast"/> (or hides it when null).</summary>
    public void RenderToast(PluginToastEvent? toast)
    {
        if (toast is null)
        {
            _toastSpinner.IsActive = false;
            _toastBanner.Visibility = Visibility.Collapsed;
            return;
        }
        _toastTitle.Text = toast.Title;
        _toastMessage.Text = toast.Message;
        _toastMessage.Visibility = toast.Message.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        var animated = toast.Style == PluginToastStyle.Animated;
        _toastSpinner.IsActive = animated;
        _toastSpinner.Visibility = animated ? Visibility.Visible : Visibility.Collapsed;
        _toastTitle.Foreground = toast.Style == PluginToastStyle.Failure
            ? BrushOf("FlashStatusDangerBrush")
            : BrushOf("FlashToastTitleBrush");
        _toastBanner.Visibility = Visibility.Visible;
    }

    /// <summary>Clears all rich overlays (filter bar, empty view, split detail).</summary>
    public void Clear()
    {
        _filterBar.Visibility = Visibility.Collapsed;
        _filterBox.Visibility = Visibility.Collapsed;
        _loadMoreButton.Visibility = Visibility.Collapsed;
        _filterValues.Clear();
        _paginationCursor = "";
        _emptyView.Visibility = Visibility.Collapsed;
        _splitContainer.Visibility = Visibility.Collapsed;
        _splitBody.Children.Clear();
    }

    private void SyncFilterBar(PluginRichUiState state, string? pendingFilter)
    {
        var showFilter = state.ShowsFilter;
        var showMore = state.ShowsLoadMore;
        _paginationCursor = showMore ? state.PaginationCursor : "";
        if (!showFilter && !showMore)
        {
            _filterBar.Visibility = Visibility.Collapsed;
            _filterBox.Visibility = Visibility.Collapsed;
            _loadMoreButton.Visibility = Visibility.Collapsed;
            _filterValues.Clear();
            return;
        }

        _filterBar.Visibility = Visibility.Visible;
        if (showFilter)
        {
            _updatingFilter = true;
            try
            {
                _filterBox.PlaceholderText = state.FilterPlaceholder;
                _filterBox.Items.Clear();
                _filterValues.Clear();
                foreach (var opt in state.FilterOptions)
                {
                    _filterBox.Items.Add(opt.Title);
                    _filterValues.Add(opt.Value);
                }
                _filterBox.SelectedIndex = state.ChosenFilterIndex(pendingFilter);
            }
            finally
            {
                _updatingFilter = false;
            }
            _filterBox.Visibility = Visibility.Visible;
        }
        else
        {
            _filterBox.Visibility = Visibility.Collapsed;
        }
        _loadMoreButton.Visibility = showMore ? Visibility.Visible : Visibility.Collapsed;
    }

    private void SyncEmptyView(PluginRichUiState state, int rowCount)
    {
        if (rowCount > 0 || state.EmptyState is not { } empty)
        {
            _emptyView.Visibility = Visibility.Collapsed;
            return;
        }
        _emptyIcon.Bind(RowIcons.ForEmptyState(empty), selected: false);
        _emptyTitle.Text = empty.Title;
        _emptyDescription.Text = empty.Description;
        _emptyDescription.Visibility = empty.Description.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _emptyView.Visibility = Visibility.Visible;
    }

    private void SyncSplitDetail(PluginRichUiState state, int rowCount, IReadOnlyList<DocRun> runs)
    {
        if (!state.Info.SplitView || rowCount == 0)
        {
            _splitContainer.Visibility = Visibility.Collapsed;
            _splitBody.Children.Clear();
            return;
        }
        _splitContainer.Visibility = Visibility.Visible;
        RenderDocumentRuns(runs);
    }

    // Content first and the metadata pairs below it, as a label column and a value column.
    private void RenderDocumentRuns(IReadOnlyList<DocRun> runs)
    {
        _splitBody.Children.Clear();
        var layout = SplitDetailLayout.From(runs);
        if (layout.IsEmpty)
        {
            _splitBody.Children.Add(SettingsUi.Note("No details"));
            return;
        }
        foreach (var paragraph in layout.Content)
        {
            _splitBody.Children.Add(ParagraphView(paragraph));
        }
        if (layout.Metadata.Count > 0)
        {
            _splitBody.Children.Add(MetadataGrid(layout.Metadata));
        }
    }

    private static UIElement ParagraphView(DetailParagraph paragraph)
    {
        var text = SettingsUi.Text(paragraph.Text, paragraph.Kind switch
        {
            DetailParagraphKind.Heading => "SettingsHeading",
            DetailParagraphKind.Note => "SettingsNote",
            _ => "SettingsBody",
        });
        text.TextWrapping = TextWrapping.Wrap;
        if (paragraph.Kind != DetailParagraphKind.Code)
        {
            return text;
        }
        text.FontFamily = FontOf(FlashTokens.Font.Family.Mono);
        text.IsTextSelectionEnabled = true;
        return SettingsUi.Card(new Border
        {
            Padding = new Thickness(SettingsLayout.FieldPadding),
            Child = text,
        });
    }

    private static Grid MetadataGrid(IReadOnlyList<DetailPair> pairs)
    {
        var grid = new Grid
        {
            ColumnSpacing = FlashTokens.Space.M,
            RowSpacing = FlashTokens.Space.Xs,
            BorderBrush = BrushOf("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(0, FlashTokens.Launcher.DividerWidth, 0, 0),
            Padding = new Thickness(0, FlashTokens.Space.S, 0, 0),
        };
        AutomationProperties.SetAutomationId(grid, "flash.plugin.splitDetail.metadata");
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < pairs.Count; i++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var label = SettingsUi.Note(pairs[i].Label);
            var value = SettingsUi.Text(pairs[i].Value);
            value.TextWrapping = TextWrapping.Wrap;
            value.IsTextSelectionEnabled = true;
            Grid.SetRow(label, i);
            Grid.SetRow(value, i);
            Grid.SetColumn(value, 1);
            grid.Children.Add(label);
            grid.Children.Add(value);
        }
        return grid;
    }

    // Under NativeAOT a resource value may not surface as its projected type and a cast on it throws; a
    // missing brush draws nothing.
    private static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;

    // Built from the token's family list, the same fallback list the XAML token holds: under NativeAOT even
    // reading a font family out of the resources threw at startup, before any type test could run.
    private static FontFamily FontOf(IReadOnlyList<string> family) => new(string.Join(", ", family));
}
