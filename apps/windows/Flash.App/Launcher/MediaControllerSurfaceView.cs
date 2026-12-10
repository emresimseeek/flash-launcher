using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.NowPlaying;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Launcher;

/// <summary>What the Media Controller's controls ask the app to do.</summary>
/// <param name="TogglePlay">Play or pause the shown track.</param>
/// <param name="Previous">The previous track.</param>
/// <param name="Next">The next track.</param>
/// <param name="SelectPlayer">Show the track of the player at this index.</param>
/// <param name="ToggleLyrics">Show or hide the lyrics pane.</param>
/// <param name="Refresh">Read the players again.</param>
/// <param name="Seek">Move the shown track to this fraction of its length.</param>
/// <param name="SeekToLine">Move the shown track to the start of this synced line.</param>
/// <param name="ShowInPlayer">Bring the shown track's player forward.</param>
/// <param name="Launch">Open the player with this app id (a launch pill).</param>
internal sealed record MediaSurfaceCommands(
    Action TogglePlay,
    Action Previous,
    Action Next,
    Action<int> SelectPlayer,
    Action ToggleLyrics,
    Action Refresh,
    Action<double> Seek,
    Action<int> SeekToLine,
    Action ShowInPlayer,
    Action<string> Launch);

/// <summary>
/// The Now Playing scope drawn as one surface in place of the track rows: the player on the left (its state,
/// the players to switch between, the cover, the track, the position and the transport), the lyrics on the
/// right, the output's volume bar under both, and the cover blurred behind it all. With no track it offers to
/// open an installed player instead of the transport. It draws what <see cref="MediaControllerModel"/> says; nothing on
/// it takes focus from the search field, so typing and the panel keys keep working.
/// </summary>
internal sealed class MediaControllerSurfaceView
{
    private readonly MediaSurfaceCommands _commands;
    private readonly Grid _root = new();
    private readonly Image _backdrop = new() { Stretch = Stretch.UniformToFill, IsHitTestVisible = false };
    private readonly LinearGradientBrush _scrim = MediaPaint.NewScrim();
    private readonly ColumnDefinition _lyricsColumn = new() { Width = new GridLength(1, GridUnitType.Star) };
    private readonly Ellipse _dot = new() { Width = FlashTokens.Media.StatusDotSize, Height = FlashTokens.Media.StatusDotSize, VerticalAlignment = VerticalAlignment.Center };
    private readonly SolidColorBrush _dotBrush = TokenColor.Brush(FlashTokens.Color.Text.Tertiary.Dark);
    private readonly TextBlock _eyebrow;
    private readonly StackPanel _players = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
    private readonly Button _lyricsToggle;
    private readonly Button _openApp;
    private readonly Grid _artSlot = new();
    private readonly Border _art = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    private readonly SolidColorBrush _wellBrush = TokenColor.Brush(FlashTokens.Color.Fill.Control.Dark);
    private readonly Image _artImage = new() { Stretch = Stretch.UniformToFill };
    private readonly SymbolIcon _artGlyph = new(Symbol.Audio) { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock _title;
    private readonly TextBlock _subtitle;
    private readonly Grid _scrubber = new() { ColumnSpacing = FlashTokens.Space.S };
    private readonly TextBlock _elapsed;
    private readonly TextBlock _duration;
    private readonly MediaScrubber _bar;
    private readonly Button _previous;
    private readonly Button _play;
    private readonly SymbolIcon _playGlyph = new(Symbol.Play);
    private readonly Button _next;
    private readonly StackPanel _transport = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.L, HorizontalAlignment = HorizontalAlignment.Center };
    private readonly StackPanel _launchers = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, HorizontalAlignment = HorizontalAlignment.Center };
    private readonly MediaAudioBarView _audio;
    private readonly Border _divider = new() { VerticalAlignment = VerticalAlignment.Stretch };
    private readonly Grid _lyricsPane = new() { RowSpacing = FlashTokens.Space.S };
    private readonly TextBlock _badge;
    private readonly ScrollViewer _lyricsScroll = new()
    {
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        IsTabStop = false,
        AllowFocusOnInteraction = false,
    };
    private readonly ScrollViewer _messageScroll = new()
    {
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        IsTabStop = false,
        AllowFocusOnInteraction = false,
    };
    private readonly StackPanel _lines = new() { Spacing = FlashTokens.Media.LyricsLineGap };
    private readonly TextBlock _message;
    private readonly List<TextBlock> _lineTexts = [];
    private LyricsPane? _shownLyrics;
    private IReadOnlyList<string> _shownPlayers = Array.Empty<string>();
    private IReadOnlyList<MediaLauncher> _launchPills = Array.Empty<MediaLauncher>();
    private IHighContrastSettings? _contrast;
    private int _shownPlayer = -1;
    private int _activeLine = -1;
    private MediaTone _tone;

    public MediaControllerSurfaceView(MediaSurfaceCommands commands, MediaAudioCommands audio)
    {
        _commands = commands;
        _audio = new MediaAudioBarView(audio);
        _eyebrow = MediaPaint.Text(MediaPaint.Eyebrow, FlashTokens.Font.Size.Keycap);
        _title = MediaPaint.Text(MediaPaint.Title, FlashTokens.Font.Size.Heading2);
        _title.HorizontalAlignment = HorizontalAlignment.Center;
        _subtitle = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Footer);
        _subtitle.HorizontalAlignment = HorizontalAlignment.Center;
        _elapsed = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
        _elapsed.HorizontalTextAlignment = TextAlignment.Right;
        _duration = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
        _badge = MediaPaint.Text(MediaPaint.Eyebrow, FlashTokens.Font.Size.Keycap);
        _message = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Footer);
        _message.TextWrapping = TextWrapping.Wrap;
        _message.TextTrimming = TextTrimming.None;

        _lyricsToggle = MediaPaint.Glyph(Symbol.AlignLeft, FlashTokens.Media.SmallButtonSize, "Toggle Lyrics", () => _commands.ToggleLyrics());
        AutomationProperties.SetAutomationId(_lyricsToggle, "flash.media.toggleLyrics");
        _openApp = MediaPaint.Glyph(Symbol.OpenWith, FlashTokens.Media.SmallButtonSize, "Show in Player", () => _commands.ShowInPlayer());
        AutomationProperties.SetAutomationId(_openApp, "flash.media.openApp");
        _previous = MediaPaint.Glyph(Symbol.Previous, FlashTokens.Media.StepButtonSize, "Previous Track", () => _commands.Previous());
        _play = MediaPaint.Glyph(Symbol.Play, FlashTokens.Media.PlayButtonSize, "Play or Pause", () => _commands.TogglePlay());
        _play.Content = _playGlyph;
        _play.Style = MediaPaint.PrimaryFace;
        _next = MediaPaint.Glyph(Symbol.Next, FlashTokens.Media.StepButtonSize, "Next Track", () => _commands.Next());

        // The cover sits in a well that shows a note glyph until a cover arrives.
        _dot.Fill = _dotBrush;
        var well = new Grid();
        well.Children.Add(_artGlyph);
        well.Children.Add(_artImage);
        _art.Child = well;
        _art.CornerRadius = new CornerRadius(FlashTokens.Media.ArtworkRadius);
        _artSlot.Children.Add(_art);
        // The cover takes what height the panel leaves it, up to its size, and stays square.
        _artSlot.SizeChanged += (_, e) =>
        {
            var side = Math.Min(Math.Min(e.NewSize.Width, e.NewSize.Height), FlashTokens.Media.ArtworkSize);
            _art.Width = side;
            _art.Height = side;
        };

        var top = TopRow();

        _bar = new MediaScrubber(fraction => _commands.Seek(fraction), "flash.media.scrubber");
        BuildScrubber();

        _transport.Children.Add(_previous);
        _transport.Children.Add(_play);
        _transport.Children.Add(_next);
        AutomationProperties.SetAutomationId(_launchers, "flash.media.launchers");

        var left = new Grid
        {
            RowSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Media.PadH, FlashTokens.Space.M, FlashTokens.Media.PadH, FlashTokens.Space.M),
        };
        Stack(left, top, GridLength.Auto);
        Stack(left, _artSlot, new GridLength(1, GridUnitType.Star));
        Stack(left, _title, GridLength.Auto);
        Stack(left, _subtitle, GridLength.Auto);
        Stack(left, _scrubber, GridLength.Auto);
        Stack(left, _transport, GridLength.Auto);
        Grid.SetRow(_launchers, left.RowDefinitions.Count - 1);
        left.Children.Add(_launchers);

        BuildLyricsPane();

        // The divider style draws a horizontal rule; stood up, its thickness becomes the width and the height follows the pane.
        _divider.Style = SettingsUi.StyleOf("SettingsDivider");
        _divider.Height = double.NaN;
        _divider.Width = FlashTokens.Launcher.DividerWidth;
        _divider.Margin = new Thickness(0, FlashTokens.Space.L, 0, FlashTokens.Space.L);
        var content = new Grid();
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        content.ColumnDefinitions.Add(_lyricsColumn);
        Place(content, left, 0);
        Place(content, _divider, 1);
        Place(content, _lyricsPane, 2);

        var frame = new Grid();
        Stack(frame, content, new GridLength(1, GridUnitType.Star));
        Stack(frame, _audio.Root, GridLength.Auto);

        var scrim = new Border { Background = _scrim, IsHitTestVisible = false };
        AutomationProperties.SetAccessibilityView(_backdrop, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        _root.Children.Add(_backdrop);
        _root.Children.Add(scrim);
        _root.Children.Add(frame);
        AutomationProperties.SetAutomationId(_root, "flash.media.controller");
        // Code-painted colours are picked for the panel's theme, so a theme switch paints them again.
        _root.ActualThemeChanged += (_, _) => Repaint();
        Repaint();
    }

    /// <summary>The surface, placed in the panel's plugin slot while the Now Playing scope is open.</summary>
    public FrameworkElement Root => _root;

    /// <summary>The largest side the cover is drawn at, in physical pixels at the surface's scale.</summary>
    public int CoverPixelSide => (int)Math.Ceiling(FlashTokens.Media.ArtworkSize * (_root.XamlRoot?.RasterizationScale ?? 1));

    /// <summary>Follows the contrast theme, under which the code-painted colours give way to the styles'.</summary>
    public void AttachContrast(IHighContrastSettings contrast)
    {
        _contrast = contrast;
        contrast.Changed += (_, _) => Repaint();
        Repaint();
    }

    /// <summary>Draws the stage and the lyrics as <paramref name="model"/> has them now.</summary>
    public void Show(MediaControllerModel model, DateTimeOffset now)
    {
        var stage = model.Stage;
        _tone = stage.Tone;
        _dotBrush.Color = TokenColor.For(ToneColor(_tone), Dark);
        _eyebrow.Text = stage.Eyebrow;
        _title.Text = stage.Title;
        _subtitle.Text = stage.Subtitle;
        AutomationProperties.SetName(_title, stage.Title);
        ShowPlayers(stage.Players, stage.SelectedPlayer);
        _scrubber.Visibility = stage.HasTrack && model.Clock.HasDuration ? Visibility.Visible : Visibility.Collapsed;
        _previous.IsEnabled = stage.CanPrevious;
        _next.IsEnabled = stage.CanNext;
        _play.IsEnabled = stage.HasTrack;
        // As on the Mac: the transport and the player button need a track; with none, once the players were
        // read, the launch pills take the transport's place.
        _transport.Visibility = stage.HasTrack ? Visibility.Visible : Visibility.Collapsed;
        _openApp.Visibility = _transport.Visibility;
        _launchers.Visibility = model.ShowsLaunchers && _launchPills.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        _playGlyph.Symbol = stage.IsPlaying ? Symbol.Pause : Symbol.Play;
        AutomationProperties.SetName(_play, stage.IsPlaying ? "Pause" : "Play");

        var lyricsShown = model.ShowsLyrics;
        _lyricsColumn.Width = lyricsShown ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        _lyricsPane.Visibility = lyricsShown ? Visibility.Visible : Visibility.Collapsed;
        _divider.Visibility = _lyricsPane.Visibility;
        AutomationProperties.SetName(_lyricsToggle, lyricsShown ? "Hide Lyrics" : "Show Lyrics");
        if (!ReferenceEquals(model.Lyrics, _shownLyrics))
        {
            ShowLyrics(model.Lyrics);
        }
        Tick(model, now);
    }

    /// <summary>Draws the output's volume, mute state and device.</summary>
    public void ShowAudio(MediaAudioBar bar) => _audio.Show(bar);

    /// <summary>Sets the launch pills the idle surface offers: the installed players, in order.</summary>
    public void SetLaunchers(IReadOnlyList<MediaLauncher> launchers)
    {
        if (launchers.SequenceEqual(_launchPills))
        {
            return;
        }
        _launchPills = launchers;
        _launchers.Children.Clear();
        foreach (var launcher in launchers)
        {
            var id = launcher.AppId;
            var pill = Pill(launcher.Title, MediaPaint.ButtonFace);
            AutomationProperties.SetName(pill, launcher.Title);
            pill.Click += (_, _) => _commands.Launch(id);
            _launchers.Children.Add(pill);
        }
        if (launchers.Count == 0)
        {
            _launchers.Visibility = Visibility.Collapsed;
        }
    }

    /// <summary>Moves the position, the times and the active lyric line on to <paramref name="now"/>.</summary>
    public void Tick(MediaControllerModel model, DateTimeOffset now)
    {
        var clock = model.Clock;
        _bar.Show(clock, now);
        _elapsed.Text = PlaybackClock.Format(clock.PositionAt(now));
        _duration.Text = PlaybackClock.Format(clock.Duration);
        if (model.Lyrics.IsSynced && model.ShowsLyrics)
        {
            MarkLine(model.ActiveLine(now));
        }
    }

    /// <summary>Shows <paramref name="art"/> in the well and <paramref name="backdrop"/> behind the surface;
    /// null puts the glyph and the plain panel back.</summary>
    public void ShowArt(ImageSource? art, ImageSource? backdrop)
    {
        _artImage.Source = art;
        _artGlyph.Visibility = art is null ? Visibility.Visible : Visibility.Collapsed;
        _backdrop.Source = backdrop;
        _backdrop.Visibility = HighContrast ? Visibility.Collapsed : Visibility.Visible;
    }

    private bool Dark => _root.ActualTheme == ElementTheme.Dark;

    private bool HighContrast => _contrast?.HighContrast ?? false;

    private static ThemedColor ToneColor(MediaTone tone) => tone switch
    {
        MediaTone.Playing => FlashTokens.Color.Status.Success,
        MediaTone.Paused => FlashTokens.Color.Status.Warning,
        _ => FlashTokens.Color.Text.Tertiary,
    };

    private void BuildLyricsPane()
    {
        var header = new Grid();
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var eyebrow = MediaPaint.Text(MediaPaint.Eyebrow, FlashTokens.Font.Size.Keycap);
        eyebrow.Text = "LYRICS";
        Place(header, eyebrow, 0);
        Place(header, _badge, 1);

        var body = new Grid();
        _lyricsScroll.Content = _lines;
        AutomationProperties.SetAutomationId(_lyricsScroll, "flash.media.lyrics");
        body.Children.Add(_lyricsScroll);
        // Plain lyrics run longer than the pane, so the message scrolls too.
        _messageScroll.Content = _message;
        body.Children.Add(_messageScroll);
        _lyricsPane.Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.L, FlashTokens.Space.L, FlashTokens.Space.L);
        Stack(_lyricsPane, header, GridLength.Auto);
        Stack(_lyricsPane, body, new GridLength(1, GridUnitType.Star));
    }

    private void ShowLyrics(LyricsPane lyrics)
    {
        _shownLyrics = lyrics;
        _activeLine = -1;
        _badge.Text = lyrics.Badge;
        _lines.Children.Clear();
        _lineTexts.Clear();
        _message.Text = lyrics.Message;
        _messageScroll.Visibility = lyrics.IsSynced ? Visibility.Collapsed : Visibility.Visible;
        _ = _messageScroll.ChangeView(null, 0, null, true);
        _lyricsScroll.Visibility = lyrics.IsSynced ? Visibility.Visible : Visibility.Collapsed;
        for (var i = 0; i < lyrics.Lines.Count; i++)
        {
            var index = i;
            var line = MediaPaint.Text(MediaPaint.Eyebrow, FlashTokens.Font.Size.Footer);
            line.Text = lyrics.Lines[i].Text;
            line.TextWrapping = TextWrapping.Wrap;
            line.TextTrimming = TextTrimming.None;
            line.Tapped += (_, _) => _commands.SeekToLine(index);
            _lineTexts.Add(line);
            _lines.Children.Add(line);
        }
        _ = _lyricsScroll.ChangeView(null, 0, null, true);
    }

    // The line the track stands on reads larger and in the primary ink, and is kept in the middle of the pane.
    private void MarkLine(int index)
    {
        if (index == _activeLine || index >= _lineTexts.Count)
        {
            return;
        }
        if (_activeLine >= 0 && _activeLine < _lineTexts.Count)
        {
            _lineTexts[_activeLine].Style = MediaPaint.Eyebrow;
            _lineTexts[_activeLine].FontSize = FlashTokens.Font.Size.Footer;
        }
        _activeLine = index;
        if (index < 0)
        {
            return;
        }
        var line = _lineTexts[index];
        line.Style = MediaPaint.Title;
        line.FontSize = FlashTokens.Font.Size.Heading3;
        line.UpdateLayout();
        var top = line.TransformToVisual(_lines).TransformPoint(default).Y;
        var offset = top - ((_lyricsScroll.ViewportHeight - line.ActualHeight) / 2);
        _ = _lyricsScroll.ChangeView(null, Math.Max(offset, 0), null, false);
    }

    private void ShowPlayers(IReadOnlyList<string> players, int selected)
    {
        if (players.SequenceEqual(_shownPlayers) && selected == _shownPlayer)
        {
            return;
        }
        _shownPlayers = players;
        _shownPlayer = selected;
        _players.Children.Clear();
        for (var i = 0; i < players.Count; i++)
        {
            var index = i;
            var pill = Pill(players[i], i == selected ? MediaPaint.PrimaryFace : MediaPaint.ButtonFace);
            pill.Click += (_, _) => _commands.SelectPlayer(index);
            _players.Children.Add(pill);
        }
    }

    // The search field keeps the keyboard while the controller shows, so a click on a pill must not take it.
    private static Button Pill(string title, Style face) => new()
    {
        Style = face,
        Content = title,
        Height = FlashTokens.Media.PillHeight,
        Padding = new Thickness(FlashTokens.Launcher.StorePillPadH, 0, FlashTokens.Launcher.StorePillPadH, 0),
        IsTabStop = false,
        AllowFocusOnInteraction = false,
    };

    private void BuildScrubber()
    {
        _scrubber.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Media.TimeLabelWidth) });
        _scrubber.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _scrubber.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Media.TimeLabelWidth) });
        Place(_scrubber, _elapsed, 0);
        Place(_scrubber, _bar.Root, 1);
        Place(_scrubber, _duration, 2);
    }

    private Grid TopRow()
    {
        var refresh = MediaPaint.Glyph(Symbol.Refresh, FlashTokens.Media.SmallButtonSize, "Refresh Media State", () => _commands.Refresh());
        var top = new Grid { ColumnSpacing = FlashTokens.Space.S };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Place(top, _dot, 0);
        Place(top, _eyebrow, 1);
        Place(top, _players, 2);
        Place(top, _lyricsToggle, 3);
        Place(top, _openApp, 4);
        Place(top, refresh, 5);
        return top;
    }

    // A contrast theme keeps only what its styles paint: no backdrop, scrim, well or status dot, whose
    // colours are the panel's own and would not follow the theme's.
    private void Repaint()
    {
        var dark = Dark;
        var contrast = HighContrast;
        _backdrop.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        _backdrop.Opacity = MediaPaint.BackdropOpacity(dark);
        _dot.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        _art.Background = contrast ? null : _wellBrush;
        _wellBrush.Color = TokenColor.For(FlashTokens.Color.Fill.Control, dark);
        MediaPaint.Scrim(_scrim, dark, contrast);
        _dotBrush.Color = TokenColor.For(ToneColor(_tone), dark);
    }

    private static void Place(Grid grid, FrameworkElement child, int column)
    {
        Grid.SetColumn(child, column);
        grid.Children.Add(child);
    }

    private static void Stack(Grid grid, FrameworkElement child, GridLength height)
    {
        grid.RowDefinitions.Add(new RowDefinition { Height = height });
        Grid.SetRow(child, grid.RowDefinitions.Count - 1);
        grid.Children.Add(child);
    }
}
