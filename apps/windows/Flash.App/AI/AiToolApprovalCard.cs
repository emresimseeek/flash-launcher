using Flash.App.Mcp;
using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.AI;

/// <summary>
/// Inline MCP tool approval cards (Allow Once / Deny Tool) and completed/denied/error tool event pills
/// shared by <see cref="QuickAiWindow"/> and <see cref="AiChatWindow"/>. Uses strictly Flash design tokens.
/// </summary>
internal static class AiToolApprovalCard
{
    /// <summary>Builds one approval card per pending MCP tool call on <paramref name="streamId"/>.</summary>
    public static StackPanel BuildPending(
        ulong streamId,
        IReadOnlyList<AiPendingToolCall> pending,
        Action<ulong, string, bool> decide,
        string automationPrefix)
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
            var allowButton = McpLook.ActionPill(
                $"{automationPrefix}.allow.{call.CallId}",
                Symbol.Accept,
                "Allow Once",
                () => decide(streamId, call.CallId, true),
                primary: true);
            allowButton.IsEnabled = call.AclAllowed;
            var denyButton = McpLook.ActionPill(
                $"{automationPrefix}.deny.{call.CallId}",
                Symbol.Cancel,
                "Deny Tool",
                () => decide(streamId, call.CallId, false));
            actions.Children.Add(allowButton);
            actions.Children.Add(denyButton);
            stack.Children.Add(actions);

            var card = McpLook.Card(stack);
            AutomationProperties.SetAutomationId(card, $"{automationPrefix}.card.{call.CallId}");
            list.Children.Add(card);
        }
        return list;
    }

    /// <summary>Builds compact status pills for completed, denied, or failed MCP tool events in this turn.</summary>
    public static StackPanel BuildEvents(IReadOnlyList<AiToolEvent> events, string automationPrefix)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        for (var i = 0; i < events.Count; i++)
        {
            var ev = events[i];
            var tone = ev.Status switch
            {
                "completed" => McpLook.BadgeTone.Success,
                "denied" => McpLook.BadgeTone.Warning,
                _ => McpLook.BadgeTone.Danger,
            };
            var duration = ev.DurationMs > 0 ? $" · {ev.DurationMs} ms" : "";
            var label = $"{ev.Server}/{ev.Tool} · {ev.Status}{duration}";
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            var badge = McpLook.Badge(label, tone);
            AutomationProperties.SetAutomationId(badge, $"{automationPrefix}.{i}");
            row.Children.Add(badge);
            if (!string.IsNullOrWhiteSpace(ev.Summary))
            {
                row.Children.Add(NotesLook.Line(ev.Summary, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            }
            stack.Children.Add(row);
        }
        return stack;
    }
}
