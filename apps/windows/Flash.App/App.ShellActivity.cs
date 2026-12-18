using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Flash.Core;
using Flash.Kit.Calendar;
using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// What the shell helper's island and top bar show, streamed as <c>activity</c>: dictation (with its live level,
/// coalesced), the floating timer, the followed track with its cover written to a file the helper decodes, and the
/// next calendar event (read at most once a minute). Titles travel to the helper to be shown; none is logged.
/// </summary>
public partial class App
{
    private const string ShellArtFolder = "shell-art";
    private static readonly TimeSpan _shellLevelGap = TimeSpan.FromMilliseconds(50);
    private static readonly TimeSpan _shellCalendarGap = TimeSpan.FromMinutes(1);
    private string? _shellArtFile;
    private string? _shellArtFileKey;
    private int _shellArtWriteGeneration;
    private string? _shellArtPending;
    private DateTimeOffset _shellLevelSent;
    private DateTimeOffset _shellCalendarRead;
    private ShellCalendarEvent? _shellCalendar;
    private int _shellTopPx;

    // Part of SyncDesktopShell while the helper runs: the whole snapshot (the host drops one that did not change).
    private void SendShellActivity()
    {
        if (_shellHost is not { } host)
        {
            return;
        }
        var art = _shellMedia.HasTrack && _shellArtFileKey == _shellMedia.ArtKey ? _shellArtFile : null;
        host.SendActivity(ShellActivityJson.Full(_shellDictation, 0, _shellTimer, _shellMedia, art, ShellNextEvent(), _shellWeather, _shellSparks), full: true);
        // One read per cover: snapshots keep coming while it is read and must not restart it.
        if (_shellMedia.HasTrack && _shellArtFileKey != _shellMedia.ArtKey && _shellArtPending != _shellMedia.ArtKey)
        {
            _ = WriteShellArtAsync(_shellMedia.ArtKey, _shellMedia.Token);
        }
    }

    // The live level arrives many times a second; the helper hears it at most every 50 ms.
    private void SendShellLevel(double level)
    {
        if (_shellHost is not { } host || _shellDictation == ShellDictationPhase.Idle)
        {
            return;
        }
        var now = DateTimeOffset.UtcNow;
        if (now - _shellLevelSent < _shellLevelGap)
        {
            return;
        }
        _shellLevelSent = now;
        host.SendActivity(ShellActivityJson.Level(_shellDictation, level), full: false);
    }

    private async Task WriteShellArtAsync(string key, string? token)
    {
        if (token is null || _nowPlaying is not { } feed)
        {
            return;
        }
        var generation = ++_shellArtWriteGeneration;
        _shellArtPending = key;
        var bytes = await feed.ReadArtAsync(token);
        if (generation != _shellArtWriteGeneration)
        {
            return;
        }
        _shellArtPending = null;
        if (bytes is not { Length: > 0 })
        {
            // No cover: remember the track so it is not asked again; the island draws its own tile.
            _shellArtFileKey = key;
            _shellArtFile = null;
            SendShellActivity();
            return;
        }
        var folder = Path.Combine(_paths.Data, ShellArtFolder);
        var name = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(key)))[..16].ToLowerInvariant();
        var path = Path.Combine(folder, string.Create(CultureInfo.InvariantCulture, $"{name}.img"));
        try
        {
            _ = Directory.CreateDirectory(folder);
            await File.WriteAllBytesAsync(path, bytes);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"shell art not written type={e.GetType().Name}");
            return;
        }
        if (generation != _shellArtWriteGeneration)
        {
            return;
        }
        var old = _shellArtFile;
        _shellArtFile = path;
        _shellArtFileKey = key;
        if (old is not null && old != path)
        {
            try
            {
                File.Delete(old);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                AppLog.Info($"old shell art kept type={e.GetType().Name}");
            }
        }
        SendShellActivity();
    }

    // The soonest timed event within 12 hours, for the bar's calendar chip; only while that chip shows.
    private ShellCalendarEvent? ShellNextEvent()
    {
        if (_desktopShell?.Settings is not { TopBarEnabled: true, ShowCalendarChip: true } || _core is null)
        {
            return null;
        }
        var now = DateTimeOffset.UtcNow;
        if (now - _shellCalendarRead < _shellCalendarGap)
        {
            return _shellCalendar;
        }
        _shellCalendarRead = now;
        _shellCalendar = null;
        if (ReadSetting(CalendarUpNext.EnabledSetting) is not { } enabled || Toml.Bool(enabled) != true)
        {
            return null;
        }
        try
        {
            if (CalendarUpNext.Select(_core.CalendarEvents(), now.ToUnixTimeSeconds(), 12 * 3600) is { } ev)
            {
                _shellCalendar = new ShellCalendarEvent(ev.DisplayTitle(), ev.StartSeconds * 1000, ev.EndSeconds * 1000);
            }
        }
        catch (FlashException e)
        {
            AppLog.Info($"shell calendar not read kind={e.Kind}");
        }
        return _shellCalendar;
    }
}
