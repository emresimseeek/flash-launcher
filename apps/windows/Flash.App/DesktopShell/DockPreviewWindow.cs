using Flash.App.Display;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Display;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.DesktopShell;

/// <summary>
/// The window preview over a dock icon: one card per open window of the app, each with its title, a live thumbnail
/// (DWM draws it into the card; the app's symbol stays beneath when a window cannot be thumbnailed) and a close
/// button. Clicking a card brings that window forward. Thumbnails are released the moment the preview hides. Every
/// XAML handler is guarded: an exception escaping a WinUI callback ends the app, so a card that went away, a window
/// that closed or a XamlRoot that is gone is logged and skipped.
/// </summary>
internal sealed partial class DockPreviewWindow : Window
{
    private readonly Grid _root;
    private readonly StackPanel _cards;
    private readonly Win32VisualSwitcherDriver _thumbnails = new();
    private readonly List<(Border Thumb, nint Window)> _thumbs = [];
    private bool _forceClose;
    private bool _closed;

    public DockPreviewWindow(string? appearance)
    {
        Title = "Flash Dock Preview";
        _cards = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Space.S),
        };
        _root = new Grid
        {
            Background = ShellUi.BrushOf("FlashHudBgBrush"),
            BorderBrush = ShellUi.BrushOf("FlashHudBorderBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetAutomationId(_root, "flash.dock.preview");
        AutomationProperties.SetName(_root, "Window preview");
        _root.Children.Add(_cards);
        _root.PointerEntered += (_, _) => Guard("pointer", () => PointerInsideChanged?.Invoke(true));
        _root.PointerExited += (_, _) => Guard("pointer", () => PointerInsideChanged?.Invoke(false));
        Content = _root;
        WindowGlue.ApplyAppearance(_root, appearance);
        ShellUi.MakeShellWindow(this);
        ShellUi.RoundCorners(this);
        AppWindow.Closing += OnClosing;
        Closed += (_, _) => _closed = true;
    }

    /// <summary>A card was clicked: bring its window forward.</summary>
    public event Action<nint>? FocusRequested;

    /// <summary>A card's close button was clicked.</summary>
    public event Action<nint>? CloseRequested;

    /// <summary>The pointer entered or left the preview.</summary>
    public event Action<bool>? PointerInsideChanged;

    /// <summary>The slot key the preview shows now, or null while hidden.</summary>
    public string? ShownKey { get; private set; }

    /// <summary>The preview's size in DIPs for <paramref name="count"/> cards.</summary>
    public static (double Width, double Height) SizeDip(int count)
    {
        var cards = Math.Max(1, count);
        var width = (cards * FlashTokens.Dock.PreviewWidth) + ((cards - 1) * FlashTokens.Space.S) + (2 * FlashTokens.Space.S) + (2 * SettingsLayout.Border);
        var height = FlashTokens.Dock.PreviewThumbHeight + FlashTokens.Media.SmallButtonSize + FlashTokens.Space.Xs
            + (2 * FlashTokens.Space.S) + (2 * SettingsLayout.Border);
        return (width, height);
    }

    /// <summary>Shows the windows of <paramref name="item"/> at <paramref name="bounds"/> (physical pixels).</summary>
    public void Show(DockItem item, ShellRect bounds)
    {
        if (_closed || item.Windows.Count == 0 || bounds.Width <= 0 || bounds.Height <= 0)
        {
            return;
        }
        Guard("show", () =>
        {
            ShownKey = item.Key;
            _thumbnails.ClearThumbnails();
            _thumbs.Clear();
            _cards.Children.Clear();
            foreach (var window in item.Windows.Take((int)FlashTokens.Dock.PreviewMaxWindows))
            {
                _cards.Children.Add(Card(window));
            }
            ShellUi.Place(this, bounds);
            AppWindow.Show(activateWindow: false);
            _root.UpdateLayout();
            SyncThumbnails();
        });
    }

    /// <summary>Hides the preview and releases every thumbnail.</summary>
    public void HidePreview()
    {
        ShownKey = null;
        Guard("hide", () =>
        {
            _thumbnails.ClearThumbnails();
            _thumbs.Clear();
            if (!_closed)
            {
                _cards.Children.Clear();
                AppWindow.Hide();
            }
        });
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_closed)
        {
            Guard("appearance", () => WindowGlue.ApplyAppearance(_root, appearance));
        }
    }

    /// <summary>Closes the preview for good.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        ShownKey = null;
        _thumbs.Clear();
        Guard("close", () =>
        {
            _thumbnails.Dispose();
            if (!_closed)
            {
                _closed = true;
                Close();
            }
        });
    }

    private Grid Card(DockWindow window)
    {
        var title = ShellUi.Label("flash.dock.preview.title", FlashTokens.Font.Size.Footer);
        title.Text = window.Title;
        var close = ShellUi.IconButton(Symbol.Cancel, "Close window", "flash.dock.preview.close", () => Guard("close window", () => CloseRequested?.Invoke(window.Handle)));
        var header = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(close, 1);
        header.Children.Add(title);
        header.Children.Add(close);

        var fallback = new Viewbox
        {
            Child = new SymbolIcon(Symbol.AllApps) { Foreground = ShellUi.BrushOf("FlashTextSecondaryBrush") },
            Width = FlashTokens.Dock.IconSize,
            Height = FlashTokens.Dock.IconSize,
        };
        var thumb = new Border
        {
            Height = FlashTokens.Dock.PreviewThumbHeight,
            Background = ShellUi.BrushOf("FlashFillControlBrush"),
            Child = fallback,
        };
        thumb.SizeChanged += (_, _) => Guard("thumbnails", SyncThumbnails);
        _thumbs.Add((thumb, window.Handle));

        var card = new Grid { Width = FlashTokens.Dock.PreviewWidth, RowSpacing = FlashTokens.Space.Xs, Background = ShellUi.BrushOf("FlashHudBgBrush") };
        card.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        card.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(thumb, 1);
        card.Children.Add(header);
        card.Children.Add(thumb);
        AutomationProperties.SetName(card, window.Title);
        AutomationProperties.SetAutomationId(card, "flash.dock.preview.card");
        card.Tapped += (_, e) => Guard("focus", () =>
        {
            e.Handled = true;
            FocusRequested?.Invoke(window.Handle);
        });
        return card;
    }

    private void SyncThumbnails()
    {
        if (_closed || ShownKey is null || _thumbs.Count == 0 || _root.XamlRoot is not { } root)
        {
            return;
        }
        var owner = ShellUi.Handle(this);
        if (owner == 0 || !Windows.Win32.PInvoke.IsWindow(new Windows.Win32.Foundation.HWND(owner)))
        {
            return;
        }
        var scale = root.RasterizationScale;
        var placements = new List<ThumbnailPlacement>(_thumbs.Count);
        foreach (var (thumb, window) in _thumbs)
        {
            // A card cleared from the row (a new show, a hide) may still report a size change.
            if (thumb.XamlRoot is null || thumb.ActualWidth <= 0 || thumb.ActualHeight <= 0
                || !Windows.Win32.PInvoke.IsWindow(new Windows.Win32.Foundation.HWND(window)))
            {
                continue;
            }
            var at = thumb.TransformToVisual(_root).TransformPoint(default);
            placements.Add(new ThumbnailPlacement(window,
                (int)Math.Round(at.X * scale), (int)Math.Round(at.Y * scale),
                (int)Math.Round((at.X + thumb.ActualWidth) * scale), (int)Math.Round((at.Y + thumb.ActualHeight) * scale)));
        }
        _thumbnails.SyncThumbnails(owner, placements);
    }

    private static void Guard(string what, Action action)
    {
        try
        {
            action();
        }
        catch (Exception e)
        {
            Flash.Kit.Support.AppLog.Warn($"dock preview {what} failed type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
        }
    }
}
