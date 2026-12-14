using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Shapes;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace Flash.App.DesktopShell;

/// <summary>
/// One dock: a pill of app icons on a screen edge, a dot under each running app (the accent one for the app in
/// front), dividers between the pinned, running and folder sections. Icons grow under the pointer, pinned icons
/// can be dragged into a new order, and programs, shortcuts and folders dropped on it are pinned or stacked. A tool
/// window that never activates on show; every look value is a design token.
/// </summary>
internal sealed partial class DockBarWindow : Window
{
    private const string DragPrefix = "flash-dock-slot:";

    private readonly Grid _root;
    private readonly StackPanel _row;
    private readonly DockIcons _icons;
    private readonly List<(FrameworkElement Slot, FrameworkElement Icon, int Index)> _slots = [];
    private IReadOnlyList<DockItem> _items = [];
    private DockSettings _settings = DockSettings.Default;
    private int _iconPx;
    private double _scale = 1.0;
    private bool _hidden;
    private int _openMenus;
    private FrameworkElement? _dropTarget;
    private bool _forceClose;
    private bool _closed;

    public DockBarWindow(string? appearance, DockIcons icons)
    {
        Title = "Flash Dock";
        _icons = icons;
        _row = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAutomationId(_row, "flash.dock.items");
        _root = new Grid
        {
            Background = ShellUi.BrushOf("FlashHudBgBrush"),
            BorderBrush = ShellUi.BrushOf("FlashHudBorderBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            AllowDrop = true,
        };
        AutomationProperties.SetAutomationId(_root, "flash.dock");
        AutomationProperties.SetName(_root, "Flash Dock");
        _root.Children.Add(_row);
        _root.PointerEntered += (_, _) => PointerInsideChanged?.Invoke(true);
        _root.PointerExited += (_, _) =>
        {
            Magnify(null);
            PointerInsideChanged?.Invoke(false);
        };
        _root.PointerMoved += OnPointerMoved;
        _root.DragOver += OnDragOver;
        _root.DragLeave += (_, _) => MarkDropTarget(null);
        _root.Drop += OnDrop;
        Content = _root;

        WindowGlue.ApplyAppearance(_root, appearance);
        ShellUi.MakeShellWindow(this);
        ShellUi.RoundCorners(this);
        AppWindow.Closing += OnClosing;
        Closed += (_, _) => _closed = true;
    }

    /// <summary>A slot was clicked (left button).</summary>
    public event Action<int, FrameworkElement>? Clicked;

    /// <summary>The pointer rests on a slot (or left them all: -1).</summary>
    public event Action<int, FrameworkElement?>? Hovered;

    /// <summary>A right-click menu entry was picked.</summary>
    public event Action<int, DockMenuCommand>? MenuPicked;

    /// <summary>The pointer entered or left the dock.</summary>
    public event Action<bool>? PointerInsideChanged;

    /// <summary>A menu, a stack list or a drag opened (true) or closed (false).</summary>
    public event Action<bool>? HoldingChanged;

    /// <summary>A pinned slot was dragged onto another slot.</summary>
    public event Action<int, int>? Reordered;

    /// <summary>A file or folder was dropped before slot <c>Index</c>.</summary>
    public event Action<string, bool, int>? Dropped;

    /// <summary>A stack entry was picked.</summary>
    public event Action<string>? StackEntryPicked;

    /// <summary>The handle of the dock's window.</summary>
    public nint Handle => ShellUi.Handle(this);

    /// <summary>Whether the window is closed for good.</summary>
    public bool IsClosed => _closed;

    /// <summary>Whether a menu, a stack list or a drag holds the dock open.</summary>
    public bool Holding => _openMenus > 0;

    /// <summary>The slots as drawn now.</summary>
    public IReadOnlyList<DockItem> Items => _items;

    /// <summary>Draws <paramref name="items"/>; only a change of the items or their size rebuilds the row.</summary>
    public void Render(IReadOnlyList<DockItem> items, DockSettings settings, int iconPx, double scale)
    {
        if (_closed)
        {
            return;
        }
        var sameLook = iconPx == _iconPx && scale.Equals(_scale) && settings.Edge == _settings.Edge && settings.Spacing.Equals(_settings.Spacing);
        _settings = settings;
        if (sameLook && items.SequenceEqual(_items))
        {
            return;
        }
        _items = items;
        _iconPx = iconPx;
        _scale = scale > 0 ? scale : 1.0;
        var vertical = DockLayout.IsVertical(settings.Edge);
        _row.Orientation = vertical ? Orientation.Vertical : Orientation.Horizontal;
        _row.Spacing = settings.Spacing;
        _row.HorizontalAlignment = settings.Edge switch
        {
            DockEdge.Left => HorizontalAlignment.Left,
            DockEdge.Right => HorizontalAlignment.Right,
            _ => HorizontalAlignment.Center,
        };
        _row.VerticalAlignment = vertical ? VerticalAlignment.Center : VerticalAlignment.Bottom;
        _row.Padding = new Thickness(FlashTokens.Dock.Padding);
        _row.Children.Clear();
        _slots.Clear();
        for (var i = 0; i < items.Count; i++)
        {
            _row.Children.Add(items[i].Kind == DockItemKind.Divider ? Divider(vertical) : Slot(items[i], i));
        }
        _row.Visibility = _hidden ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>Slides the icons away (only the reveal strip is left) or brings them back.</summary>
    public void SetHidden(bool hidden)
    {
        _hidden = hidden;
        if (!_closed)
        {
            _row.Visibility = hidden ? Visibility.Collapsed : Visibility.Visible;
            if (hidden)
            {
                Magnify(null);
            }
        }
    }

    /// <summary>Shows the entries of the stack in slot <paramref name="index"/> as a menu next to it.</summary>
    public void ShowStack(int index, IReadOnlyList<DockStackEntry> entries, string folder)
    {
        if (SlotOf(index) is not { } slot)
        {
            return;
        }
        var menu = new MenuFlyout();
        foreach (var entry in entries)
        {
            var item = new MenuFlyoutItem { Text = entry.Name, Icon = new SymbolIcon(entry.IsFolder ? Symbol.Folder : Symbol.Document) };
            var path = entry.Path;
            item.Click += (_, _) => StackEntryPicked?.Invoke(path);
            menu.Items.Add(item);
        }
        if (entries.Count > 0)
        {
            menu.Items.Add(new MenuFlyoutSeparator());
        }
        var open = new MenuFlyoutItem { Text = DockActions.Text(DockMenuCommand.OpenFolder), Icon = new SymbolIcon(Symbol.OpenLocal) };
        open.Click += (_, _) => StackEntryPicked?.Invoke(folder);
        menu.Items.Add(open);
        AutomationProperties.SetAutomationId(menu, "flash.dock.stack");
        Hold(menu);
        menu.ShowAt(slot);
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_closed)
        {
            WindowGlue.ApplyAppearance(_root, appearance);
        }
    }

    /// <summary>Closes the dock for good.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_closed)
        {
            Close();
        }
    }

    private FrameworkElement Slot(DockItem item, int index)
    {
        var size = _iconPx / _scale;
        var image = new Image { Stretch = Microsoft.UI.Xaml.Media.Stretch.Uniform };
        var fallback = new SymbolIcon(item.Kind switch
        {
            DockItemKind.Stack => Symbol.Folder,
            DockItemKind.RecycleBin => item.Full ? Symbol.Delete : Symbol.Clear,
            _ => Symbol.AllApps,
        })
        { Foreground = ShellUi.BrushOf("FlashHudTextBrush") };
        var icon = new Grid { Width = size, Height = size };
        icon.Children.Add(new Viewbox { Child = fallback });
        if (item.Kind != DockItemKind.RecycleBin)
        {
            icon.Children.Add(image);
            _icons.Apply(image, item, _iconPx);
        }
        var slot = new Grid { Background = ShellUi.BrushOf("FlashHudBgBrush"), CanDrag = item.Pinned };
        slot.Children.Add(icon);
        if (item.Running)
        {
            slot.Children.Add(Indicator(item.Active));
        }
        AutomationProperties.SetName(slot, item.Label);
        AutomationProperties.SetAutomationId(slot, $"flash.dock.slot.{index}");
        ToolTipService.SetToolTip(slot, item.Label);
        slot.Tapped += (_, e) =>
        {
            e.Handled = true;
            Clicked?.Invoke(index, slot);
        };
        slot.RightTapped += (_, e) =>
        {
            e.Handled = true;
            ShowMenu(index, slot);
        };
        slot.PointerEntered += (_, _) => Hovered?.Invoke(index, slot);
        slot.PointerExited += (_, _) => Hovered?.Invoke(-1, null);
        slot.DragStarting += (_, e) =>
        {
            e.Data.SetText(DragPrefix + index.ToString(System.Globalization.CultureInfo.InvariantCulture));
            e.Data.RequestedOperation = DataPackageOperation.Move;
            SetHolding(true);
        };
        slot.DropCompleted += (_, _) => SetHolding(false);
        _slots.Add((slot, icon, index));
        return slot;
    }

    private Ellipse Indicator(bool active)
    {
        var dot = new Ellipse
        {
            Width = FlashTokens.Dock.IndicatorSize,
            Height = FlashTokens.Dock.IndicatorSize,
            Fill = ShellUi.BrushOf(active ? "FlashAccentFillBrush" : "FlashHudTextBrush"),
            IsHitTestVisible = false,
        };
        // The dot sits in the padding on the dock's screen-edge side.
        switch (_settings.Edge)
        {
            case DockEdge.Left:
                dot.HorizontalAlignment = HorizontalAlignment.Left;
                dot.VerticalAlignment = VerticalAlignment.Center;
                dot.Margin = new Thickness(-FlashTokens.Dock.IndicatorSize, 0, 0, 0);
                break;
            case DockEdge.Right:
                dot.HorizontalAlignment = HorizontalAlignment.Right;
                dot.VerticalAlignment = VerticalAlignment.Center;
                dot.Margin = new Thickness(0, 0, -FlashTokens.Dock.IndicatorSize, 0);
                break;
            default:
                dot.HorizontalAlignment = HorizontalAlignment.Center;
                dot.VerticalAlignment = VerticalAlignment.Bottom;
                dot.Margin = new Thickness(0, 0, 0, -FlashTokens.Dock.IndicatorSize);
                break;
        }
        return dot;
    }

    private Border Divider(bool vertical)
    {
        var length = _iconPx / _scale;
        return new Border
        {
            Background = ShellUi.BrushOf("FlashHudBorderBrush"),
            Width = vertical ? length : FlashTokens.Dock.DividerThickness,
            Height = vertical ? FlashTokens.Dock.DividerThickness : length,
            IsHitTestVisible = false,
        };
    }

    private void ShowMenu(int index, FrameworkElement slot)
    {
        if (index < 0 || index >= _items.Count)
        {
            return;
        }
        var menu = new MenuFlyout();
        foreach (var command in DockActions.Menu(_items[index]))
        {
            if (command == DockMenuCommand.DockSettings && menu.Items.Count > 0)
            {
                menu.Items.Add(new MenuFlyoutSeparator());
            }
            var entry = new MenuFlyoutItem { Text = DockActions.Text(command) };
            AutomationProperties.SetAutomationId(entry, $"flash.dock.menu.{command}");
            entry.Click += (_, _) => MenuPicked?.Invoke(index, command);
            menu.Items.Add(entry);
        }
        Hold(menu);
        menu.ShowAt(slot);
    }

    private void Hold(FlyoutBase menu)
    {
        menu.Opened += (_, _) => SetHolding(true);
        menu.Closed += (_, _) => SetHolding(false);
    }

    private void SetHolding(bool on)
    {
        _openMenus = Math.Max(0, _openMenus + (on ? 1 : -1));
        HoldingChanged?.Invoke(_openMenus > 0);
    }

    private FrameworkElement? SlotOf(int index) => _slots.Find(s => s.Index == index).Slot;

    private void OnPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_settings.Magnify || _hidden || _slots.Count == 0)
        {
            return;
        }
        var point = e.GetCurrentPoint(_root).Position;
        var vertical = DockLayout.IsVertical(_settings.Edge);
        var along = vertical ? point.Y : point.X;
        var extent = vertical ? _root.ActualHeight : _root.ActualWidth;
        var icon = _iconPx / _scale;
        var (icons, dividers) = DockModel.Count(_items);
        var rest = DockLayout.Length(icons, dividers, _iconPx, _settings, _scale) / _scale;
        var start = ((extent - rest) / 2) + FlashTokens.Dock.Padding;
        Magnify(DockMagnifier.PointerSlot(along, start, icon + _settings.Spacing));
    }

    private void Magnify(double? pointer)
    {
        var scales = DockMagnifier.Scales(_slots.Count, pointer, _settings.Magnification, _settings.Magnify);
        var icon = _iconPx / _scale;
        for (var i = 0; i < _slots.Count; i++)
        {
            var size = icon * scales[i];
            _slots[i].Icon.Width = size;
            _slots[i].Icon.Height = size;
        }
    }

    private void OnDragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems))
        {
            e.AcceptedOperation = DataPackageOperation.Link;
        }
        else if (e.DataView.Contains(StandardDataFormats.Text))
        {
            e.AcceptedOperation = DataPackageOperation.Move;
        }
        else
        {
            e.AcceptedOperation = DataPackageOperation.None;
            return;
        }
        MarkDropTarget(SlotAt(e));
    }

    private async void OnDrop(object sender, DragEventArgs e)
    {
        var target = SlotAt(e);
        var slot = target is null ? _items.Count : _slots.Find(s => ReferenceEquals(s.Slot, target)).Index;
        MarkDropTarget(null);
        var deferral = e.GetDeferral();
        try
        {
            if (e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                foreach (var item in await e.DataView.GetStorageItemsAsync())
                {
                    Dropped?.Invoke(item.Path, item is IStorageFolder, slot);
                }
            }
            else if (e.DataView.Contains(StandardDataFormats.Text)
                && await e.DataView.GetTextAsync() is { } text && text.StartsWith(DragPrefix, StringComparison.Ordinal)
                && int.TryParse(text.AsSpan(DragPrefix.Length), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var from))
            {
                Reordered?.Invoke(from, slot);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            Flash.Kit.Support.AppLog.Info($"dock drop not read kind={ex.GetType().Name}");
        }
        finally
        {
            deferral.Complete();
        }
    }

    private FrameworkElement? SlotAt(DragEventArgs e)
    {
        foreach (var (slot, _, _) in _slots)
        {
            var p = e.GetPosition(slot);
            if (p.X >= 0 && p.Y >= 0 && p.X < slot.ActualWidth && p.Y < slot.ActualHeight)
            {
                return slot;
            }
        }
        return null;
    }

    private void MarkDropTarget(FrameworkElement? target)
    {
        if (ReferenceEquals(target, _dropTarget))
        {
            return;
        }
        if (_dropTarget is Panel old)
        {
            old.Background = ShellUi.BrushOf("FlashHudBgBrush");
        }
        _dropTarget = target;
        if (target is Panel now)
        {
            now.Background = ShellUi.BrushOf("FlashFillHoverBrush");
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
