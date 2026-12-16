using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Notes;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Flash.App.WhatsNew;

/// <summary>The bundled release notes with rendered inline Markdown (**bold**, `code`, links) and a clean footer CTA.</summary>
internal sealed partial class WhatsNewWindow : Window
{
    /// <summary>Raised when the window closed.</summary>
    public event Action? Gone;

    public WhatsNewWindow(string notes)
    {
        InitializeComponent();
        _ = WindowGlue.Apply(this, TitleBarArea, SettingsLayout.SmallWidth, SettingsLayout.SmallHeight, resizable: false);
        TitleText.Margin = new Thickness(FlashTokens.Space.L, 0, 0, 0);
        Notes.Padding = new Thickness(SettingsLayout.PageInset, FlashTokens.Space.M, SettingsLayout.PageInset, FlashTokens.Space.Xl);
        Notes.Spacing = SettingsLayout.NotesLineGap;
        FooterBar.Padding = new Thickness(SettingsLayout.PageInset, FlashTokens.Space.S, SettingsLayout.PageInset, FlashTokens.Space.S);
        DoneButton.Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0);
        DoneButton.Click += (_, _) => Close();

        foreach (var line in Kit.Settings.WhatsNew.Lines(notes))
        {
            Notes.Children.Add(line.Kind switch
            {
                NotesLineKind.Heading => Heading(line.Text),
                NotesLineKind.Subheading => InlineBlock(line.Text, "SettingsHeading"),
                NotesLineKind.Bullet => Bullet(line.Text),
                NotesLineKind.Blank => new Border { Height = SettingsLayout.NotesBullet },
                _ => InlineBlock(line.Text, "SettingsBody"),
            });
        }

        Root.Loaded += (_, _) => TitleBarArea.Height = AppWindow.TitleBar.Height / (Root.XamlRoot?.RasterizationScale ?? 1);
        Root.KeyDown += (_, e) =>
        {
            if (e.Key is Windows.System.VirtualKey.Escape or Windows.System.VirtualKey.Enter)
            {
                Close();
            }
        };
        Closed += (_, _) => Gone?.Invoke();
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Root;

    private static FrameworkElement Heading(string text)
    {
        var (version, date) = Kit.Settings.WhatsNew.SplitHeading(text);
        if (date.Length == 0)
        {
            return SettingsUi.Text(text, "SettingsPageTitle");
        }
        var row = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.Xs),
        };
        var badge = new Border
        {
            Background = NotesLook.Brush("FlashFillSelectedElevatedBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Capsule),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            VerticalAlignment = VerticalAlignment.Center,
            Child = NotesLook.Line($"v{version.TrimStart('v', 'V')}", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"),
        };
        var dateLabel = NotesLook.Line(date, "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextTertiaryBrush");
        row.Children.Add(badge);
        row.Children.Add(dateLabel);
        return row;
    }

    private static Grid Bullet(string text)
    {
        var row = new Grid
        {
            ColumnSpacing = SettingsLayout.NotesBullet,
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.Xs),
        };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var dot = NotesLook.Line("\u2022", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashAccentTextBrush");
        dot.VerticalAlignment = VerticalAlignment.Top;

        var body = InlineBlock(text, "SettingsBody");
        Grid.SetColumn(body, 1);

        row.Children.Add(dot);
        row.Children.Add(body);
        return row;
    }

    private static TextBlock InlineBlock(string text, string styleKey)
    {
        var block = SettingsUi.Text("", styleKey);
        block.TextWrapping = TextWrapping.Wrap;
        block.IsTextSelectionEnabled = true;
        foreach (var span in Kit.Settings.WhatsNew.InlineSpans(text))
        {
            var run = new Run { Text = span.Text };
            if (span.Style.HasFlag(InlineStyle.Bold))
            {
                run.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Match);
            }
            if (span.Style.HasFlag(InlineStyle.Italic))
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            if (span.Style.HasFlag(InlineStyle.Code))
            {
                run.FontFamily = NotesLook.Mono;
                run.FontSize = FlashTokens.Font.Size.Code;
                run.Foreground = NotesLook.Brush("FlashAccentTextBrush");
            }
            if (span.Style.HasFlag(InlineStyle.Strikethrough))
            {
                run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            }
            if (span.Link is { } uri)
            {
                var link = new Hyperlink
                {
                    NavigateUri = uri,
                    Foreground = NotesLook.Brush("FlashAccentTextBrush"),
                };
                link.Inlines.Add(run);
                block.Inlines.Add(link);
            }
            else
            {
                block.Inlines.Add(run);
            }
        }
        return block;
    }
}
