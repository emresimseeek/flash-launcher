namespace Flash.Kit.Launcher;

/// <summary>How the panel looks with an empty query (<c>[ui] window_mode</c>).</summary>
public enum WindowMode
{
    /// <summary>The home: Flash's own rows, the pinned and the suggested rows.</summary>
    Expanded,
    /// <summary>The search row only; typing grows the panel.</summary>
    Compact,
}

/// <summary>Reads the setting's value.</summary>
public static class WindowModes
{
    /// <summary>"compact" is compact; anything else, a missing value included, is the default.</summary>
    public static WindowMode Parse(string? value) =>
        string.Equals(value?.Trim().Trim('"'), "compact", StringComparison.OrdinalIgnoreCase) ? WindowMode.Compact : WindowMode.Expanded;
}
