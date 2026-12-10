using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;
using WinRT.Interop;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating card overlay for the Visual Window Switcher (AltTab Cards).
/// Aligns live DWM thumbnails to visible card slots and supports keyboard-first 2D grid navigation.
/// </summary>
public sealed partial class VisualSwitcherOverlayWindow : Window
{
    private readonly Action<string> _onQueryChanged;
    private readonly Action<VisualSwitcherDirection> _onMove;
    private readonly Action<int> _onQuickDigit;
    private readonly Action<int> _onActivateAt;
    private readonly Action _onActivateSelected;
    private readonly Action _onClose;
    private readonly Action<nint, IReadOnlyList<ThumbnailPlacement>> _onSyncThumbnails;
    private readonly List<(nint SourceHwnd, Border Slot)> _thumbnailSlots = [];
    private bool _syncing;
    private bool _allowClose;

    /// <summary>Creates the Visual Window Switcher overlay window.</summary>
    public VisualSwitcherOverlayWindow(
        Action<string> onQueryChanged,
        Action<VisualSwitcherDirection> onMove,
        Action<int> onQuickDigit,
        Action<int> onActivateAt,
        Action onActivateSelected,
        Action onClose,
        Action<nint, IReadOnlyList<ThumbnailPlacement>> onSyncThumbnails)
    {
        _onQueryChanged = onQueryChanged;
        _onMove = onMove;
        _onQuickDigit = onQuickDigit;
        _onActivateAt = onActivateAt;
        _onActivateSelected = onActivateSelected;
        _onClose = onClose;
        _onSyncThumbnails = onSyncThumbnails;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Native HWND of this overlay window.</summary>
    public nint Hwnd => WindowNative.GetWindowHandle(this);

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Focuses the live search box when the overlay opens.</summary>
    public void FocusSearch() => _ = SearchBox.Focus(FocusState.Programmatic);

    /// <summary>Renders the 2D window card grid and schedules live DWM thumbnail alignment.</summary>
    public void Render(VisualSwitcherModel model)
    {
        _syncing = true;
        try
        {
            if (!string.Equals(SearchBox.Text, model.Query, StringComparison.Ordinal))
            {
                SearchBox.Text = model.Query;
            }
        }
        finally
        {
            _syncing = false;
        }

        var cards = model.FilteredCards;
        CountBadgeText.Text = string.Format(
            CultureInfo.InvariantCulture,
            "{0} {1}",
            cards.Count,
            cards.Count == 1 ? "window" : "windows");

        _thumbnailSlots.Clear();
        CardsGrid.Children.Clear();
        CardsGrid.RowDefinitions.Clear();
        CardsGrid.ColumnDefinitions.Clear();

        for (var c = 0; c < VisualSwitcherMetrics.Columns; c++)
        {
            CardsGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }

        var rows = Math.Max(1, (cards.Count + VisualSwitcherMetrics.Columns - 1) / VisualSwitcherMetrics.Columns);
        for (var r = 0; r < rows; r++)
        {
            CardsGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }

        for (var i = 0; i < cards.Count; i++)
        {
            var card = cards[i];
            var isSelected = i == model.SelectedIndex;
            var cardElement = BuildCard(card, i, isSelected, out var thumbSlot);
            Grid.SetRow(cardElement, i / VisualSwitcherMetrics.Columns);
            Grid.SetColumn(cardElement, i % VisualSwitcherMetrics.Columns);
            CardsGrid.Children.Add(cardElement);
            _thumbnailSlots.Add((card.Hwnd, thumbSlot));
        }

        if (model.IsVisible)
        {
            DispatcherQueue.TryEnqueue(SyncThumbnailRects);
        }
    }

    /// <summary>Closes the window unconditionally during controller disposal.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        Close();
    }

    private void ConfigureWindowChrome()
    {
        var appWindow = AppWindow;
        if (appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        }

        appWindow.IsShownInSwitchers = false;
        appWindow.Resize(new SizeInt32(VisualSwitcherMetrics.OverlayWidth, VisualSwitcherMetrics.OverlayHeight));
        CenterOnPrimaryDisplay(appWindow);

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onClose();
            }
        };
    }

    private static void CenterOnPrimaryDisplay(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var x = work.X + Math.Max(0, (work.Width - VisualSwitcherMetrics.OverlayWidth) / 2);
        var y = work.Y + Math.Max(0, (work.Height - VisualSwitcherMetrics.OverlayHeight) / 2);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        CardsGrid.ColumnSpacing = FlashTokens.Space.M;
        CardsGrid.RowSpacing = FlashTokens.Space.M;
    }

    private void WireControls()
    {
        CloseButton.Click += (_, _) => _onClose();
        SearchBox.TextChanged += (_, _) =>
        {
            if (!_syncing)
            {
                _onQueryChanged(SearchBox.Text);
            }
        };
        CardsScroll.ViewChanged += (_, _) => SyncThumbnailRects();
        Root.PreviewKeyDown += OnRootPreviewKeyDown;
    }

    private void OnRootPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onClose();
            return;
        }
        if (e.Key == VirtualKey.Enter)
        {
            e.Handled = true;
            _onActivateSelected();
            return;
        }
        if (e.Key == VirtualKey.Tab)
        {
            e.Handled = true;
            var shift = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift) & CoreVirtualKeyStates.Down) != 0;
            _onMove(shift ? VisualSwitcherDirection.Previous : VisualSwitcherDirection.Next);
            return;
        }
        if (e.Key == VirtualKey.Left && string.IsNullOrEmpty(SearchBox.Text))
        {
            e.Handled = true;
            _onMove(VisualSwitcherDirection.Left);
            return;
        }
        if (e.Key == VirtualKey.Right && string.IsNullOrEmpty(SearchBox.Text))
        {
            e.Handled = true;
            _onMove(VisualSwitcherDirection.Right);
            return;
        }
        if (e.Key == VirtualKey.Up)
        {
            e.Handled = true;
            _onMove(VisualSwitcherDirection.Up);
            return;
        }
        if (e.Key == VirtualKey.Down)
        {
            e.Handled = true;
            _onMove(VisualSwitcherDirection.Down);
            return;
        }

        var ctrlDown = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control) & CoreVirtualKeyStates.Down) != 0;
        if ((ctrlDown || string.IsNullOrEmpty(SearchBox.Text)) && TryMapDigitKey(e.Key, out var digit))
        {
            e.Handled = true;
            _onQuickDigit(digit);
        }
    }

    private static bool TryMapDigitKey(VirtualKey key, out int digit)
    {
        if (key >= VirtualKey.Number1 && key <= VirtualKey.Number9)
        {
            digit = (key - VirtualKey.Number1) + 1;
            return true;
        }
        if (key >= VirtualKey.NumberPad1 && key <= VirtualKey.NumberPad9)
        {
            digit = (key - VirtualKey.NumberPad1) + 1;
            return true;
        }
        digit = 0;
        return false;
    }

    private Border BuildCard(VisualWindowCard card, int index, bool isSelected, out Border thumbSlot)
    {
        var fallbackLabel = new TextBlock
        {
            Text = card.ProcessName,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashTextSecondaryBrush"),
        };

        thumbSlot = new Border
        {
            Height = VisualSwitcherMetrics.ThumbnailHeight,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgWindowBrush"),
            Child = fallbackLabel,
        };

        var badgeText = index < 9
            ? string.Format(CultureInfo.InvariantCulture, "[{0}] {1}", index + 1, card.ProcessName)
            : card.ProcessName;
        if (card.IsMinimized)
        {
            badgeText = string.Concat(badgeText, " (Minimized)");
        }

        var metaStack = new StackPanel
        {
            Orientation = Orientation.Vertical,
            Spacing = FlashTokens.Space.Xs,
        };
        metaStack.Children.Add(new TextBlock
        {
            Text = card.Title,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });
        metaStack.Children.Add(new TextBlock
        {
            Text = badgeText,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = isSelected
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        });

        var content = new StackPanel
        {
            Orientation = Orientation.Vertical,
            Spacing = FlashTokens.Space.S,
        };
        content.Children.Add(thumbSlot);
        content.Children.Add(metaStack);

        var cardBorder = new Border
        {
            Padding = new Thickness(FlashTokens.Space.S),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgCardBrush"),
            BorderThickness = new Thickness(isSelected ? FlashTokens.Space.Xs : 0),
            BorderBrush = isSelected ? ResolveBrush("FlashAccentTextBrush") : null,
            Child = content,
        };

        var capturedIndex = index;
        cardBorder.PointerPressed += (_, _) => _onActivateAt(capturedIndex);
        return cardBorder;
    }

    private void SyncThumbnailRects()
    {
        if (_allowClose || Root.XamlRoot is null)
        {
            return;
        }

        var scale = Root.XamlRoot.RasterizationScale;
        var placements = new List<ThumbnailPlacement>(_thumbnailSlots.Count);
        var viewportTop = 0.0;
        var viewportBottom = Root.ActualHeight;
        var viewportLeft = 0.0;
        var viewportRight = Root.ActualWidth;
        if (CardsScroll.ActualWidth > 0 && CardsScroll.ActualHeight > 0)
        {
            try
            {
                var scrollPt = CardsScroll.TransformToVisual(Root).TransformPoint(new Point(0, 0));
                viewportLeft = Math.Max(0.0, scrollPt.X);
                viewportTop = Math.Max(0.0, scrollPt.Y);
                viewportRight = Math.Min(Root.ActualWidth, scrollPt.X + CardsScroll.ActualWidth);
                viewportBottom = Math.Min(Root.ActualHeight, scrollPt.Y + CardsScroll.ActualHeight);
            }
            catch
            {
                // Fall back to Root bounds if CardsScroll is not yet laid out.
            }
        }

        for (var i = 0; i < _thumbnailSlots.Count; i++)
        {
            var (sourceHwnd, slot) = _thumbnailSlots[i];
            if (slot.ActualWidth <= 0 || slot.ActualHeight <= 0)
            {
                continue;
            }
            try
            {
                var pt = slot.TransformToVisual(Root).TransformPoint(new Point(0, 0));
                var clippedLeft = Math.Max(pt.X, viewportLeft);
                var clippedTop = Math.Max(pt.Y, viewportTop);
                var clippedRight = Math.Min(pt.X + slot.ActualWidth, viewportRight);
                var clippedBottom = Math.Min(pt.Y + slot.ActualHeight, viewportBottom);
                if (clippedRight - clippedLeft < 4 || clippedBottom - clippedTop < 4)
                {
                    continue;
                }
                var left = (int)Math.Round(clippedLeft * scale);
                var top = (int)Math.Round(clippedTop * scale);
                var right = (int)Math.Round(clippedRight * scale);
                var bottom = (int)Math.Round(clippedBottom * scale);
                placements.Add(new ThumbnailPlacement(sourceHwnd, left, top, right, bottom));
            }
            catch
            {
                // Skip slots not yet in visual tree.
            }
        }

        _onSyncThumbnails(Hwnd, placements);
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
