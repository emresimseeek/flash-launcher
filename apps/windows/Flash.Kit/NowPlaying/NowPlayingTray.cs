using Flash.Core;

namespace Flash.Kit.NowPlaying;

/// <summary>What the notification-area player shows.</summary>
/// <param name="IsVisible">Whether the icon is in the notification area.</param>
/// <param name="Tip">The icon's tooltip: the track, its artist and its player.</param>
/// <param name="Title">The flyout's headline.</param>
/// <param name="Subtitle">The flyout's second line.</param>
/// <param name="IsPlaying">Whether the play button shows pause.</param>
public sealed record TrayPlayerView(bool IsVisible, string Tip, string Title, string Subtitle, bool IsPlaying);

/// <summary>A rectangle on the screen in physical pixels, as the shell and the windowing APIs give it.</summary>
public readonly record struct ScreenRect(int X, int Y, int Width, int Height)
{
    /// <summary>The first column past the right edge.</summary>
    public int Right => X + Width;

    /// <summary>The first row past the bottom edge.</summary>
    public int Bottom => Y + Height;
}

/// <summary>
/// The notification-area player, the Windows form of the Mac's menu bar Now Playing item: an icon that is
/// there only while the switch is on and a track plays or is paused, with the track in its tooltip, and a
/// flyout with the cover, the transport and the scrubber. It follows the first track, as the Mac's does.
/// UI thread.
/// </summary>
public sealed class NowPlayingTray
{
    /// <summary>The longest tooltip the notification area keeps: 128 characters with the closing NUL.</summary>
    public const int MaxTipChars = 127;

    /// <summary>The tooltip and headline with no title or artist.</summary>
    public const string Fallback = "Now Playing";

    /// <summary>The flyout's link to the full surface.</summary>
    public const string ShowControllerLabel = "Open Media Controller";

    /// <summary>The flyout's switch-off.</summary>
    public const string HideLabel = "Hide";

    /// <summary>
    /// How soon after the flyout closed on its own a click on the icon is the click that closed it: the
    /// flyout loses the foreground to the icon's press before the icon reports the click.
    /// </summary>
    public static readonly TimeSpan ReopenGuard = TimeSpan.FromMilliseconds(300);

    private const string Separator = " · ";
    private const char Ellipsis = '…';

    /// <summary>The followed track's clock.</summary>
    public PlaybackClock Clock { get; } = new();

    /// <summary>The followed track, or null.</summary>
    public NowPlayingEntry? Track { get; private set; }

    /// <summary>The view now.</summary>
    public TrayPlayerView View { get; private set; } = new(false, Fallback, Fallback, "", false);

    /// <summary>Follows the first of <paramref name="entries"/> while <paramref name="enabled"/>; returns
    /// whether the view changed.</summary>
    public bool Update(bool enabled, IReadOnlyList<NowPlayingEntry> entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        Track = enabled && entries.Count > 0 ? entries[0] : null;
        var playing = Track?.Record.Flags.HasFlag(TrackFlags.Playing) == true;
        Clock.Anchor(Track?.Session.Timeline, playing);
        var view = Track is { Record: var r }
            ? new TrayPlayerView(true, Tip(r.Title, r.Artist, r.AppName), r.Title.Length > 0 ? r.Title : MediaControllerModel.UnknownTitle, Subtitle(r), playing)
            : new TrayPlayerView(false, Fallback, Fallback, "", false);
        var changed = view != View;
        View = view;
        return changed;
    }

    /// <summary>The time left at <paramref name="now"/> as the flyout shows it (-m:ss), or empty without a length.</summary>
    public string Remaining(DateTimeOffset now) =>
        Clock.HasDuration ? $"-{PlaybackClock.Format(Clock.Duration - Clock.PositionAt(now))}" : "";

    /// <summary>Whether a click at <paramref name="now"/> is the one that closed the flyout at <paramref name="closedAt"/>.</summary>
    public static bool ClosedByThisClick(DateTimeOffset? closedAt, DateTimeOffset now) =>
        closedAt is { } at && now >= at && now - at < ReopenGuard;

    /// <summary>
    /// Where a flyout of <paramref name="size"/> goes for an icon at
    /// <paramref name="anchorX"/>, <paramref name="anchorY"/>: centred over the icon, on the work area's side
    /// facing the taskbar, <paramref name="margin"/> from its edges, and never past them.
    /// </summary>
    public static (int X, int Y) FlyoutAt(int anchorX, int anchorY, ScreenRect area, (int Width, int Height) size, int margin)
    {
        var x = Fit(anchorX - (size.Width / 2), area.X + margin, area.Right - size.Width - margin);
        // An icon in the lower half has its taskbar below the work area: the flyout sits on top of it.
        var below = anchorY >= area.Y + (area.Height / 2);
        var y = below ? Math.Min(anchorY, area.Bottom) - size.Height - margin : Math.Max(anchorY, area.Y) + margin;
        return (x, Fit(y, area.Y + margin, area.Bottom - size.Height - margin));
    }

    /// <summary>The tooltip: the non-empty parts joined, cut with an ellipsis to fit the notification area.</summary>
    public static string Tip(string title, string artist, string appName)
    {
        var parts = new[] { title.Trim(), artist.Trim(), appName.Trim() }.Where(p => p.Length > 0).ToList();
        var tip = parts.Count > 0 ? string.Join(Separator, parts) : Fallback;
        if (tip.Length <= MaxTipChars)
        {
            return tip;
        }
        // Never half a surrogate pair: the shell would draw a broken glyph before the ellipsis.
        var cut = MaxTipChars - 1;
        if (char.IsHighSurrogate(tip[cut - 1]))
        {
            cut--;
        }
        return $"{tip[..cut].TrimEnd()}{Ellipsis}";
    }

    // A flyout wider than the work area starts at its left edge rather than off the screen.
    private static int Fit(int value, int low, int high) => Math.Max(low, Math.Min(high, value));

    private static string Subtitle(TrackRecord r)
    {
        var parts = new[] { r.Artist, r.Album }.Where(p => p.Length > 0).ToList();
        return parts.Count > 0 ? string.Join(Separator, parts) : r.AppName;
    }
}
