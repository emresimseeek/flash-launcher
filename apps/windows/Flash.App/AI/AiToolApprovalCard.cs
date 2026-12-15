using Flash.App.Mcp;
using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.AI;

/// <summary>
/// Inline MCP tool approval cards (Allow Once, Allow Read-Only for This Chat on a read-only tool, Deny) and the
/// collapsible tool-call pills of a turn, kept with the message, each opening a drawer with its server, tool,
/// status, time and summary. Shared by Quick AI, inline Quick AI and AI Chat; strictly Flash design tokens. A
/// mutating tool is never offered the chat-wide allowance: it always needs its own approval.
/// </summary>
internal static class AiToolApprovalCard
{
    /// <summary>Builds one approval card per pending MCP tool call on <paramref name="streamId"/>;
    /// <paramref name="allowChatWide"/> offers Allow Read-Only for This Chat (a chat surface only).</summary>
    public static StackPanel BuildPending(
        ulong streamId,
        IReadOnlyList<AiPendingToolCall> pending,
        Action<ulong, string, AiToolDecision> decide,
        string automationPrefix,
        bool allowChatWide = false)
    {
        var list = new StackPanel { Spacing = FlashTokens.Space.S };
        foreach (var call in pending)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };

            var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            header.Children.Add(NotesLook.Glyph(Symbol.Permissions, FlashTokens.Font.Size.Keycap, "FlashAccentTextBrush"));
            header.Children.Add(NotesLook.Line($"{call.Server} / {call.Tool}", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            header.Children.Add(McpLook.Badge(call.IsMutating ? "Mutating Write" : "Read-Only", call.IsMutating ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Neutral));
            if (!call.AclAllowed)
            {
                header.Children.Add(McpLook.Badge("Blocked by ACL", McpLook.BadgeTone.Danger));
            }
            stack.Children.Add(header);

            stack.Children.Add(McpLook.Wrapped(
                call.IsMutating
                    ? "This MCP tool can modify local or remote data. Review arguments before allowing once."
                    : "Review the MCP tool arguments before allowing this single call.",
                "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));

            if (!string.IsNullOrWhiteSpace(call.ArgumentsPreview))
            {
                stack.Children.Add(McpLook.MonoBox(call.ArgumentsPreview));
            }

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            var allowButton = McpLook.ActionPill($"{automationPrefix}.allow.{call.CallId}", Symbol.Accept, "Allow Once",
                () => decide(streamId, call.CallId, AiToolDecision.Allow), primary: true);
            allowButton.IsEnabled = call.AclAllowed;
            actions.Children.Add(allowButton);
            if (allowChatWide && !call.IsMutating)
            {
                var session = McpLook.ActionPill($"{automationPrefix}.allow-readonly.{call.CallId}", Symbol.Bullets,
                    "Allow Read-Only for This Chat", () => decide(streamId, call.CallId, AiToolDecision.AllowReadOnlySession));
                session.IsEnabled = call.AclAllowed;
                actions.Children.Add(session);
            }
            actions.Children.Add(McpLook.ActionPill($"{automationPrefix}.deny.{call.CallId}", Symbol.Cancel, "Deny Tool",
                () => decide(streamId, call.CallId, AiToolDecision.Deny)));
            stack.Children.Add(actions);

            var card = McpLook.Card(stack);
            AutomationProperties.SetAutomationId(card, $"{automationPrefix}.card.{call.CallId}");
            list.Children.Add(card);
        }
        return list;
    }

    /// <summary>The tool calls of a turn as collapsible pills; a pill opens a drawer with its details.</summary>
    public static StackPanel BuildEvents(IReadOnlyList<AiToolEvent> events, string automationPrefix)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        for (var i = 0; i < events.Count; i++)
        {
            stack.Children.Add(EventPill(events[i], $"{automationPrefix}.{i}"));
        }
        return stack;
    }

    private static StackPanel EventPill(AiToolEvent ev, string automationId)
    {
        var (symbol, ink) = ev.Status switch
        {
            "completed" => (Symbol.Accept, "FlashAccentPaletteGreenTextBrush"),
            "denied" => (Symbol.Cancel, "FlashAccentPaletteOrangeTextBrush"),
            _ => (Symbol.Important, "FlashAccentPaletteRedTextBrush"),
        };
        var duration = ev.DurationMs > 0 ? $" · {ev.DurationMs} ms" : "";
        var drawer = new Border
        {
            Visibility = Visibility.Collapsed,
            Margin = new Thickness(FlashTokens.Space.L, 0, 0, 0),
            Child = McpLook.MonoBox(string.Join('\n',
                $"server: {ev.Server}",
                $"tool: {ev.Tool}",
                $"status: {ev.Status}{duration}",
                string.IsNullOrWhiteSpace(ev.Summary) ? "summary: (none)" : $"summary: {ev.Summary}")),
        };
        var face = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        face.Children.Add(NotesLook.Glyph(symbol, FlashTokens.Font.Size.Keycap, ink));
        face.Children.Add(NotesLook.Line($"{ev.Server}/{ev.Tool}", "SettingsBody", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush"));
        face.Children.Add(NotesLook.Line($"{ev.Status}{duration}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        var chevron = NotesLook.Glyph(Symbol.Add, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        face.Children.Add(chevron);
        var pill = NotesLook.Pill(automationId, $"Tool call {ev.Server}/{ev.Tool}, {ev.Status}", () => { });
        pill.CornerRadius = new CornerRadius(FlashTokens.Ai.ToolPillRadius);
        pill.HorizontalAlignment = HorizontalAlignment.Left;
        pill.Content = face;
        NotesLook.Paint(pill, isActive: false, "FlashFillControlBrush");
        pill.Click += (_, _) =>
        {
            var open = drawer.Visibility != Visibility.Visible;
            drawer.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
            face.Children[^1] = NotesLook.Glyph(open ? Symbol.Remove : Symbol.Add, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
            NotesLook.Paint(pill, open, "FlashFillControlBrush");
        };
        var row = new StackPanel { Spacing = FlashTokens.Space.Xs };
        row.Children.Add(pill);
        row.Children.Add(drawer);
        return row;
    }
}
