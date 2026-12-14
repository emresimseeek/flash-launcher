using System.Text.Json;

namespace Flash.Kit.DesktopShell;

/// <summary>
/// The dock edits the shell helper sends (<c>settings_patch</c>): pin a running app or a dropped file, unpin, put the
/// pins in a new order, add or remove a folder stack. Flash.exe applies them to its own settings, which it then sends
/// back in the next <c>config</c>; a patch it cannot read changes nothing.
/// </summary>
public static class ShellDockPatch
{
    /// <summary>The dock after <paramref name="patchJson"/>, or null when the patch is unusable. A dropped file becomes a
    /// pin through <paramref name="pinForPath"/>.</summary>
    public static DockSettings? Apply(DockSettings dock, string? patchJson, Func<string, DockPin?> pinForPath)
    {
        ArgumentNullException.ThrowIfNull(dock);
        ArgumentNullException.ThrowIfNull(pinForPath);
        if (string.IsNullOrWhiteSpace(patchJson))
        {
            return null;
        }
        try
        {
            using var doc = JsonDocument.Parse(patchJson);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return null;
            }
            return Text(root, "op") switch
            {
                "pin" when Text(root, "target") is { Length: > 0 } target =>
                    dock with { Pins = DockOrder.Insert(dock.Pins, new DockPin(target, DockKeys.Normalize(Text(root, "match") ?? target), Text(root, "label") ?? ""), int.MaxValue) },
                "pin_path" when Text(root, "path") is { Length: > 0 } path && pinForPath(path) is { } pin =>
                    dock with { Pins = DockOrder.Insert(dock.Pins, pin, int.MaxValue) },
                "unpin" when Text(root, "match") is { Length: > 0 } key =>
                    dock with { Pins = [.. dock.Pins.Where(p => p.MatchKey != DockKeys.Normalize(key))] },
                "reorder" when root.TryGetProperty("order", out var order) && order.ValueKind == JsonValueKind.Array =>
                    dock with { Pins = Reorder(dock.Pins, order) },
                "add_stack" when Text(root, "path") is { Length: > 0 } folder =>
                    dock.Stacks.Any(s => string.Equals(s, folder, StringComparison.OrdinalIgnoreCase)) ? dock : dock with { Stacks = [.. dock.Stacks, folder] },
                "remove_stack" when Text(root, "path") is { Length: > 0 } folder =>
                    dock with { Stacks = [.. dock.Stacks.Where(s => !string.Equals(s, folder, StringComparison.OrdinalIgnoreCase))] },
                _ => null,
            };
        }
        catch (JsonException)
        {
            return null;
        }
    }

    // Pins named in the order come first, in that order; any pin it does not name keeps its place after them.
    private static List<DockPin> Reorder(IReadOnlyList<DockPin> pins, JsonElement order)
    {
        var keys = order.EnumerateArray()
            .Where(e => e.ValueKind == JsonValueKind.String)
            .Select(e => DockKeys.Normalize(e.GetString()))
            .ToList();
        var ranked = pins.Select((pin, at) => (pin, rank: keys.IndexOf(pin.MatchKey) is var i and >= 0 ? i : keys.Count + at));
        return [.. ranked.OrderBy(p => p.rank).Select(p => p.pin)];
    }

    private static string? Text(JsonElement root, string name) =>
        root.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;
}
