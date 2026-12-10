using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for the Scrolling Capture Stitcher.
/// </summary>
public sealed partial class ScrollStitcherHudWindow : Window
{
    private readonly Action _onPasteClipboard;
    private readonly Action<IReadOnlyList<string>> _onAddFiles;
    private readonly Action<int, int> _onMoveFrame;
    private readonly Action<int> _onRemoveFrame;
    private readonly Action<int, int> _onNudgeOverlap;
    private readonly Action<int, int> _onAdjustSticky;
    private readonly Action _onCopyPng;
    private readonly Action _onSavePng;
    private readonly Action _onClear;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the Scrolling Capture Stitcher HUD window.</summary>
    public ScrollStitcherHudWindow(
        Action onPasteClipboard,
        Action<IReadOnlyList<string>> onAddFiles,
        Action<int, int> onMoveFrame,
        Action<int> onRemoveFrame,
        Action<int, int> onNudgeOverlap,
        Action<int, int> onAdjustSticky,
        Action onCopyPng,
        Action onSavePng,
        Action onClear,
        Action onHide)
    {
        _onPasteClipboard = onPasteClipboard;
        _onAddFiles = onAddFiles;
        _onMoveFrame = onMoveFrame;
        _onRemoveFrame = onRemoveFrame;
        _onNudgeOverlap = onNudgeOverlap;
        _onAdjustSticky = onAdjustSticky;
        _onCopyPng = onCopyPng;
        _onSavePng = onSavePng;
        _onClear = onClear;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="ScrollStitcherModel"/> state to the HUD.</summary>
    public void Render(ScrollStitcherModel model)
    {
        HeaderStatusText.Text = model.FormatSummary();
        StickyHeaderText.Text = string.Format(CultureInfo.InvariantCulture, "Header: {0}px", model.StickyHeaderPx);
        StickyFooterText.Text = string.Format(CultureInfo.InvariantCulture, "Footer: {0}px", model.StickyFooterPx);

        var hasFrames = model.Frames.Count > 0;
        CopyPngButton.IsEnabled = hasFrames;
        SavePngButton.IsEnabled = hasFrames;
        ClearButton.IsEnabled = hasFrames;

        if (!string.IsNullOrWhiteSpace(model.StatusMessage))
        {
            BannerText.Text = model.StatusMessage;
            BannerText.Visibility = Visibility.Visible;
        }
        else if (model.WasHeightCapped)
        {
            BannerText.Text = "Output capped at 16,384 px for memory safety";
            BannerText.Visibility = Visibility.Visible;
        }
        else
        {
            BannerText.Text = string.Empty;
            BannerText.Visibility = Visibility.Collapsed;
        }

        FramesPanel.Children.Clear();
        for (var i = 0; i < model.Frames.Count; i++)
        {
            FramesPanel.Children.Add(BuildFrameRow(model.Frames[i], model.Frames.Count));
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
        appWindow.Resize(new SizeInt32(ScrollStitcherMetrics.WindowWidth, ScrollStitcherMetrics.WindowHeight));
        PositionBottomRight(appWindow);

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onHide();
            }
        };
    }

    private static void PositionBottomRight(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var margin = (int)FlashTokens.Space.L;
        var x = work.X + Math.Max(0, work.Width - ScrollStitcherMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - ScrollStitcherMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.S;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        DropZone.Padding = new Thickness(FlashTokens.Space.M);
        DropZone.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
        InputBar.Spacing = FlashTokens.Space.S;
        StickyBar.Spacing = FlashTokens.Space.Xs;
        FramesPanel.Spacing = FlashTokens.Space.Xs;
        ExportBar.Spacing = FlashTokens.Space.S;
    }

    private void WireControls()
    {
        HideButton.Click += (_, _) => _onHide();
        PasteButton.Click += (_, _) => _onPasteClipboard();
        AddFilesButton.Click += async (_, _) => await PickImagesAsync();
        ClearButton.Click += (_, _) => _onClear();
        HeaderMinusButton.Click += (_, _) => _onAdjustSticky(-ScrollStitcherMetrics.StickyStepPx, 0);
        HeaderPlusButton.Click += (_, _) => _onAdjustSticky(ScrollStitcherMetrics.StickyStepPx, 0);
        FooterMinusButton.Click += (_, _) => _onAdjustSticky(0, -ScrollStitcherMetrics.StickyStepPx);
        FooterPlusButton.Click += (_, _) => _onAdjustSticky(0, ScrollStitcherMetrics.StickyStepPx);
        CopyPngButton.Click += (_, _) => _onCopyPng();
        SavePngButton.Click += (_, _) => _onSavePng();
        Root.DragOver += OnDragOver;
        Root.Drop += OnDrop;
        DropZone.DragOver += OnDragOver;
        DropZone.Drop += OnDrop;
        Root.KeyDown += OnRootKeyDown;
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onHide();
        }
    }

    private static void OnDragOver(object sender, DragEventArgs e)
    {
        e.AcceptedOperation = e.DataView.Contains(StandardDataFormats.StorageItems)
            ? DataPackageOperation.Copy
            : DataPackageOperation.None;
    }

    private async void OnDrop(object sender, DragEventArgs e)
    {
        try
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                return;
            }
            var items = await e.DataView.GetStorageItemsAsync();
            var paths = new List<string>(items.Count);
            for (var i = 0; i < items.Count; i++)
            {
                if (!string.IsNullOrWhiteSpace(items[i].Path))
                {
                    paths.Add(items[i].Path);
                }
            }
            if (paths.Count > 0)
            {
                _onAddFiles(paths);
            }
        }
        catch
        {
            // Ignore malformed drop payloads.
        }
    }

    private async Task PickImagesAsync()
    {
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            for (var i = 0; i < ScrollStitcherMetrics.AllowedImageExtensions.Length; i++)
            {
                picker.FileTypeFilter.Add(ScrollStitcherMetrics.AllowedImageExtensions[i]);
            }
            var files = await picker.PickMultipleFilesAsync();
            if (files is not null && files.Count > 0)
            {
                var paths = files.Where(f => !string.IsNullOrWhiteSpace(f.Path)).Select(f => f.Path).ToList();
                if (paths.Count > 0)
                {
                    _onAddFiles(paths);
                }
            }
        }
        catch
        {
            // Ignore picker cancellation.
        }
    }

    private Border BuildFrameRow(ScrollStitchFrameItem item, int totalCount)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var info = new StackPanel { Orientation = Orientation.Vertical };
        info.Children.Add(new TextBlock
        {
            Text = string.Format(
                CultureInfo.InvariantCulture,
                "Frame {0} ({1}x{2})",
                item.Index + 1,
                item.Buffer.Width,
                item.Buffer.Height),
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });

        var seamLabel = item.Index == 0
            ? "Top frame"
            : string.Format(
                CultureInfo.InvariantCulture,
                "Overlap {0}px ({1}% match)",
                item.EffectiveOverlapPx,
                item.ConfidencePercent);
        info.Children.Add(new TextBlock
        {
            Text = seamLabel,
            Foreground = item.Index > 0 && item.EffectiveOverlapPx > 0
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(info, 0);
        row.Children.Add(info);

        var idx = item.Index;
        var buttons = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };

        if (idx > 0)
        {
            var minusBtn = new Button { Content = "-4px" };
            minusBtn.Click += (_, _) => _onNudgeOverlap(idx, -ScrollStitcherMetrics.OverlapNudgeStepPx);
            buttons.Children.Add(minusBtn);

            var plusBtn = new Button { Content = "+4px" };
            plusBtn.Click += (_, _) => _onNudgeOverlap(idx, ScrollStitcherMetrics.OverlapNudgeStepPx);
            buttons.Children.Add(plusBtn);

            var upBtn = new Button { Content = "Up" };
            upBtn.Click += (_, _) => _onMoveFrame(idx, -1);
            buttons.Children.Add(upBtn);
        }

        if (idx < totalCount - 1)
        {
            var downBtn = new Button { Content = "Dn" };
            downBtn.Click += (_, _) => _onMoveFrame(idx, 1);
            buttons.Children.Add(downBtn);
        }

        var delBtn = new Button { Content = "Remove" };
        delBtn.Click += (_, _) => _onRemoveFrame(idx);
        buttons.Children.Add(delBtn);

        Grid.SetColumn(buttons, 1);
        row.Children.Add(buttons);

        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgCardBrush"),
            Child = row,
        };
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
