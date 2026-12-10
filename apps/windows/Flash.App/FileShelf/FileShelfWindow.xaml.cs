using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.FileShelf;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Storage;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.FileShelf;

/// <summary>Always-on-top, resizable floating drag-and-drop File Shelf window.</summary>
internal sealed partial class FileShelfWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private readonly List<FileShelfItem> _items = [];
    private readonly Dictionary<string, IStorageItem> _storageCache = new(StringComparer.OrdinalIgnoreCase);
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user hides the shelf without clearing its staged items.</summary>
    public event Action? HideRequested;

    /// <summary>Raised when one or more filesystem paths are dropped onto the shelf.</summary>
    public event Action<string[]>? FilesDropped;

    /// <summary>Raised when a single staged item is removed via its row button.</summary>
    public event Action<Guid>? RemoveItemRequested;

    /// <summary>Raised when selected indices (or last item if none selected) should be removed.</summary>
    public event Action<int[]>? RemoveSelectedRequested;

    /// <summary>Raised when paths for selected (or all) items should be copied.</summary>
    public event Action<int[]>? CopyPathsRequested;

    /// <summary>Raised when selected (or all) items should be revealed in Explorer.</summary>
    public event Action<int[]>? RevealRequested;

    /// <summary>Raised when the user requests clearing the entire shelf.</summary>
    public event Action? ClearRequested;

    public FileShelfWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBarArea);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = true;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        TitleBarArea.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        TitleBarArea.ColumnSpacing = FlashTokens.Space.Xs;
        BodyArea.Padding = new Thickness(FlashTokens.Space.Xs);
        FooterArea.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        FooterArea.ColumnSpacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        _presenter.PreferredMinimumWidth = (int)Math.Round(FileShelfMetrics.MinPanelWidth * scale);
        _presenter.PreferredMinimumHeight = (int)Math.Round(FileShelfMetrics.MinPanelHeight * scale);

        var work = new FileShelfBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = FileShelfModel.InitialBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        CloseButton.Click += (_, _) => HideRequested?.Invoke();
        CopyPathsButton.Click += (_, _) => CopyPathsRequested?.Invoke(SelectedIndices());
        RevealButton.Click += (_, _) => RevealRequested?.Invoke(SelectedIndices());
        ClearButton.Click += (_, _) => ClearRequested?.Invoke();

        Root.DragOver += OnRootDragOver;
        Root.Drop += OnRootDrop;
        Root.KeyDown += OnRootKeyDown;
        ItemsList.DragItemsStarting += OnItemsDragStarting;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;

        Render(Array.Empty<FileShelfItem>(), "Empty");
    }

    /// <summary>Replaces the rendered item list and header summary.</summary>
    public void Render(IReadOnlyList<FileShelfItem> items, string summary)
    {
        if (_disposed)
        {
            return;
        }

        _items.Clear();
        _items.AddRange(items);
        SummaryText.Text = summary;

        ItemsList.Items.Clear();
        foreach (var item in _items)
        {
            ItemsList.Items.Add(CreateRowElement(item));
        }

        var hasItems = _items.Count > 0;
        ItemsList.Visibility = hasItems ? Visibility.Visible : Visibility.Collapsed;
        EmptyHint.Visibility = hasItems ? Visibility.Collapsed : Visibility.Visible;
        CopyPathsButton.IsEnabled = hasItems;
        RevealButton.IsEnabled = hasItems;
        ClearButton.IsEnabled = hasItems;

        _ = WarmStorageCacheAsync(_items.ToArray());
    }

    /// <summary>Applies updated appearance theme to the shelf window.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    /// <summary>Permanently closes the window during application shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private UIElement CreateRowElement(FileShelfItem item)
    {
        var row = new Grid
        {
            Tag = item,
            ColumnSpacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.Xs),
        };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var nameText = new TextBlock
        {
            Text = item.DisplayName,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(nameText, 0);

        var sizeText = new TextBlock
        {
            Text = item.FormattedSize,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(sizeText, 1);

        var removeButton = new Button
        {
            Content = "X",
            VerticalAlignment = VerticalAlignment.Center,
        };
        var itemId = item.Id;
        removeButton.Click += (_, _) => RemoveItemRequested?.Invoke(itemId);
        Grid.SetColumn(removeButton, 2);

        row.Children.Add(nameText);
        row.Children.Add(sizeText);
        row.Children.Add(removeButton);
        return row;
    }

    private int[] SelectedIndices()
    {
        var indices = new List<int>();
        for (var i = 0; i < ItemsList.Items.Count; i++)
        {
            if (ItemsList.SelectedItems.Contains(ItemsList.Items[i]))
            {
                indices.Add(i);
            }
        }
        return indices.ToArray();
    }

    private async Task WarmStorageCacheAsync(FileShelfItem[] snapshot)
    {
        var active = new HashSet<string>(snapshot.Select(i => i.NormalizedPath), StringComparer.OrdinalIgnoreCase);
        foreach (var stale in _storageCache.Keys.Where(k => !active.Contains(k)).ToArray())
        {
            _storageCache.Remove(stale);
        }

        foreach (var item in snapshot)
        {
            if (_disposed || _storageCache.ContainsKey(item.NormalizedPath))
            {
                continue;
            }
            try
            {
                IStorageItem storage = item.IsDirectory
                    ? await StorageFolder.GetFolderFromPathAsync(item.NormalizedPath)
                    : await StorageFile.GetFileFromPathAsync(item.NormalizedPath);
                if (!_disposed)
                {
                    _storageCache[item.NormalizedPath] = storage;
                }
            }
            catch (Exception)
            {
                // Ignore transient or inaccessible items; drag-out will skip unresolved entries.
            }
        }
    }

    private void OnRootDragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems))
        {
            e.AcceptedOperation = DataPackageOperation.Copy;
        }
        else
        {
            e.AcceptedOperation = DataPackageOperation.None;
        }
    }

    private async void OnRootDrop(object sender, DragEventArgs e)
    {
        if (!e.DataView.Contains(StandardDataFormats.StorageItems))
        {
            return;
        }
        try
        {
            var storageItems = await e.DataView.GetStorageItemsAsync();
            var paths = new List<string>(storageItems.Count);
            foreach (var item in storageItems)
            {
                if (!string.IsNullOrWhiteSpace(item.Path))
                {
                    paths.Add(item.Path);
                }
            }
            if (paths.Count > 0 && !_disposed)
            {
                FilesDropped?.Invoke(paths.ToArray());
            }
        }
        catch (Exception)
        {
            // Ignore malformed external drop payloads.
        }
    }

    private void OnItemsDragStarting(object sender, DragItemsStartingEventArgs e)
    {
        var dragged = new List<IStorageItem>();
        var textPaths = new List<string>();
        foreach (var entry in e.Items)
        {
            if (entry is FrameworkElement { Tag: FileShelfItem item })
            {
                textPaths.Add(item.NormalizedPath);
                if (_storageCache.TryGetValue(item.NormalizedPath, out var storage))
                {
                    dragged.Add(storage);
                }
            }
        }
        if (dragged.Count > 0)
        {
            e.Data.SetStorageItems(dragged, readOnly: true);
            e.Data.RequestedOperation = DataPackageOperation.Copy | DataPackageOperation.Move | DataPackageOperation.Link;
        }
        else if (textPaths.Count > 0)
        {
            e.Data.SetText(string.Join("\n", textPaths));
            e.Data.RequestedOperation = DataPackageOperation.Copy;
        }
        else
        {
            e.Cancel = true;
        }
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(CoreVirtualKeyStates.Down);
        var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift)
            .HasFlag(CoreVirtualKeyStates.Down);

        if (e.Key == VirtualKey.Escape || (ctrl && e.Key == VirtualKey.W))
        {
            e.Handled = true;
            HideRequested?.Invoke();
            return;
        }
        if ((e.Key == VirtualKey.Delete || e.Key == VirtualKey.Back) && ctrl && shift)
        {
            e.Handled = true;
            ClearRequested?.Invoke();
            return;
        }
        if ((e.Key == VirtualKey.Delete || e.Key == VirtualKey.Back) && !ctrl && !shift)
        {
            e.Handled = true;
            RemoveSelectedRequested?.Invoke(SelectedIndices());
            return;
        }
        if (ctrl && e.Key == VirtualKey.C)
        {
            e.Handled = true;
            CopyPathsRequested?.Invoke(SelectedIndices());
            return;
        }
        if (ctrl && e.Key == VirtualKey.R)
        {
            e.Handled = true;
            RevealRequested?.Invoke(SelectedIndices());
        }
    }

    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
            HideRequested?.Invoke();
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        _disposed = true;
        _storageCache.Clear();
    }
}
