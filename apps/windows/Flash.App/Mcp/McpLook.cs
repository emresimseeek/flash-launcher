using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Mcp;

/// <summary>
/// Shared token-driven UI building blocks for Flash MCP Hub and AI tool approval surfaces.
/// Every brush, spacing, radius, and typography metric comes strictly from <see cref="FlashTokens"/>
/// and <see cref="Application.Current"/> resources.
/// </summary>
internal static class McpLook
{
    /// <summary>Tone of a compact status badge.</summary>
    public enum BadgeTone
    {
        Neutral,
        Accent,
        Success,
        Warning,
        Danger,
    }

    /// <summary>A rounded status pill using the Flash badge token brushes.</summary>
    public static Border Badge(string text, BadgeTone tone)
    {
        var (bgKey, fgKey) = tone switch
        {
            BadgeTone.Accent => ("FlashBadgeAccentBgBrush", "FlashBadgeAccentFgBrush"),
            BadgeTone.Success => ("FlashBadgeSuccessBgBrush", "FlashBadgeSuccessFgBrush"),
            BadgeTone.Warning => ("FlashBadgeWarningBgBrush", "FlashBadgeWarningFgBrush"),
            BadgeTone.Danger => ("FlashBadgeDangerBgBrush", "FlashBadgeDangerFgBrush"),
            _ => ("FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush"),
        };
        return new Border
        {
            Background = NotesLook.Brush(bgKey),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            VerticalAlignment = VerticalAlignment.Center,
            Child = NotesLook.Line(text, "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, fgKey),
        };
    }

    /// <summary>A bordered card surface on <c>FlashBgCardBrush</c> using MCP card radius.</summary>
    public static Border Card(UIElement child) => new()
    {
        Background = NotesLook.Brush("FlashBgCardBrush"),
        BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        CornerRadius = new CornerRadius(FlashTokens.Mcp.CardRadius),
        Padding = new Thickness(FlashTokens.Space.M),
        Child = child,
    };

    /// <summary>A small circular status indicator dot.</summary>
    public static Ellipse StatusDot(BadgeTone tone)
    {
        var brushKey = tone switch
        {
            BadgeTone.Success => "FlashStatusSuccessBrush",
            BadgeTone.Warning => "FlashStatusWarningBrush",
            BadgeTone.Danger => "FlashStatusDangerBrush",
            BadgeTone.Accent => "FlashAccentFillBrush",
            _ => "FlashTextTertiaryBrush",
        };
        return new Ellipse
        {
            Width = FlashTokens.Mcp.StatusDotSize,
            Height = FlashTokens.Mcp.StatusDotSize,
            Fill = NotesLook.Brush(brushKey),
            VerticalAlignment = VerticalAlignment.Center,
        };
    }

    /// <summary>A callout banner tinted with a semantic badge background.</summary>
    public static Border Callout(UIElement child, BadgeTone tone)
    {
        var (bgKey, strokeKey) = tone switch
        {
            BadgeTone.Warning => ("FlashBadgeWarningBgBrush", "FlashStatusWarningBrush"),
            BadgeTone.Danger => ("FlashBadgeDangerBgBrush", "FlashStatusDangerBrush"),
            BadgeTone.Success => ("FlashBadgeSuccessBgBrush", "FlashStatusSuccessBrush"),
            _ => ("FlashBadgeAccentBgBrush", "FlashAccentFillBrush"),
        };
        return new Border
        {
            Background = NotesLook.Brush(bgKey),
            BorderBrush = NotesLook.Brush(strokeKey),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Mcp.CardRadius),
            Padding = new Thickness(FlashTokens.Space.M),
            Child = child,
        };
    }

    /// <summary>A wrapping, selectable text block at a token font size and brush.</summary>
    public static TextBlock Wrapped(string text, string style, double size, string brush = "FlashTextPrimaryBrush")
    {
        var block = NotesLook.Line(text, style, size, brush);
        block.TextWrapping = TextWrapping.Wrap;
        block.TextTrimming = TextTrimming.None;
        block.IsTextSelectionEnabled = true;
        block.VerticalAlignment = VerticalAlignment.Top;
        return block;
    }

    /// <summary>A monospace redacted preview box (used for tool arguments, traffic JSON, or endpoints).</summary>
    public static Border MonoBox(string text)
    {
        var code = Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
        code.FontFamily = NotesLook.Mono;
        return new Border
        {
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.S),
            Child = code,
        };
    }

    /// <summary>A pill action button with a WinUI <see cref="Symbol"/> icon and title.</summary>
    public static Button ActionPill(string automationId, Symbol symbol, string title, Action click, bool primary = false)
    {
        var button = NotesLook.Pill(automationId, title, click);
        if (primary)
        {
            button.Style = SettingsUi.StyleOf("SettingsPrimaryButton");
            button.Content = NotesLook.Face(symbol, title, "FlashAccentOnFillBrush");
            button.Background = NotesLook.Brush("FlashAccentFillBrush");
            button.BorderBrush = NotesLook.Brush("FlashAccentFillBrush");
        }
        else
        {
            button.Content = NotesLook.Face(symbol, title, "FlashTextSecondaryBrush");
            NotesLook.Paint(button, isActive: false, "FlashFillControlBrush");
        }
        return button;
    }

    /// <summary>A labelled single-line input field.</summary>
    public static StackPanel LabeledField(string label, TextBox box)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(NotesLook.Line(label, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        stack.Children.Add(box);
        return stack;
    }

    /// <summary>A multiline token-styled text field.</summary>
    public static TextBox MultilineField(string automationId, string text, string placeholder)
    {
        var box = new TextBox
        {
            Style = SettingsUi.StyleOf("SettingsTextBox"),
            Text = text,
            PlaceholderText = placeholder,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = FlashTokens.Notes.QuickAddHeight,
            Padding = new Thickness(SettingsLayout.FieldPadding),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetAutomationId(box, automationId);
        AutomationProperties.SetName(box, placeholder);
        return box;
    }
}
