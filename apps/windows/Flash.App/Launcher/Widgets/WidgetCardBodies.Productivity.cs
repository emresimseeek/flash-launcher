using System.Globalization;
using Flash.Design;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher.Widgets;

/// <summary>Focus Timer, Notes &amp; Tasks, Recent Clipboard, Flash AI and plugin cards.</summary>
internal static partial class WidgetCardBodies
{
    private static WidgetCardBody FocusTimer(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var readout = WidgetLook.Hero("");
        var label = WidgetLook.Subtitle("Focus");
        var running = WidgetLook.Row(readout, label);
        running.Spacing = FlashTokens.Space.S;

        var idle = WidgetLook.TitleBlock("Start focus", width == WidgetWidth.Compact ? "" : "Pick a length");
        var presets = WidgetLook.Row();
        var allPresets = card.Actions.Where(a => a.Id == "timer_preset").ToList();
        if (allPresets.Count == 0)
        {
            allPresets = [.. WidgetValues.TimerPresets.Select(t => new WidgetInlineAction { Id = "timer_preset", Label = t.Label, Icon = "timer", Target = t.Value, Style = "chip" })];
        }
        var shownPresets = width switch
        {
            WidgetWidth.Compact => allPresets.Where(a => a.Target == WidgetPayload.Int(card.Payload, "default_preset_secs", 1500).ToString(CultureInfo.InvariantCulture)).Take(1),
            WidgetWidth.Medium => allPresets.Take(3),
            _ => allPresets,
        };
        foreach (var preset in shownPresets)
        {
            presets.Children.Add(WidgetLook.Inline(card, preset, ctx));
        }

        var controls = WidgetLook.Row();
        var toggle = WidgetLook.Inline(card, new WidgetInlineAction { Id = "timer_toggle", Label = "Pause", Icon = "pause", Style = "icon" }, ctx);
        controls.Children.Add(toggle);
        if (width != WidgetWidth.Compact)
        {
            controls.Children.Add(WidgetLook.Inline(card, new WidgetInlineAction { Id = "timer_extend", Label = "+5m", Icon = "plus", Target = "300", Style = "chip" }, ctx));
            controls.Children.Add(WidgetLook.Inline(card, new WidgetInlineAction { Id = "timer_reset", Label = "Reset", Icon = "reset", Style = "icon" }, ctx));
        }

        var left = new Grid();
        left.Children.Add(running);
        left.Children.Add(idle);
        var right = new Grid();
        right.Children.Add(controls);
        right.Children.Add(presets);
        var progress = WidgetLook.Progress(0, card.AccentTone);

        string Live()
        {
            var timer = ctx.Live?.Timer ?? default;
            var active = timer.IsActive;
            running.Visibility = controls.Visibility = progress.Visibility = active ? Visibility.Visible : Visibility.Collapsed;
            idle.Visibility = presets.Visibility = active ? Visibility.Collapsed : Visibility.Visible;
            if (!active)
            {
                return card.StatusKind == "idle" ? "" : card.Badge;
            }
            readout.Text = Clock(timer.ShownMs);
            label.Text = timer.Mode == Flash.Kit.DesktopShell.ShellTimerMode.Break ? "Break" : "Focus";
            progress.Value = timer.TotalMs > 0 ? 1 - (double)timer.ShownMs / timer.TotalMs : 0;
            if (toggle.Content is Border { Child: Viewbox { Child: SymbolIcon icon } })
            {
                icon.Symbol = timer.IsRunning ? Symbol.Pause : Symbol.Play;
            }
            return timer.IsRunning ? "Running" : "Paused";
        }

        return new WidgetCardBody(WidgetLook.Split(left, right), Live, progress);
    }

    /// <summary>A countdown readout: <c>m:ss</c> under an hour, <c>h:mm:ss</c> above.</summary>
    internal static string Clock(long ms)
    {
        var total = Math.Max(0, (ms + 999) / 1000);
        return total >= 3600
            ? string.Create(CultureInfo.InvariantCulture, $"{total / 3600}:{total / 60 % 60:00}:{total % 60:00}")
            : string.Create(CultureInfo.InvariantCulture, $"{total / 60}:{total % 60:00}");
    }

    private static WidgetCardBody NotesTasks(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var p = card.Payload;
        var tasks = card.Actions.Where(a => a.Id == "toggle_task").ToList();
        var mode = WidgetPayload.Str(p, "mode", "auto");
        var showTasks = tasks.Count > 0 && (mode == "tasks" || (mode == "auto" && WidgetPayload.Obj(p, "pinned_note").ValueKind != System.Text.Json.JsonValueKind.Object));
        var right = WidgetLook.Row();
        if (showTasks)
        {
            var count = width switch
            {
                WidgetWidth.Compact => 0,
                WidgetWidth.Medium => 1,
                _ => 3,
            };
            foreach (var task in tasks.Take(count))
            {
                var chip = WidgetLook.Inline(card, task, ctx, labelOverride: $"○  {task.Label}");
                chip.MaxWidth = FlashTokens.Widgets.CardMinWidth;
                right.Children.Add(chip);
            }
        }
        if (width != WidgetWidth.Compact && WidgetLook.ActionOf(card, "quick_add_note") is { } add)
        {
            right.Children.Add(WidgetLook.Inline(card, add, ctx));
        }
        var subtitle = card.Subtitle;
        if (!showTasks && WidgetPayload.Obj(p, "pinned_note") is { ValueKind: System.Text.Json.JsonValueKind.Object } note)
        {
            subtitle = WidgetPayload.Str(note, "excerpt", subtitle);
        }
        return new WidgetCardBody(WidgetLook.Split(WidgetLook.TitleBlock(card.Title, subtitle), right.Children.Count > 0 ? right : null), null);
    }

    private static WidgetCardBody Clipboard(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var p = card.Payload;
        var hasClip = WidgetPayload.Bool(p, "has_clip");
        var colorHex = WidgetPayload.Str(p, "color_hex");
        var host = WidgetPayload.Str(p, "url_host");
        UIElement lead = WidgetLook.GlyphBox(host.Length > 0 ? Symbol.Link : Symbol.Paste, FlashTokens.Widgets.IconGlyphSize, "FlashTextSecondaryBrush");
        if (ColorBar(colorHex) is { } swatch)
        {
            lead = new Border
            {
                Width = FlashTokens.Widgets.IconBoxSize,
                Height = FlashTokens.Widgets.IconBoxSize,
                CornerRadius = new CornerRadius(FlashTokens.Widgets.IconBoxRadius),
                Background = swatch,
                BorderBrush = WidgetLook.BrushOf("FlashStrokeControlBrush"),
                BorderThickness = new Thickness(Flash.Kit.Settings.SettingsLayout.Border),
            };
        }
        var preview = hasClip ? WidgetPayload.Str(p, "preview", card.Title) : card.Title;
        var detail = host.Length > 0 ? host : card.Subtitle;
        var left = WidgetLook.Row(lead, WidgetLook.TitleBlock(preview, detail));
        left.Spacing = FlashTokens.Space.S;
        UIElement? right = null;
        if (hasClip && width != WidgetWidth.Compact && WidgetLook.ActionOf(card, "copy_clip") is { } copy)
        {
            right = WidgetLook.Inline(card, copy, ctx);
        }
        return new WidgetCardBody(WidgetLook.Split(left, right), null);
    }

    private static WidgetCardBody AiSessions(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        UIElement? right = null;
        if (WidgetLook.ActionOf(card, "new_ai_chat") is { } create)
        {
            right = width == WidgetWidth.Compact
                ? WidgetLook.Inline(card, create, ctx, labelOverride: "", iconOverride: "plus")
                : WidgetLook.Inline(card, create, ctx);
        }
        var model = WidgetPayload.Str(card.Payload, "model");
        var subtitle = model.Length > 0 && width == WidgetWidth.Wide ? $"{card.Subtitle}  ·  {model}" : card.Subtitle;
        return new WidgetCardBody(WidgetLook.Split(WidgetLook.TitleBlock(card.Title, subtitle), right), null);
    }

    private static WidgetCardBody Plugin(WidgetCard card, WidgetRenderContext ctx)
    {
        UIElement? right = null;
        if (WidgetLook.WidthOf(card) != WidgetWidth.Compact && card.Actions.FirstOrDefault() is { } open)
        {
            right = WidgetLook.Inline(card, open, ctx);
        }
        return new WidgetCardBody(WidgetLook.Split(WidgetLook.TitleBlock(card.Title, card.Subtitle), right), null);
    }

    /// <summary>A gallery miniature body for a widget that is not on the board yet: its title and description.</summary>
    public static WidgetCardBody Placeholder(string title, string description) =>
        new(WidgetLook.TitleBlock(title, description), null);
}
