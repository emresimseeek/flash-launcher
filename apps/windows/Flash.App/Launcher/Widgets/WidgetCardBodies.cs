using System.Globalization;
using Flash.Design;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher.Widgets;

/// <summary>
/// The bodies of the widget cards, one renderer per kind. A renderer reads the core's payload, picks how
/// many controls fit the card's width, and returns a refresh function for the parts that change between
/// snapshots (timer readout, media state, system sample) so the tree itself is not rebuilt every second.
/// </summary>
internal static partial class WidgetCardBodies
{
    /// <summary>The body of <paramref name="card"/>.</summary>
    public static WidgetCardBody Build(WidgetCard card, WidgetRenderContext ctx) => card.Kind switch
    {
        "now_playing" => NowPlaying(card, ctx),
        "next_event" => NextEvent(card, ctx),
        "weather" => Weather(card, ctx),
        "system_monitor" => SystemMonitor(card, ctx),
        "focus_timer" => FocusTimer(card, ctx),
        "world_clock" => WorldClock(card, ctx),
        "pinned_notes" => NotesTasks(card, ctx),
        "clipboard_quick" => Clipboard(card, ctx),
        "ai_sessions" => AiSessions(card, ctx),
        _ => Plugin(card, ctx),
    };

    private static WidgetCardBody NowPlaying(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var title = WidgetLook.Title(card.Title);
        var artist = WidgetLook.Subtitle(card.Subtitle);
        var art = new Border
        {
            Width = FlashTokens.Widgets.ArtworkCompactSize,
            Height = FlashTokens.Widgets.ArtworkCompactSize,
            CornerRadius = new CornerRadius(FlashTokens.Widgets.ArtworkRadius),
            Background = WidgetLook.BrushOf("FlashFillControlBrush"),
            Visibility = Visibility.Collapsed,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        texts.Children.Add(title);
        texts.Children.Add(artist);
        var left = new Grid { ColumnSpacing = FlashTokens.Space.S };
        left.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        left.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        left.Children.Add(art);
        Grid.SetColumn(texts, 1);
        left.Children.Add(texts);

        var token = WidgetPayload.Str(card.Payload, "token", card.ActionTarget);
        var controls = WidgetLook.Row();
        var toggle = Media(card, ctx, "media_toggle", "Play or pause", "play", token);
        if (width != WidgetWidth.Compact)
        {
            controls.Children.Add(Media(card, ctx, "media_prev", "Previous", "backward", token));
        }
        controls.Children.Add(toggle);
        if (width != WidgetWidth.Compact)
        {
            controls.Children.Add(Media(card, ctx, "media_next", "Next", "forward", token));
        }
        var progress = WidgetLook.Progress(0, card.AccentTone);
        progress.Visibility = Visibility.Collapsed;
        var artToken = "";

        string Live()
        {
            var media = ctx.Live?.Media;
            var playing = media?.IsPlaying ?? WidgetPayload.Bool(card.Payload, "playing");
            if (media is not null)
            {
                title.Text = media.Title;
                artist.Text = media.Artist.Length > 0 ? media.Artist : media.AppName;
                progress.Value = Math.Max(media.Progress01, 0);
                progress.Visibility = media.Progress01 >= 0 ? Visibility.Visible : Visibility.Collapsed;
                if (artToken != media.Token && ctx.Artwork(media.Token) is { } image)
                {
                    artToken = media.Token;
                    art.Background = new ImageBrush { ImageSource = image, Stretch = Stretch.UniformToFill };
                    art.Visibility = Visibility.Visible;
                }
            }
            controls.Visibility = media is not null || token.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (toggle.Content is Border { Child: Viewbox { Child: SymbolIcon icon } })
            {
                icon.Symbol = playing ? Symbol.Pause : Symbol.Play;
            }
            return media is null && token.Length == 0 ? card.Badge : playing ? "Playing" : "Paused";
        }

        return new WidgetCardBody(WidgetLook.Split(left, controls), Live, progress);
    }

    private static Button Media(WidgetCard card, WidgetRenderContext ctx, string id, string label, string icon, string token) =>
        WidgetLook.Inline(card, WidgetLook.ActionOf(card, id) ?? new WidgetInlineAction { Id = id, Label = label, Icon = icon, Target = token, Style = "icon" }, ctx, labelOverride: "", iconOverride: icon);

    private static WidgetCardBody NextEvent(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var p = card.Payload;
        var bar = new Border
        {
            Width = FlashTokens.Widgets.ProgressBarHeight,
            CornerRadius = new CornerRadius(FlashTokens.Widgets.ProgressBarHeight),
            Background = ColorBar(WidgetPayload.Str(p, "color_hex")) ?? WidgetLook.ToneBrush(card.AccentTone),
            VerticalAlignment = VerticalAlignment.Stretch,
        };
        var second = WidgetPayload.Obj(p, "next_event");
        var detail = card.Subtitle;
        if (width == WidgetWidth.Wide && second.ValueKind == System.Text.Json.JsonValueKind.Object)
        {
            detail = $"{detail}  ·  Then {WidgetPayload.Str(second, "title")} at {ClockOf(WidgetPayload.Int(second, "start_s"))}";
        }
        var left = new Grid { ColumnSpacing = FlashTokens.Space.S };
        left.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        left.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        left.Children.Add(bar);
        var texts = WidgetLook.TitleBlock(card.Title, detail);
        Grid.SetColumn(texts, 1);
        left.Children.Add(texts);

        var controls = WidgetLook.Row();
        var join = WidgetLook.ActionOf(card, "join_meeting");
        if (join is not null)
        {
            controls.Children.Add(WidgetLook.Inline(card, join, ctx));
        }
        else if (width != WidgetWidth.Compact && (WidgetLook.ActionOf(card, "new_calendar_event") ?? WidgetLook.ActionOf(card, "open_calendar")) is { } open)
        {
            controls.Children.Add(WidgetLook.Inline(card, open, ctx));
        }
        var start = WidgetPayload.IntOrNull(p, "start_s");

        string Live()
        {
            if (start is not { } s)
            {
                return card.Badge;
            }
            var delta = s - DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            return Countdown(delta);
        }

        return new WidgetCardBody(WidgetLook.Split(left, controls.Children.Count > 0 ? controls : null), Live);
    }

    /// <summary>A meeting countdown: "Now", "In 12m", "In 1h 05m".</summary>
    internal static string Countdown(long deltaSeconds)
    {
        if (deltaSeconds <= 0)
        {
            return "Now";
        }
        var minutes = (deltaSeconds + 59) / 60;
        return minutes < 60
            ? string.Create(CultureInfo.InvariantCulture, $"In {minutes}m")
            : string.Create(CultureInfo.InvariantCulture, $"In {minutes / 60}h {minutes % 60:00}m");
    }

    private static string ClockOf(long unixSeconds) =>
        DateTimeOffset.FromUnixTimeSeconds(unixSeconds).ToLocalTime().ToString("HH:mm", CultureInfo.InvariantCulture);

    private static Brush? ColorBar(string hex)
    {
        var digits = hex.TrimStart('#');
        return digits.Length == 6 && uint.TryParse(digits, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var rgb)
            ? Flash.App.Look.TokenColor.Brush(rgb)
            : null;
    }
}
