using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Files;
using Flash.Kit.Icons;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Flash.App.Launcher;

/// <summary>
/// File Search split-pane preview and metadata inspector: mirrors <see cref="ClipInspectorView"/> with a recessed
/// preview card (bounded image thumbnail, bounded UTF-8 text/code/folder preview, or large file shell icon + notice)
/// above a hairline-divided metadata table (<c>Kind</c>, <c>Size</c>, <c>Modified</c>, <c>Location</c>).
/// </summary>
internal sealed class FileInspectorView
{
    private static readonly Style _textStyle = SettingsUi.StyleOf("ClipTextStyle");
    private static readonly Style _codeStyle = SettingsUi.StyleOf("ClipCodeStyle");

    private readonly PartGrid _root;
    private readonly TextBlock _text;
    private readonly ScrollViewer _textScroll;
    private readonly Image _image;
    private readonly StackPanel _noticePanel;
    private readonly Image _noticeShellIcon;
    private readonly Border _noticeBadge;
    private readonly TextBlock _noticeTitle;
    private readonly TextBlock _noticeCaption;
    private readonly Grid _metaRows;
    private readonly PartGrid _meta;
    private string? _shownImagePath;

    public FileInspectorView()
    {
        _text = new TextBlock { Style = _codeStyle };
        AutomationProperties.SetAutomationId(_text, "flash.files.preview.text");
        _textScroll = new ScrollViewer
        {
            Content = _text,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            IsTabStop = false,
            Visibility = Visibility.Collapsed,
        };

        _image = new Image
        {
            Stretch = Stretch.Uniform,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(_image, "flash.files.preview.image");

        _noticeShellIcon = new Image
        {
            Width = FlashTokens.Launcher.StoreDrawerIconSize,
            Height = FlashTokens.Launcher.StoreDrawerIconSize,
            HorizontalAlignment = HorizontalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        _noticeBadge = IconBadge.Create(
            FlashTokens.Launcher.StoreDrawerIconSize,
            FlashTokens.Radius.Popover,
            FlashTokens.Icon.Semantic.StripSize);
        _noticeBadge.HorizontalAlignment = HorizontalAlignment.Center;
        _noticeTitle = new TextBlock
        {
            Style = SettingsUi.StyleOf("ScopeEmptyTitleStyle"),
            FontSize = FlashTokens.Font.Size.Body,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        _noticeCaption = new TextBlock
        {
            Style = SettingsUi.StyleOf("ScopeEmptySubtitleStyle"),
        };
        _noticePanel = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        _noticePanel.Children.Add(_noticeShellIcon);
        _noticePanel.Children.Add(_noticeBadge);
        _noticePanel.Children.Add(_noticeTitle);
        _noticePanel.Children.Add(_noticeCaption);

        var canvas = new Grid();
        canvas.Children.Add(_textScroll);
        canvas.Children.Add(_image);
        canvas.Children.Add(_noticePanel);

        var card = new Border
        {
            Style = SettingsUi.StyleOf("ClipPreviewCardStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.M),
            VerticalAlignment = VerticalAlignment.Stretch,
            Child = canvas,
        };

        _metaRows = new Grid { ColumnSpacing = FlashTokens.Space.M, RowSpacing = 0 };
        _metaRows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _metaRows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _meta = MetadataSection(_metaRows);

        _root = new PartGrid
        {
            Style = SettingsUi.StyleOf("ClipInspectorStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0),
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.S, FlashTokens.Launcher.ContentInset, FlashTokens.Space.S),
            VerticalAlignment = VerticalAlignment.Stretch,
            Visibility = Visibility.Collapsed,
        };
        _root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(_meta, 1);
        _root.Children.Add(card);
        _root.Children.Add(_meta);
        AutomationProperties.SetAutomationId(_root, "flash.files.preview");
    }

    /// <summary>The pane placed beside the File Search list.</summary>
    public FrameworkElement Root => _root;

    /// <summary>Renders one file or folder preview and its metadata table.</summary>
    public void Show(FilePreviewData data, ImageFit fit, BitmapImage? shellIcon)
    {
        var showText = data.Kind is FilePreviewKind.Text or FilePreviewKind.FolderList;
        _textScroll.Visibility = showText ? Visibility.Visible : Visibility.Collapsed;
        _text.Text = showText ? data.PreviewText : "";
        _text.Style = data.IsMonospace ? _codeStyle : _textStyle;
        if (showText)
        {
            _ = _textScroll.ChangeView(null, 0, null, true);
        }

        ShowImage(data.Kind == FilePreviewKind.Image ? data.ImagePath : null, fit);
        ShowNotice(data.Kind == FilePreviewKind.Notice, data, shellIcon);
        ShowMetadata(data.Metadata);
    }

    private void ShowImage(string? path, ImageFit fit)
    {
        if (string.IsNullOrEmpty(path))
        {
            _shownImagePath = null;
            _image.Visibility = Visibility.Collapsed;
            _image.Source = null;
            return;
        }
        _image.Visibility = Visibility.Visible;
        if (string.Equals(_shownImagePath, path, StringComparison.OrdinalIgnoreCase))
        {
            return;
        }
        _shownImagePath = path;
        var inset = _root.BorderThickness.Left + _root.Padding.Left + _root.Padding.Right + (2 * FlashTokens.Space.M);
        var pane = Math.Max(fit.Width - inset, FlashTokens.RichUi.SplitDetailMinWidth);
        var bitmap = new BitmapImage
        {
            DecodePixelWidth = Math.Max(1, (int)Math.Ceiling(pane * fit.Scale)),
            UriSource = new Uri(path),
        };
        bitmap.ImageFailed += (_, _) => _image.Visibility = Visibility.Collapsed;
        _image.Source = bitmap;
    }

    private void ShowNotice(bool show, FilePreviewData data, BitmapImage? shellIcon)
    {
        _noticePanel.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show)
        {
            return;
        }
        if (shellIcon is not null)
        {
            _noticeShellIcon.Source = shellIcon;
            _noticeShellIcon.Visibility = Visibility.Visible;
            _noticeBadge.Visibility = Visibility.Collapsed;
        }
        else
        {
            _noticeShellIcon.Source = null;
            _noticeShellIcon.Visibility = Visibility.Collapsed;
            _noticeBadge.Visibility = Visibility.Visible;
            IconBadge.Paint(_noticeBadge, BadgeTone.Azure, data.IsFolder ? Symbol.Folder : Symbol.Document);
        }
        _noticeTitle.Text = data.Title;
        _noticeCaption.Text = data.PreviewText;
        _noticeCaption.Visibility = data.PreviewText.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private static PartGrid MetadataSection(Grid rows)
    {
        var section = new PartGrid
        {
            RowSpacing = FlashTokens.Space.Xs,
            Padding = new Thickness(0, FlashTokens.Space.M, 0, 0),
        };
        FrameworkElement[] parts =
        [
            new TextBlock { Style = SettingsUi.StyleOf("CalcHeroMicroStyle"), Text = FilePreviewFormatter.MetadataHeader },
            rows,
        ];
        for (var i = 0; i < parts.Length; i++)
        {
            section.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(parts[i], i);
            section.Children.Add(parts[i]);
        }
        AutomationProperties.SetAutomationId(section, "flash.files.preview.meta");
        return section;
    }

    private void ShowMetadata(IReadOnlyList<(string Key, string Value)> rows)
    {
        _meta.Visibility = rows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        _metaRows.Children.Clear();
        _metaRows.RowDefinitions.Clear();
        var gridRow = 0;
        for (var i = 0; i < rows.Count; i++)
        {
            if (i > 0)
            {
                _metaRows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                var divider = new Border { Style = SettingsUi.StyleOf("SurfaceDividerStyle") };
                Grid.SetRow(divider, gridRow);
                Grid.SetColumnSpan(divider, 2);
                _metaRows.Children.Add(divider);
                gridRow++;
            }

            _metaRows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var key = new TextBlock
            {
                Style = SettingsUi.StyleOf("ClipInfoKeyStyle"),
                Text = rows[i].Key,
                Margin = new Thickness(0, FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs),
            };
            var value = new TextBlock
            {
                Style = SettingsUi.StyleOf("ClipInfoValueStyle"),
                Text = rows[i].Value,
                Margin = new Thickness(0, FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs),
            };
            Grid.SetRow(key, gridRow);
            Grid.SetRow(value, gridRow);
            Grid.SetColumn(value, 1);
            _metaRows.Children.Add(key);
            _metaRows.Children.Add(value);
            gridRow++;
        }
    }
}
