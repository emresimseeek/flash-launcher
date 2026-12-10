using Flash.App.Launcher;
using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App;

/// <summary>
/// The Now Playing scope's Media Controller: the model fed from the scope's reads, the surface drawing it,
/// the cover and its backdrop, the lyrics lookup, the clock that moves the position while it shows, and the
/// output device's volume bar, watched only while it shows.
/// </summary>
public partial class App
{
    // The Mac redraws the position and the lyric line twice a second; the clock extrapolates in between.
    private static readonly TimeSpan _mediaTickInterval = TimeSpan.FromMilliseconds(500);

    private MediaPreferences? _mediaPreferences;
    private MediaControllerModel? _media;
    private MediaOutputModel? _mediaAudio;
    private MediaControllerSurfaceView? _mediaView;
    private LrcLibLyrics? _lrcLib;
    private DispatcherQueueTimer? _mediaTick;
    private readonly MediaArtCache _mediaArt = new();
    private string? _artKey;
    private int _artGeneration;

    private MediaPreferences MediaSettings => _mediaPreferences ??= new MediaPreferences(_uiState ?? new MemoryStore());

    private void StartMediaController(DispatcherQueue queue, LauncherWindow window, NowPlayingFeed feed)
    {
        // A test launch never asks the network: its lyrics pane reads as not found.
        ILyricsSource lyrics = Program.Switches.IsTestLaunch ? new NoLyrics() : (_lrcLib = new LrcLibLyrics(PackageVersion()));
        var media = new MediaControllerModel(lyrics, MediaSettings, work => queue.TryEnqueue(() => work()));
        _media = media;
        // A test launch never touches the real output: its bar reads as no device.
        IMediaOutput output = Program.Switches.IsTestLaunch ? new NoOutput() : new Win32MediaOutput();
        var audio = new MediaOutputModel(output, work => queue.TryEnqueue(() => work()));
        _mediaAudio = audio;
        _mediaView = new MediaControllerSurfaceView(new MediaSurfaceCommands(
            () => MediaIntent(MediaKeyIntent.TogglePlay),
            () => MediaIntent(MediaKeyIntent.Previous),
            () => MediaIntent(MediaKeyIntent.Next),
            index => media.Select(index),
            media.ToggleLyrics,
            () => MediaIntent(MediaKeyIntent.Refresh),
            fraction =>
            {
                if (media.Clock.CanSeek)
                {
                    SeekShown(media.SeekTo(fraction, DateTimeOffset.UtcNow));
                }
            },
            index =>
            {
                if (media.SeekToLine(index, DateTimeOffset.UtcNow) is { } position)
                {
                    SeekShown(position);
                }
            },
            () => MediaIntent(MediaKeyIntent.ShowInPlayer),
            LaunchPlayer),
            new MediaAudioCommands(
                () => MediaIntent(MediaKeyIntent.ToggleMute),
                audio.DragVolume,
                () => MediaStatus(audio.EndVolumeDrag()),
                () => MediaHandoff.OpenSoundSettings()));
        media.Changed += ShowMedia;
        audio.Changed += () => _mediaView?.ShowAudio(audio.Bar);
        feed.Updated += () => MediaRead(feed);
        _mediaTick = queue.CreateTimer();
        _mediaTick.Interval = _mediaTickInterval;
        _mediaTick.Tick += (_, _) => _mediaView?.Tick(media, DateTimeOffset.UtcNow);
        window.AttachMediaController(_mediaView, media, MediaIntent);
        // The first open draws the reading state before any read has come back, and the bar with no device.
        ShowMedia();
        _mediaView.ShowAudio(audio.Bar);
    }

    // A read while the scope is open moves the controller on; the scope's close ends the lookup and the clock.
    private void MediaRead(NowPlayingFeed feed)
    {
        if (_media is not { } media)
        {
            return;
        }
        if (!feed.IsOpen)
        {
            if (_mediaTick is { IsRunning: true } running)
            {
                running.Stop();
                media.Stop();
                _mediaAudio?.Close();
                media.Update(Array.Empty<NowPlayingEntry>(), reading: true, status: null);
            }
            return;
        }
        if (_mediaTick is { IsRunning: false } tick)
        {
            // The pills are read on each open, so a player installed meanwhile shows up.
            _mediaView?.SetLaunchers(MediaPlayers.Launchers(_catalog?.Entries ?? Enumerable.Empty<AppEntry>()));
            _mediaAudio?.Open();
        }
        media.Update(feed.Entries, feed.IsReading, feed.StatusLine);
        if (_mediaTick is { IsRunning: false } idle)
        {
            idle.Start();
        }
    }

    private void ShowMedia()
    {
        if (_media is not { } media || _mediaView is not { } view)
        {
            return;
        }
        view.Show(media, DateTimeOffset.UtcNow);
        // A player picked here moves the panel's selected row with it, so every action names that player.
        _window?.SyncMediaSelection();
        if (media.ArtKey != _artKey)
        {
            _artKey = media.ArtKey;
            _ = LoadArtAsync(media.ArtKey, media.Selected?.Record.Token, view.CoverPixelSide);
        }
    }

    // Each load owns a generation; a track change meanwhile makes it late, and a late load is dropped. A
    // cover the player has not published yet reads as none and is asked for again on the next read.
    private async Task LoadArtAsync(string key, string? token, int pixelSide)
    {
        var generation = ++_artGeneration;
        var images = await ArtOfAsync(key, token, pixelSide);
        if (generation != _artGeneration)
        {
            return;
        }
        if (images is null)
        {
            _artKey = null;
        }
        _mediaView?.ShowArt(images?.Art, images?.Backdrop);
    }

    // The cover behind token from the cache the surface and the tray player share; UI thread. Null when
    // the player published no cover (yet).
    private Task<MediaArtImages?> ArtOfAsync(string key, string? token, int pixelSide) =>
        token is null || _nowPlaying is not { } feed
            ? Task.FromResult<MediaArtImages?>(null)
            : _mediaArt.GetAsync(key, () => feed.ReadArtAsync(token), pixelSide);

    private bool MediaIntent(MediaKeyIntent intent)
    {
        if (_media is not { } media || _nowPlaying is not { } feed)
        {
            return false;
        }
        var token = media.Selected?.Record.Token;
        switch (intent)
        {
            case MediaKeyIntent.TogglePlay when token is not null:
                feed.Perform(token, MediaCommand.Toggle, MediaStatus);
                return true;
            case MediaKeyIntent.Previous when token is not null && media.Stage.CanPrevious:
                feed.Perform(token, MediaCommand.Previous, MediaStatus);
                return true;
            case MediaKeyIntent.Next when token is not null && media.Stage.CanNext:
                feed.Perform(token, MediaCommand.Next, MediaStatus);
                return true;
            case MediaKeyIntent.NextPlayer:
                return media.SelectNextPlayer();
            case MediaKeyIntent.PreviousPlayer:
                return media.SelectPreviousPlayer();
            case MediaKeyIntent.ToggleLyrics:
                media.ToggleLyrics();
                return true;
            case MediaKeyIntent.Refresh:
                feed.Refresh();
                media.RetryLyrics();
                _mediaAudio?.Refresh();
                return true;
            case MediaKeyIntent.ToggleMute when _mediaAudio is { } audio:
                MediaStatus(audio.ToggleMute());
                return true;
            case MediaKeyIntent.ShowInPlayer when token is not null:
                ShowTrackInApp(token);
                return true;
            case MediaKeyIntent.ToggleTrayPlayer:
                MediaSettings.IsTrayEnabled = !MediaSettings.IsTrayEnabled;
                return true;
            default:
                return false;
        }
    }

    // A refused seek reads the players again, so the clock goes back to where the player really is.
    private void SeekShown(TimeSpan position)
    {
        if (_media?.Selected?.Record.Token is { } token && _nowPlaying is { } feed)
        {
            feed.Seek(token, position, line =>
            {
                MediaStatus(line);
                if (line is not null)
                {
                    feed.Refresh();
                }
            });
        }
        if (_media is { } media)
        {
            _mediaView?.Tick(media, DateTimeOffset.UtcNow);
        }
    }

    // A player that refuses says so on the panel's status line; one that takes the command says nothing.
    private void MediaStatus(string? line)
    {
        if (line is not null)
        {
            ((IActionHost)this).SetActionStatus(line);
        }
    }

    private void StopMediaController()
    {
        _mediaTick?.Stop();
        _media?.Stop();
        _mediaAudio?.Close();
        _lrcLib?.Dispose();
    }

    private sealed class NoLyrics : ILyricsSource
    {
        public Task<LyricsLookup> LoadAsync(LyricsQuery query, CancellationToken cancel) => Task.FromResult(LyricsLookup.Miss);
    }

    private sealed class NoOutput : IMediaOutput
    {
        public event Action<MediaOutputLevel?>? Changed
        {
            add { }
            remove { }
        }

        public MediaOutputRead Read() => MediaOutputRead.None;

        public bool SetVolume(float level) => false;

        public bool SetMuted(bool muted) => false;

        public void StartWatching()
        {
        }

        public void StopWatching()
        {
        }
    }
}
