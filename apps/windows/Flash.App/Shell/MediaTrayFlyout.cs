using Flash.App.Launcher;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.NowPlaying;
using Microsoft.UI.System;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Flash.App.Shell;

/// <summary>What the tray player's controls ask the app to do.</summary>
/// <param name="TogglePlay">Play or pause the followed track.</param>
/// <param name="Previous">The previous track.</param>
/// <param name="Next">The next track.</param>
/// <param name="Seek">Move the followed track to this fraction of its length.</param>
/// <param name="OpenController">Close the flyout and open the Media Controller.</param>
/// <param name="HideFromTray">Close the flyout and turn the tray player off.</param>
internal sealed record MediaTrayCommands(
    Action TogglePlay,
    Action Previous,
    Action Next,
    Action<double> Seek,
    Action OpenController,
    Action HideFromTray);

/// <summary>
/// The tray player's flyout, the Windows form of the Mac's menu bar widget: the cover with the track, the
/// transport and the position beside it over the blurred cover, and a footer to open the Media Controller
/// or take the player out of the notification area. It opens over the icon and closes when it loses the
/// foreground, like a notification-area flyout.
/// </summary>
internal sealed partial class MediaTrayFlyout : Window
{
    private const double ArtSide = MediaLook.FlyoutCoverSide;
    private const double ContentHeight = MediaLook.FlyoutContentHeight;
    private const double FlyoutWidth = MediaLook.FlyoutWidth;
    private static readonly double _height = (FlashTokens.Space.M * 2) + ContentHeight + FlashTokens.Launcher.DividerWidth + FlashTokens.Launcher.FooterHeight;

    private readonly Grid _root = new();
    private readonly Image _backdrop = new() { Stretch = Stretch.UniformToFill, IsHitTestVisible = false };
    private readonly LinearGradientBrush _scrim = MediaPaint.NewScrim();
    private readonly Image _art = new() { Stretch = Stretch.UniformToFill };
    private readonly SymbolIcon _artGlyph = new(Symbol.Audio) { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock _title = MediaPaint.Text(MediaPaint.Title, FlashTokens.Font.Size.Body);
    private readonly TextBlock _subtitle = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.SectionHeader);
    private readonly TextBlock _elapsed = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
    private readonly TextBlock _remaining = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
    private readonly SymbolIcon _playGlyph = new(Symbol.Play);
    private readonly Button _play;
    private readonly MediaScrubber _scrubber;
    private readonly Grid _scrubberRow = new() { ColumnSpacing = FlashTokens.Space.S };
    private readonly ThemeSettings _theme;
    private bool _allowClose;
    private double _scale = 1;

    public MediaTrayFlyout(MediaTrayCommands commands)
    {
        _scrubber = new MediaScrubber(commands.Seek, "flash.media.tray.scrubber");
        var previous = MediaPaint.Glyph(Symbol.Previous, FlashTokens.Launcher.SearchFieldHeight, "Previous Track", commands.Previous);
        _play = MediaPaint.Glyph(Symbol.Play, FlashTokens.Launcher.SearchFieldHeight, "Play or Pause", commands.TogglePlay);
        _play.Content = _playGlyph;
        _play.Style = MediaPaint.PrimaryFace;
        var next = MediaPaint.Glyph(Symbol.Next, FlashTokens.Launcher.SearchFieldHeight, "Next Track", commands.Next);

        var well = new Grid { Width = ArtSide, Height = ArtSide };
        well.Children.Add(_artGlyph);
        well.Children.Add(_art);
        var cover = new Border
        {
            Child = well,
            // Borrowed: no media cover radius token yet.
            CornerRadius = new CornerRadius(FlashTokens.Radius.Popover),
            VerticalAlignment = VerticalAlignment.Center,
        };

        var transport = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.M };
        transport.Children.Add(previous);
        transport.Children.Add(_play);
        transport.Children.Add(next);

        _scrubberRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _scrubberRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _scrubberRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Place(_scrubberRow, _elapsed, 0);
        Place(_scrubberRow, _scrubber.Root, 1);
        Place(_scrubberRow, _remaining, 2);

        var details = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        details.Children.Add(_title);
        details.Children.Add(_subtitle);
        details.Children.Add(transport);
        details.Children.Add(_scrubberRow);

        var main = new Grid
        {
            ColumnSpacing = FlashTokens.Space.M,
            Height = ContentHeight,
            Margin = new Thickness(FlashTokens.Space.M, FlashTokens.Space.M, FlashTokens.Space.M, FlashTokens.Space.M),
        };
        main.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        main.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Place(main, cover, 0);
        Place(main, details, 1);

        var footer = new Grid { Height = FlashTokens.Launcher.FooterHeight, Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0) };
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var open = SettingsUi.Button(NowPlayingTray.ShowControllerLabel, commands.OpenController, automationId: "flash.media.tray.open");
        var hide = SettingsUi.Button(NowPlayingTray.HideLabel, commands.HideFromTray, automationId: "flash.media.tray.hide");
        open.VerticalAlignment = hide.VerticalAlignment = VerticalAlignment.Center;
        Place(footer, open, 0);
        Place(footer, hide, 2);

        var layout = new Grid();
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.Children.Add(main);
        var divider = new Border { Style = SettingsUi.StyleOf("SettingsDivider") };
        Grid.SetRow(divider, 1);
        layout.Children.Add(divider);
        Grid.SetRow(footer, 2);
        layout.Children.Add(footer);

        _root.Children.Add(_backdrop);
        _root.Children.Add(new Border { Background = _scrim, IsHitTestVisible = false });
        _root.Children.Add(layout);
        var sheet = new Border { Style = SettingsUi.StyleOf("SettingsSheet"), Child = _root };
        AutomationProperties.SetAutomationId(sheet, "flash.media.tray");
        Content = sheet;
        // The flyout matches the HUDs' look; their appearance is locked the same way.
        WindowGlue.ApplyAppearance(sheet, null);
        // Code-painted colours follow the theme, and a contrast theme drops them for the styles' own.
        _theme = ThemeSettings.CreateForWindowId(AppWindow.Id);
        _theme.Changed += (_, _) => DispatcherQueue.TryEnqueue(Repaint);
        _root.ActualThemeChanged += (_, _) => Repaint();
        Repaint();

        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        }
        AppWindow.IsShownInSwitchers = false;
        AppWindow.Closing += (_, args) =>
        {
            // Alt+F4 closes the flyout the way losing the foreground does; only the app's quit ends it.
            if (!_allowClose)
            {
                args.Cancel = true;
                Dismiss();
            }
        };
        Activated += (_, args) =>
        {
            if (args.WindowActivationState == WindowActivationState.Deactivated && AppWindow.IsVisible)
            {
                Dismiss();
            }
        };
    }

    /// <summary>When the flyout last closed on its own, so the click that closed it does not reopen it.</summary>
    public DateTimeOffset? ClosedAt { get; private set; }

    /// <summary>Whether the flyout is open.</summary>
    public bool IsOpen => AppWindow.IsVisible;

    /// <summary>The cover's side in physical pixels at the scale of the monitor the flyout last opened on.</summary>
    public int CoverPixelSide => (int)Math.Ceiling(ArtSide * _scale);

    /// <summary>Opens the flyout over the icon at <paramref name="anchorX"/>, <paramref name="anchorY"/> (screen pixels).</summary>
    public void Open(int anchorX, int anchorY)
    {
        var (area, scale) = WindowGlue.MonitorAt(anchorX, anchorY);
        _scale = scale;
        var width = (int)Math.Round(FlyoutWidth * scale);
        var height = (int)Math.Round(_height * scale);
        var margin = (int)Math.Round(FlashTokens.Space.M * scale);
        var (x, y) = NowPlayingTray.FlyoutAt(anchorX, anchorY, new ScreenRect(area.X, area.Y, area.Width, area.Height), (width, height), margin);
        AppWindow.MoveAndResize(new RectInt32(x, y, width, height));
        ClosedAt = null;
        AppWindow.Show();
        _ = WindowGlue.Activate(this);
    }

    /// <summary>Draws the followed track as <paramref name="tray"/> has it at <paramref name="now"/>.</summary>
    public void Show(NowPlayingTray tray, DateTimeOffset now)
    {
        var view = tray.View;
        _title.Text = view.Title;
        _subtitle.Text = view.Subtitle;
        _playGlyph.Symbol = view.IsPlaying ? Symbol.Pause : Symbol.Play;
        AutomationProperties.SetName(_play, view.IsPlaying ? "Pause" : "Play");
        Tick(tray, now);
    }

    /// <summary>Moves the position and the times on to <paramref name="now"/>.</summary>
    public void Tick(NowPlayingTray tray, DateTimeOffset now)
    {
        _scrubberRow.Visibility = tray.Clock.HasDuration ? Visibility.Visible : Visibility.Collapsed;
        _scrubber.Show(tray.Clock, now);
        _elapsed.Text = PlaybackClock.Format(tray.Clock.PositionAt(now));
        _remaining.Text = tray.Remaining(now);
    }

    /// <summary>Shows <paramref name="art"/> and <paramref name="backdrop"/>, or the glyph and the plain sheet for null.</summary>
    public void ShowArt(ImageSource? art, ImageSource? backdrop)
    {
        _art.Source = art;
        _artGlyph.Visibility = art is null ? Visibility.Visible : Visibility.Collapsed;
        _backdrop.Source = backdrop;
    }

    /// <summary>Closes the flyout.</summary>
    public void Dismiss()
    {
        if (AppWindow.IsVisible)
        {
            ClosedAt = DateTimeOffset.UtcNow;
            AppWindow.Hide();
        }
    }

    /// <summary>Ends the flyout for good, on quit.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        Close();
    }

    private void Repaint()
    {
        var contrast = _theme.HighContrast;
        var dark = _root.ActualTheme == ElementTheme.Dark;
        _backdrop.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        _backdrop.Opacity = MediaLook.BackdropOpacity(dark);
        MediaPaint.Scrim(_scrim, dark, contrast);
    }

    private static void Place(Grid grid, FrameworkElement child, int column)
    {
        Grid.SetColumn(child, column);
        grid.Children.Add(child);
    }
}
