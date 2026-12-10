using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The app's steps out of Flash, recorded instead of done.</summary>
internal sealed class FakeHandoff : IMediaHandoff
{
    public List<string> Done { get; } = [];

    public void FocusWindow(string token) => Done.Add($"focus {token}");

    public void OpenApp(string appId) => Done.Add($"open {appId}");

    public void OpenUri(string uri) => Done.Add($"uri {uri}");
}

/// <summary>The players the Media Controller opens or brings forward, the one gate every step out of Flash
/// takes, and the controller's entries in the actions panel.</summary>
public sealed class MediaPlayersTests
{
    private static readonly AppEntry _spotifyStore = new("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify", AppKind.Packaged, null, 0, "1");
    private static readonly AppEntry _spotifyClassic = new(@"C:\Users\u\AppData\Roaming\Spotify\Spotify.exe", "Spotify", AppKind.Classic, @"C:\Users\u\AppData\Roaming\Spotify\Spotify.exe", 0, "1");
    private static readonly AppEntry _mediaPlayer = new("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "Media Player", AppKind.Packaged, null, 0, "1");
    private static readonly AppEntry _paint = new("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", AppKind.Packaged, null, 0, "1");

    private static bool NothingRuns(string exe) => false;

    [Fact]
    public void LaunchPillsOfferTheInstalledPlayersInTheMacsOrder()
    {
        var pills = MediaPlayers.Launchers([_paint, _mediaPlayer, _spotifyStore]);
        Assert.Equal([new MediaLauncher(_spotifyStore.Id, "Open Spotify"), new MediaLauncher(_mediaPlayer.Id, "Open Media Player")], pills);
        Assert.Equal([new MediaLauncher(_spotifyClassic.Id, "Open Spotify")], MediaPlayers.Launchers([_spotifyClassic, _paint]));
        Assert.Empty(MediaPlayers.Launchers([_paint]));
    }

    [Fact]
    public void BothSpotifyInstallsGiveOnePillForTheStoreOne()
    {
        Assert.Equal([new MediaLauncher(_spotifyStore.Id, "Open Spotify")], MediaPlayers.Launchers([_spotifyClassic, _spotifyStore]));
    }

    [Fact]
    public void ADesktopPlayersFileNameFindsItsShortcut()
    {
        Assert.Same(_spotifyClassic, MediaPlayers.EntryFor("Spotify.exe", [_paint, _spotifyClassic]));
        Assert.Same(_mediaPlayer, MediaPlayers.EntryFor(_mediaPlayer.Id, [_mediaPlayer]));
        Assert.Null(MediaPlayers.EntryFor("MSEdge", [_paint]));
        Assert.Null(MediaPlayers.EntryFor("", [_paint]));
    }

    [Fact]
    public void ShowInPlayerBringsTheFrontmostMatchingWindowForward()
    {
        MediaWindow[] windows =
        [
            new("w1", null, "Code.exe"),
            new("w2", _spotifyStore.Id, "Spotify.exe"),
            new("w3", _spotifyStore.Id, "Spotify.exe"),
        ];
        Assert.Equal(new MediaShowTarget.Window("w2"), MediaPlayers.ShowTarget(_spotifyStore.Id, _spotifyStore, windows, NothingRuns));
        Assert.Equal(new MediaShowTarget.Window("w2"), MediaPlayers.ShowTarget("Spotify.exe", null, [new("w1", null, "Code.exe"), new("w2", null, "SPOTIFY.EXE")], NothingRuns));
        Assert.Equal(new MediaShowTarget.Window("w9"), MediaPlayers.ShowTarget(_spotifyClassic.Id, _spotifyClassic, [new("w9", null, "Spotify.exe")], NothingRuns));
    }

    [Fact]
    public void AWindowsOwnAppIdIsMatchedBeforeItsProcessAndItsFileName()
    {
        const string source = "Contoso.Player";
        MediaWindow[] windows =
        [
            new("byExe", null, "player.exe"),
            new("byProcess", source, "host.exe"),
            new("byWindow", null, "host.exe") { WindowAppId = source },
        ];
        var classic = new AppEntry(@"C:\Contoso\player.exe", "Player", AppKind.Classic, @"C:\Contoso\player.exe", 0, "1");
        Assert.Equal(new MediaShowTarget.Window("byWindow"), MediaPlayers.ShowTarget(source, classic, windows, NothingRuns));
        Assert.Equal(new MediaShowTarget.Window("byProcess"), MediaPlayers.ShowTarget(source, classic, windows[..2], NothingRuns));
        Assert.Equal(new MediaShowTarget.Window("byExe"), MediaPlayers.ShowTarget(source, classic, windows[..1], NothingRuns));
    }

    [Fact]
    public void WithoutAWindowTheInstalledPlayerOpensElseNothingIsFaked()
    {
        MediaWindow[] windows = [new("w1", null, "Code.exe")];
        Assert.Equal(new MediaShowTarget.Launch(_mediaPlayer.Id), MediaPlayers.ShowTarget(_mediaPlayer.Id, _mediaPlayer, windows, NothingRuns));
        Assert.Equal(new MediaShowTarget.Launch(_spotifyClassic.Id), MediaPlayers.ShowTarget("Spotify.exe", _spotifyClassic, windows, NothingRuns));
        Assert.Equal(new MediaShowTarget.None(), MediaPlayers.ShowTarget("MSEdge", null, windows, NothingRuns));
        Assert.Equal(new MediaShowTarget.None(), MediaPlayers.ShowTarget("", null, windows, NothingRuns));
    }

    [Fact]
    public void ADesktopPlayerRunningWithoutAWindowIsNeverStartedAgain()
    {
        var asked = new List<string>();
        bool SpotifyRuns(string exe)
        {
            asked.Add(exe);
            return exe.Equals("Spotify.exe", StringComparison.OrdinalIgnoreCase);
        }
        MediaWindow[] windows = [new("w1", null, "Code.exe")];
        Assert.Equal(new MediaShowTarget.Running(), MediaPlayers.ShowTarget("Spotify.exe", _spotifyClassic, windows, SpotifyRuns));
        Assert.Equal(new MediaShowTarget.Running(), MediaPlayers.ShowTarget("Spotify.exe", null, windows, SpotifyRuns));
        Assert.Contains("Spotify.exe", asked);

        asked.Clear();
        Assert.Equal(new MediaShowTarget.Launch(_spotifyStore.Id), MediaPlayers.ShowTarget(_spotifyStore.Id, _spotifyStore, windows, SpotifyRuns));
        Assert.Empty(asked);
    }

    [Fact]
    public void LaunchPillsShowOnlyOnceThePlayersWereReadAndNoneHasATrack()
    {
        var model = new MediaControllerModel(new FakeLyrics(), new MediaPreferences(new MemoryStore()), new FakeUi().Post);
        Assert.False(model.ShowsLaunchers);
        model.Update([], reading: false, status: null);
        Assert.True(model.ShowsLaunchers);
        var track = NowPlayingTracks.Build([new MediaSessionInfo("Spotify.exe", 0, "Song", "Artist", "Album", MediaPlaybackState.Playing)], _ => "Spotify");
        model.Update(track, reading: false, status: null);
        Assert.False(model.ShowsLaunchers);
    }

    [Fact]
    public void ATestLaunchRecordsEveryStepOutOfFlashAndTakesNone()
    {
        var real = new FakeHandoff();
        var record = new List<string>();
        var gate = new MediaHandoffGate(real, isTestLaunch: true, record.Add);

        Assert.Null(gate.Show(new MediaShowTarget.Window("w1")));
        Assert.Null(gate.Show(new MediaShowTarget.Launch(_mediaPlayer.Id)));
        Assert.Equal(MediaPlayers.HiddenMessage, gate.Show(new MediaShowTarget.Running()));
        Assert.Equal(MediaPlayers.NotFoundMessage, gate.Show(new MediaShowTarget.None()));
        gate.Launch(_spotifyStore.Id);
        gate.OpenSoundSettings();

        Assert.Empty(real.Done);
        Assert.Equal(
            ["media show target=window", "media show target=launch", "media show target=running", "media show target=none", "media launch", "media sound-settings"],
            record);
    }

    [Fact]
    public void OutsideATestLaunchEachStepIsTakenOnce()
    {
        var real = new FakeHandoff();
        var gate = new MediaHandoffGate(real, isTestLaunch: false, _ => { });

        Assert.Null(gate.Show(new MediaShowTarget.Window("w1")));
        Assert.Null(gate.Show(new MediaShowTarget.Launch(_mediaPlayer.Id)));
        Assert.Equal(MediaPlayers.HiddenMessage, gate.Show(new MediaShowTarget.Running()));
        Assert.Equal(MediaPlayers.NotFoundMessage, gate.Show(new MediaShowTarget.None()));
        gate.Launch(_spotifyStore.Id);
        gate.OpenSoundSettings();

        Assert.Equal(["focus w1", $"open {_mediaPlayer.Id}", $"open {_spotifyStore.Id}", "uri ms-settings:sound"], real.Done);
    }

    [Fact]
    public void ARefusedSwitchShowsThePanelAgainWithItsLineAndHidesItIfItNeverComesForward()
    {
        var host = new FakeActionHost { Foreground = false };
        var timers = new FakeTimers();
        ActionExecutor.ReShowFailure(host, timers, "Windows did not switch");
        Assert.Equal(["reshow Windows did not switch"], host.Calls);
        Assert.Equal(ActionExecutor.ReShowLimit, Assert.Single(timers.Live).Delay);
        timers.FireAll();
        Assert.Equal(["reshow Windows did not switch", "hide reshown"], host.Calls);

        var front = new FakeActionHost();
        ActionExecutor.ReShowFailure(front, timers, "Windows did not switch");
        timers.FireAll();
        Assert.Equal(["reshow Windows did not switch"], front.Calls);
    }

    [Fact]
    public void TheActionsPanelIsTheMacsControllerListInItsOrder()
    {
        var list = MediaPanelActions.For(new MediaPanelState(IsPlaying: true, ShowsLyrics: true, IsTrayEnabled: true));
        Assert.Equal(
            ["Pause", "Next Track", "Previous Track", "Hide Synced Lyrics", "Toggle Mute", "Open Player App", "Hide Tray Player", "Refresh Now Playing"],
            list.Select(a => a.Title));
        Assert.Equal(
            [
                new Shortcut(1, Primary: false, Shift: false, Alt: false),
                new Shortcut(6, Primary: false, Shift: false, Alt: false),
                new Shortcut(5, Primary: false, Shift: false, Alt: false),
                new Shortcut('L', Primary: true, Shift: false, Alt: false),
                new Shortcut('M', Primary: true, Shift: false, Alt: false),
                new Shortcut('O', Primary: true, Shift: false, Alt: false),
                new Shortcut('B', Primary: true, Shift: false, Alt: false),
                new Shortcut('R', Primary: true, Shift: false, Alt: false),
            ],
            list.Select(a => a.Shortcut!.Value));
        Assert.Equal(["↵", "→", "←", "Ctrl+L", "Ctrl+M", "Ctrl+O", "Ctrl+B", "Ctrl+R"], list.Select(a => string.Join("+", RowActionText.Keycaps(a.Shortcut))));
        Assert.DoesNotContain(list, a => a.Kind == RowActionKind.ShowTrackInApp);
    }

    [Fact]
    public void ThePanelsTitlesFollowThePlayingStateTheLyricsPaneAndTheTrayPlayer()
    {
        var off = MediaPanelActions.For(new MediaPanelState(IsPlaying: false, ShowsLyrics: false, IsTrayEnabled: false));
        Assert.Equal(MediaPanelActions.PlayTitle, off[0].Title);
        Assert.Equal(MediaPanelActions.ShowLyricsTitle, off[3].Title);
        Assert.Equal(MediaPanelActions.ShowTrayTitle, off[6].Title);
        var on = MediaPanelActions.For(new MediaPanelState(IsPlaying: true, ShowsLyrics: true, IsTrayEnabled: true));
        Assert.Equal(MediaPanelActions.PauseTitle, on[0].Title);
        Assert.Equal(MediaPanelActions.HideLyricsTitle, on[3].Title);
        Assert.Equal(MediaPanelActions.HideTrayTitle, on[6].Title);
    }

    [Fact]
    public void EachEntryRunsTheIntentItsKeyRunsWithThePanelClosed()
    {
        var list = MediaPanelActions.For(new MediaPanelState(IsPlaying: false, ShowsLyrics: false, IsTrayEnabled: false));
        Assert.Equal(
            [
                MediaKeyIntent.TogglePlay, MediaKeyIntent.Next, MediaKeyIntent.Previous, MediaKeyIntent.ToggleLyrics,
                MediaKeyIntent.ToggleMute, MediaKeyIntent.ShowInPlayer, MediaKeyIntent.ToggleTrayPlayer, MediaKeyIntent.Refresh,
            ],
            list.Select(MediaPanelActions.IntentOf));
        MediaKeyName[] keys = [MediaKeyName.Enter, MediaKeyName.Right, MediaKeyName.Left, MediaKeyName.L, MediaKeyName.M, MediaKeyName.O, MediaKeyName.B, MediaKeyName.R];
        for (var i = 0; i < keys.Length; i++)
        {
            var control = list[i].Shortcut!.Value.Primary;
            Assert.Equal(MediaPanelActions.IntentOf(list[i]), MediaControllerModel.IntentOf(keys[i], control, fieldEmpty: true));
        }
        Assert.Equal(MediaKeyIntent.None, MediaPanelActions.IntentOf(new RowAction(RowActionKind.ShowTrackInApp, Pick.Primary, null, "Show in Spotify", "", false)));
    }

    [Fact]
    public void WithThePanelOpenOnlyTheCtrlEntriesAnswerTheirKeys()
    {
        Assert.Equal(MediaKeyIntent.ToggleMute, MediaPanelActions.PanelIntentOf(new Shortcut('M', Primary: true, Shift: false, Alt: false)));
        Assert.Equal(MediaKeyIntent.ToggleTrayPlayer, MediaPanelActions.PanelIntentOf(new Shortcut('B', Primary: true, Shift: false, Alt: false)));
        Assert.Equal(MediaKeyIntent.Refresh, MediaPanelActions.PanelIntentOf(new Shortcut('R', Primary: true, Shift: false, Alt: false)));
        Assert.Equal(MediaKeyIntent.None, MediaPanelActions.PanelIntentOf(new Shortcut(1, Primary: false, Shift: false, Alt: false)));
        Assert.Equal(MediaKeyIntent.None, MediaPanelActions.PanelIntentOf(new Shortcut('M', Primary: true, Shift: true, Alt: false)));
    }

    [Fact]
    public void ALaunchPillBringsARunningDesktopPlayerForwardAndNeverStartsItTwice()
    {
        MediaWindow[] none = [new("w1", null, "Code.exe")];
        Assert.Equal(new MediaShowTarget.Launch(_spotifyStore.Id), MediaPlayers.LaunchTarget(_spotifyStore, [new("w2", null, "Spotify.exe")], _ => true));
        Assert.Equal(new MediaShowTarget.Window("w2"), MediaPlayers.LaunchTarget(_spotifyClassic, [new("w1", null, "Code.exe"), new("w2", null, "Spotify.exe")], NothingRuns));
        Assert.Equal(new MediaShowTarget.Running(), MediaPlayers.LaunchTarget(_spotifyClassic, none, exe => exe == "Spotify.exe"));
        Assert.Equal(new MediaShowTarget.Launch(_spotifyClassic.Id), MediaPlayers.LaunchTarget(_spotifyClassic, none, NothingRuns));
    }
}
