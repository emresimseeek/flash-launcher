namespace Flash.Kit.DesktopShell;

/// <summary>The dock's switches and its pinned items, edited through the same session so every change is saved
/// and announced once.</summary>
public sealed partial class DesktopShellSession
{
    /// <summary>The status line for the dock switch.</summary>
    public static string DockLine(bool on) => on ? "Flash Dock on" : "Flash Dock off";

    /// <summary>Flips the dock and returns its status line.</summary>
    public string ToggleDock()
    {
        UpdateDock(d => d with { Enabled = !d.Enabled });
        return DockLine(Settings.Dock.Enabled);
    }

    /// <summary>Applies <paramref name="change"/> to the dock switches; the numbers are kept in range. Turning the dock
    /// on also hides the Windows taskbar and reserves the dock's strip (one bar, never over an app); the user can
    /// change either again in Settings.</summary>
    public void UpdateDock(Func<DockSettings, DockSettings> change)
    {
        ArgumentNullException.ThrowIfNull(change);
        Update(s => s with { Dock = TurnedOn(s.Dock, change(s.Dock)).Clamped() });
    }

    /// <summary><paramref name="next"/>, with the Windows taskbar hidden and the strip reserved when it turns the dock
    /// on.</summary>
    public static DockSettings TurnedOn(DockSettings old, DockSettings next)
    {
        ArgumentNullException.ThrowIfNull(old);
        ArgumentNullException.ThrowIfNull(next);
        return !old.Enabled && next.Enabled ? next with { HideNativeTaskbar = true, ReserveSpace = true } : next;
    }

    /// <summary>Turns the dock on or off.</summary>
    public void SetDock(bool on) => UpdateDock(d => d with { Enabled = on });

    /// <summary>Pins <paramref name="pin"/> at <paramref name="index"/> (the end when out of range); an app already
    /// pinned moves there instead of showing twice.</summary>
    public void Pin(DockPin pin, int index = int.MaxValue)
    {
        ArgumentNullException.ThrowIfNull(pin);
        UpdateDock(d => d with { Pins = DockOrder.Insert(d.Pins, pin, index) });
    }

    /// <summary>Unpins the app whose windows carry <paramref name="matchKey"/>.</summary>
    public void Unpin(string matchKey) =>
        UpdateDock(d => d with { Pins = [.. d.Pins.Where(p => p.MatchKey != DockKeys.Normalize(matchKey))] });

    /// <summary>Moves the pinned app at <paramref name="from"/> to <paramref name="to"/>.</summary>
    public void MovePin(int from, int to) => UpdateDock(d => d with { Pins = DockOrder.Move(d.Pins, from, to) });

    /// <summary>Adds a folder stack (once).</summary>
    public void AddStack(string folder)
    {
        if (string.IsNullOrWhiteSpace(folder))
        {
            return;
        }
        UpdateDock(d => d.Stacks.Any(s => string.Equals(s, folder, StringComparison.OrdinalIgnoreCase))
            ? d
            : d with { Stacks = [.. d.Stacks, folder] });
    }

    /// <summary>Removes a folder stack.</summary>
    public void RemoveStack(string folder) =>
        UpdateDock(d => d with { Stacks = [.. d.Stacks.Where(s => !string.Equals(s, folder, StringComparison.OrdinalIgnoreCase))] });
}
