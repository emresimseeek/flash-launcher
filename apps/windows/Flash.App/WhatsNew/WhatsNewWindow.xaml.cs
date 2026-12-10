using Flash.App.Settings;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.WhatsNew;

/// <summary>The bundled release notes, line by line; inline Markdown stays as plain text.</summary>
internal sealed partial class WhatsNewWindow : Window
{
    /// <summary>Raised when the window closed.</summary>
    public event Action? Gone;

    public WhatsNewWindow(string notes)
    {
        InitializeComponent();
        _ = WindowGlue.Apply(this, TitleBarArea, SettingsLayout.SmallWidth, SettingsLayout.SmallHeight, resizable: false);
        TitleText.Margin = new Thickness(Flash.Design.FlashTokens.Space.L, 0, 0, 0);
        Notes.Padding = new Thickness(SettingsLayout.PageInset);
        Notes.Spacing = SettingsLayout.NotesLineGap;
        foreach (var line in Kit.Settings.WhatsNew.Lines(notes))
        {
            Notes.Children.Add(line.Kind switch
            {
                NotesLineKind.Heading => SettingsUi.Text(line.Text, "SettingsPageTitle"),
                NotesLineKind.Subheading => SettingsUi.Text(line.Text, "SettingsBodyMedium"),
                NotesLineKind.Bullet => Bullet(line.Text),
                NotesLineKind.Blank => new Border { Height = SettingsLayout.NotesBullet },
                _ => SettingsUi.Text(line.Text),
            });
        }
        Root.Loaded += (_, _) => TitleBarArea.Height = AppWindow.TitleBar.Height / (Root.XamlRoot?.RasterizationScale ?? 1);
        Root.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Escape)
            {
                Close();
            }
        };
        Closed += (_, _) => Gone?.Invoke();
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Root;

    private static StackPanel Bullet(string text)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.NotesBullet };
        row.Children.Add(SettingsUi.Text("•"));
        var body = SettingsUi.Text(text);
        body.MaxWidth = SettingsLayout.NotesTextMaxWidth;
        row.Children.Add(body);
        return row;
    }
}
