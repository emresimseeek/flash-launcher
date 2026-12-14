using System.Globalization;
using System.Text;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.FilePeek;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.FilePeek;

/// <summary>Compact Space Black Matte Quick Peek preview window for files, images, code, and folders.</summary>
internal sealed partial class FilePeekWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private readonly Action<string> _openFile;
    private readonly Action<string> _revealFile;
    private readonly Action<string> _copyPath;
    private string _currentPath = string.Empty;
    private bool _disposed;

    /// <summary>Raised once when the preview window closes.</summary>
    public event Action? Gone;

    /// <summary>Raised when Up (-1) or Down (1) is pressed while the preview has the focus.</summary>
    public event Action<int>? Navigate;

    public FilePeekWindow(
        string? appearance,
        Action<string> openFile,
        Action<string> revealFile,
        Action<string> copyPath)
    {
        _openFile = openFile;
        _revealFile = revealFile;
        _copyPath = copyPath;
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
        ToolbarButtons.Spacing = FlashTokens.Space.Xs;
        BodyArea.Padding = new Thickness(FlashTokens.Space.S);
        InfoStack.Spacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        _presenter.PreferredMinimumWidth = (int)Math.Round(FilePeekMetrics.MinPanelWidth * scale);
        _presenter.PreferredMinimumHeight = (int)Math.Round(FilePeekMetrics.MinPanelHeight * scale);

        var work = new FilePeekBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = FilePeekModel.CenteredBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        OpenButton.Click += (_, _) => RunPathAction(_openFile);
        RevealButton.Click += (_, _) => RunPathAction(_revealFile);
        CopyPathButton.Click += (_, _) => RunPathAction(_copyPath);
        CloseButton.Click += (_, _) => Close();
        Root.KeyDown += OnRootKeyDown;
        Closed += OnWindowClosed;
    }

    /// <summary>Shows <paramref name="fileName"/> with every pane cleared while the inspection runs.</summary>
    public void ShowPending(string fileName)
    {
        if (_disposed)
        {
            return;
        }
        _currentPath = string.Empty;
        FileNameText.Text = fileName;
        SummaryText.Text = "Loading…";
        OpenButton.IsEnabled = false;
        RevealButton.IsEnabled = false;
        CopyPathButton.IsEnabled = false;
        ClearPanes();
    }

    /// <summary>Displays <paramref name="snapshot"/> in the appropriate preview pane.</summary>
    public void ShowSnapshot(FilePeekSnapshot snapshot)
    {
        if (_disposed)
        {
            return;
        }

        _currentPath = snapshot.FullPath;
        FileNameText.Text = snapshot.FileName;
        SummaryText.Text = snapshot.SummaryBadge;

        var hasPath = !string.IsNullOrEmpty(_currentPath) && snapshot.Kind != FilePeekKind.Error;
        OpenButton.IsEnabled = hasPath;
        RevealButton.IsEnabled = hasPath;
        CopyPathButton.IsEnabled = !string.IsNullOrEmpty(_currentPath);

        ClearPanes();

        switch (snapshot.Kind)
        {
            case FilePeekKind.Image:
                // The inspection already found the file, so no second disk check runs on the UI thread here.
                // The decode width goes in before the source so the decoder never builds a full-size bitmap.
                PreviewImage.Source = new BitmapImage
                {
                    DecodePixelWidth = FilePeekModel.ImageDecodeWidth(AppWindow.ClientSize.Width, Root.XamlRoot?.RasterizationScale),
                    UriSource = new Uri(snapshot.FullPath, UriKind.Absolute),
                };
                PreviewImage.Visibility = Visibility.Visible;
                break;

            case FilePeekKind.TextCode:
                ShowText(snapshot);
                TextScroll.Visibility = Visibility.Visible;
                break;

            case FilePeekKind.Pdf:
                ShowInfo(snapshot);
                _ = ShowPdfAsync(snapshot);
                break;

            default:
                ShowInfo(snapshot);
                break;
        }
    }

    private void ShowInfo(FilePeekSnapshot snapshot)
    {
        NoticeText.Text = snapshot.NoticeMessage;
        NoticeText.Visibility = string.IsNullOrEmpty(snapshot.NoticeMessage) ? Visibility.Collapsed : Visibility.Visible;
        MetadataText.Text = FormatMetadata(snapshot);
        FolderEntriesText.Text = snapshot.FolderEntries.Count > 0
            ? string.Join("\n", snapshot.FolderEntries)
            : string.Empty;
        FolderEntriesText.Visibility = snapshot.FolderEntries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        InfoScroll.Visibility = Visibility.Visible;
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    private void ClearPanes()
    {
        _pdfTicket++;
        PreviewImage.Source = null;
        PreviewImage.Visibility = Visibility.Collapsed;
        TextScroll.Visibility = Visibility.Collapsed;
        InfoScroll.Visibility = Visibility.Collapsed;
    }

    private void RunPathAction(Action<string> action)
    {
        if (!string.IsNullOrEmpty(_currentPath))
        {
            action(_currentPath);
        }
    }

    private static string FormatMetadata(FilePeekSnapshot snapshot)
    {
        var sb = new StringBuilder();
        sb.Append("Path: ").AppendLine(snapshot.FullPath);
        sb.Append("Size: ").AppendLine(snapshot.FormattedSize);
        if (!string.IsNullOrEmpty(snapshot.Extension))
        {
            sb.Append("Extension: ").AppendLine(snapshot.Extension);
        }
        if (snapshot.ModifiedUtc is { } mod)
        {
            sb.Append("Modified: ").AppendLine(mod.ToLocalTime().ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture));
        }
        if (snapshot.IsReadOnly)
        {
            sb.AppendLine("Attributes: Read-only");
        }
        return sb.ToString().TrimEnd();
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(CoreVirtualKeyStates.Down);

        if (e.Key is VirtualKey.Escape or VirtualKey.Space || (ctrl && e.Key == VirtualKey.W))
        {
            e.Handled = true;
            Close();
            return;
        }
        if (e.Key == VirtualKey.Enter && !ctrl)
        {
            e.Handled = true;
            RunPathAction(_openFile);
            Close();
            return;
        }
        if (e.Key is VirtualKey.Up or VirtualKey.Down && !ctrl)
        {
            e.Handled = true;
            Navigate?.Invoke(e.Key == VirtualKey.Up ? -1 : 1);
            return;
        }
        if (ctrl && e.Key == VirtualKey.C)
        {
            e.Handled = true;
            RunPathAction(_copyPath);
            return;
        }
        if (ctrl && e.Key == VirtualKey.O)
        {
            e.Handled = true;
            RunPathAction(_openFile);
            return;
        }
        if (ctrl && e.Key == VirtualKey.R)
        {
            e.Handled = true;
            RunPathAction(_revealFile);
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        PreviewImage.Source = null;
        Gone?.Invoke();
    }
}
