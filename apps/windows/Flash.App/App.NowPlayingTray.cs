using Flash.App.Shell;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.Win32;

namespace Flash.App;

/// <summary>
/// The notification-area player, the Windows form of the Mac's menu bar Now Playing item: an icon beside
/// Flash's own while the switch is on and a player has a track, and a flyout with the cover, the transport
/// and the position. With the switch on, the media sessions are watched while the panel is closed.
/// </summary>
public partial class App
{
    // shellapi.h's NIN_KEYSELECT (Enter or Space on the focused icon); the metadata carries only its parts.
    private const uint NinKeySelect = PInvoke.NIN_SELECT | PInvoke.NINF_KEY;

    private readonly NowPlayingTray _trayPlayer = new();
    private MediaTrayIcon? _mediaTrayIcon;
    private MediaTrayFlyout? _mediaFlyout;
    private DispatcherQueueTimer? _flyoutTick;
    private string? _flyoutArtKey;
    private int _flyoutArtGeneration;

    private void StartNowPlayingTray(DispatcherQueue queue, NowPlayingFeed feed)
    {
        // A test launch leaves the notification area and the session watch as they were.
        if (Program.Switches.IsTestLaunch || _owner is null)
        {
            return;
        }
        _mediaTrayIcon = new MediaTrayIcon(_owner.Handle);
        feed.Updated += () => UpdateTrayPlayer(feed);
        MediaSettings.Changed += () =>
        {
            feed.SetBackground(MediaSettings.IsTrayEnabled);
            UpdateTrayPlayer(feed);
        };
        _flyoutTick = queue.CreateTimer();
        _flyoutTick.Interval = _mediaTickInterval;
        _flyoutTick.Tick += (_, _) =>
        {
            // A flyout closed by losing the foreground or by the icon going away stops its clock here.
            if (_mediaFlyout is not { IsOpen: true } flyout)
            {
                _flyoutTick?.Stop();
                return;
            }
            flyout.Tick(_trayPlayer, DateTimeOffset.UtcNow);
        };
        feed.SetBackground(MediaSettings.IsTrayEnabled);
    }

    private void UpdateTrayPlayer(NowPlayingFeed feed)
    {
        if (_mediaTrayIcon is not { } icon)
        {
            return;
        }
        var changed = _trayPlayer.Update(MediaSettings.IsTrayEnabled, feed.Entries);
        var view = _trayPlayer.View;
        if (!view.IsVisible)
        {
            _mediaFlyout?.Dismiss();
            icon.Hide();
            return;
        }
        if ((changed || !icon.IsShown) && !icon.Show(view.Tip))
        {
            AppLog.Warn("media tray icon not added");
        }
        if (_mediaFlyout is { IsOpen: true } flyout)
        {
            flyout.Show(_trayPlayer, DateTimeOffset.UtcNow);
            ShowFlyoutArt();
        }
    }

    void IOwnerEvents.OnMediaTrayCallback(uint notification, int anchorX, int anchorY)
    {
        if (_nowPlaying is not { } feed || _trayPlayer.Track is null)
        {
            return;
        }
        // A click, Enter on the focused icon, and the context menu all open the flyout: its footer holds
        // what a menu would.
        if (notification is not (PInvoke.NIN_SELECT or NinKeySelect or PInvoke.WM_CONTEXTMENU))
        {
            return;
        }
        // The anchor rides along only with a select and the mouse messages; for the context menu the icon's
        // own rectangle places the flyout, and the cursor when the shell does not give it.
        if (notification == PInvoke.WM_CONTEXTMENU && _mediaTrayIcon is { } icon && !icon.TryGetCentre(out anchorX, out anchorY))
        {
            _ = PInvoke.GetCursorPos(out var cursor);
            (anchorX, anchorY) = (cursor.X, cursor.Y);
        }
        var flyout = _mediaFlyout ??= new MediaTrayFlyout(TrayCommands(feed));
        if (flyout.IsOpen || NowPlayingTray.ClosedByThisClick(flyout.ClosedAt, DateTimeOffset.UtcNow))
        {
            flyout.Dismiss();
            _flyoutTick?.Stop();
            return;
        }
        flyout.Show(_trayPlayer, DateTimeOffset.UtcNow);
        flyout.Open(anchorX, anchorY);
        _flyoutArtKey = null;
        ShowFlyoutArt();
        _flyoutTick?.Start();
    }

    private MediaTrayCommands TrayCommands(NowPlayingFeed feed) => new(
        () => SendTrayCommand(feed, MediaCommand.Toggle),
        () => SendTrayCommand(feed, MediaCommand.Previous),
        () => SendTrayCommand(feed, MediaCommand.Next),
        fraction =>
        {
            if (_trayPlayer.Track?.Record.Token is not { } token)
            {
                return;
            }
            if (!_trayPlayer.Clock.CanSeek)
            {
                return;
            }
            var position = _trayPlayer.Clock.PositionOf(fraction);
            _trayPlayer.Clock.MoveTo(position, DateTimeOffset.UtcNow);
            feed.Seek(token, position, line =>
            {
                TrayRefused(line);
                // Read again so the clock goes back to where the player really is.
                if (line is not null)
                {
                    feed.Refresh();
                }
            });
        },
        () =>
        {
            _mediaFlyout?.Dismiss();
            ((IActionHost)this).ShowScope(SearchScope.NowPlaying, openPanel: true);
        },
        () =>
        {
            _mediaFlyout?.Dismiss();
            MediaSettings.IsTrayEnabled = false;
        });

    private void SendTrayCommand(NowPlayingFeed feed, MediaCommand command)
    {
        if (_trayPlayer.Track?.Record.Token is { } token)
        {
            feed.Perform(token, command, TrayRefused);
        }
    }

    // The panel is closed, so there is no status line to say it on.
    private static void TrayRefused(string? line)
    {
        if (line is not null)
        {
            AppLog.Info("tray player command refused");
        }
    }

    private void ShowFlyoutArt()
    {
        var key = NowPlayingTracks.ArtKey(_trayPlayer.Track);
        if (key == _flyoutArtKey || _mediaFlyout is not { } flyout)
        {
            return;
        }
        _flyoutArtKey = key;
        _ = LoadFlyoutArtAsync(key, _trayPlayer.Track?.Record.Token, flyout.CoverPixelSide);
    }

    private async Task LoadFlyoutArtAsync(string key, string? token, int pixelSide)
    {
        var generation = ++_flyoutArtGeneration;
        var images = await ArtOfAsync(key, token, pixelSide);
        if (generation != _flyoutArtGeneration)
        {
            return;
        }
        if (images is null)
        {
            _flyoutArtKey = null;
        }
        _mediaFlyout?.ShowArt(images?.Art, images?.Backdrop);
    }

    private void RestoreTrayPlayer()
    {
        if (_mediaTrayIcon is { } icon && !icon.Restore())
        {
            AppLog.Warn("media tray icon not added again");
        }
    }

    private void StopTrayPlayer()
    {
        _flyoutTick?.Stop();
        _mediaFlyout?.ForceClose();
        _mediaFlyout = null;
        _mediaTrayIcon?.Dispose();
        _mediaTrayIcon = null;
    }
}
