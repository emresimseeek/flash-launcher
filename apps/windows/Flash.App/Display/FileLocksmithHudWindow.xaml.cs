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
/// Space Black Matte WinUI 3 floating HUD for File Locksmith ("Who is locking this file?").
/// </summary>
public sealed partial class FileLocksmithHudWindow : Window
{
    private readonly Action<string> _onScanPath;
    private readonly Action _onRefresh;
    private readonly Action<int> _onCloseApp;
    private readonly Action<int> _onForceEnd;
    private readonly Action _onReveal;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the File Locksmith HUD window.</summary>
    public FileLocksmithHudWindow(
        Action<string> onScanPath,
        Action onRefresh,
        Action<int> onCloseApp,
        Action<int> onForceEnd,
        Action onReveal,
        Action onHide)
    {
        _onScanPath = onScanPath;
        _onRefresh = onRefresh;
        _onCloseApp = onCloseApp;
        _onForceEnd = onForceEnd;
        _onReveal = onReveal;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="FileLocksmithModel"/> snapshot to the HUD.</summary>
    public void Render(FileLocksmithModel model)
    {
        HeaderStatusText.Text = model.FormatSummary();
        RefreshButton.IsEnabled = !model.IsScanning && !string.IsNullOrWhiteSpace(model.TargetPath);
        RevealButton.IsEnabled = !string.IsNullOrWhiteSpace(model.TargetPath);

        TargetPathText.Text = string.IsNullOrWhiteSpace(model.TargetPath)
            ? "Drop a file or folder here, or choose below"
            : Path.GetFileName(model.TargetPath);

        if (model.IsScanning)
        {
            ScanMetaText.Text = "Scanning with Windows Restart Manager...";
        }
        else if (model.ScannedFileCount > 0)
        {
            ScanMetaText.Text = model.WasTruncated
                ? string.Format(CultureInfo.InvariantCulture, "Scanned {0} files (folder limit reached)", model.ScannedFileCount)
                : string.Format(CultureInfo.InvariantCulture, "Scanned {0} {1}", model.ScannedFileCount, model.ScannedFileCount == 1 ? "file" : "files");
        }
        else
        {
            ScanMetaText.Text = "Inspects locks without administrator privileges";
        }

        if (!string.IsNullOrWhiteSpace(model.StatusMessage))
        {
            BannerText.Text = model.StatusMessage;
            BannerText.Visibility = Visibility.Visible;
        }
        else
        {
            BannerText.Text = string.Empty;
            BannerText.Visibility = Visibility.Collapsed;
        }

        HoldersPanel.Children.Clear();
        for (var i = 0; i < model.Holders.Count; i++)
        {
            HoldersPanel.Children.Add(BuildHolderRow(model.Holders[i], model.PendingForceEndPid, model.IsScanning));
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
        appWindow.Resize(new SizeInt32(FileLocksmithMetrics.WindowWidth, FileLocksmithMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - FileLocksmithMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - FileLocksmithMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        ActionBar.Spacing = FlashTokens.Space.S;
        HoldersPanel.Spacing = FlashTokens.Space.S;
        DropZone.Padding = new Thickness(FlashTokens.Space.M);
        DropZone.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
    }

    private void WireControls()
    {
        RefreshButton.Click += (_, _) => _onRefresh();
        HideButton.Click += (_, _) => _onHide();
        BrowseButton.Click += async (_, _) => await BrowseFileAsync();
        PastePathButton.Click += async (_, _) => await PastePathAsync();
        RevealButton.Click += (_, _) => _onReveal();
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
            if (items.Count > 0 && !string.IsNullOrWhiteSpace(items[0].Path))
            {
                _onScanPath(items[0].Path);
            }
        }
        catch
        {
            // Ignore malformed drop payloads.
        }
    }

    private async Task BrowseFileAsync()
    {
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            picker.FileTypeFilter.Add("*");
            var result = await picker.PickSingleFileAsync();
            if (result is not null && !string.IsNullOrWhiteSpace(result.Path))
            {
                _onScanPath(result.Path);
            }
        }
        catch
        {
            // Ignore picker cancellation.
        }
    }

    private async Task PastePathAsync()
    {
        try
        {
            var view = Clipboard.GetContent();
            if (view.Contains(StandardDataFormats.Text))
            {
                var text = await view.GetTextAsync();
                if (!string.IsNullOrWhiteSpace(text))
                {
                    _onScanPath(text.Trim().Trim('"'));
                }
            }
        }
        catch
        {
            // Ignore clipboard access errors.
        }
    }

    private Border BuildHolderRow(FileLockHolder holder, int? pendingForcePid, bool isScanning)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var info = new StackPanel { Orientation = Orientation.Vertical };
        info.Children.Add(new TextBlock
        {
            Text = holder.AppName,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });
        info.Children.Add(new TextBlock
        {
            Text = string.Format(CultureInfo.InvariantCulture, "PID {0} - {1}", holder.Pid, holder.KindBadge),
            Foreground = holder.IsProtected
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(info, 0);
        row.Children.Add(info);

        if (!holder.IsProtected)
        {
            var pid = holder.Pid;
            var closeBtn = new Button
            {
                Content = "Close",
                IsEnabled = !isScanning,
                VerticalAlignment = VerticalAlignment.Center,
            };
            closeBtn.Click += (_, _) => _onCloseApp(pid);
            Grid.SetColumn(closeBtn, 1);
            row.Children.Add(closeBtn);

            var confirming = pendingForcePid == pid;
            var forceBtn = new Button
            {
                Content = confirming ? "Confirm End" : "Force End",
                IsEnabled = !isScanning,
                VerticalAlignment = VerticalAlignment.Center,
            };
            forceBtn.Click += (_, _) => _onForceEnd(pid);
            Grid.SetColumn(forceBtn, 2);
            row.Children.Add(forceBtn);
        }

        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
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
