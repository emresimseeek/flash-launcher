using System.Globalization;
using System.Text.Json;
using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>The screen edge the dock sits on.</summary>
public enum DockEdge
{
    /// <summary>Across the bottom, icons in a row.</summary>
    Bottom,

    /// <summary>Down the left side, icons in a column.</summary>
    Left,

    /// <summary>Down the right side, icons in a column.</summary>
    Right,
}

/// <summary>Which monitors show a dock.</summary>
public enum DockMonitorMode
{
    /// <summary>The primary monitor only.</summary>
    Primary,

    /// <summary>Every monitor.</summary>
    All,

    /// <summary>The monitor the pointer was last on.</summary>
    Cursor,
}

/// <summary>When the dock slides away.</summary>
public enum DockAutoHideMode
{
    /// <summary>Always shown (and the only mode that may reserve screen space).</summary>
    AlwaysVisible,

    /// <summary>Hides while a window covers its edge; the pointer at the edge brings it back.</summary>
    Smart,

    /// <summary>Hidden until the pointer touches the edge.</summary>
    Always,
}

/// <summary>How the dock's surface is filled.</summary>
public enum DockGlassMode
{
    /// <summary>Live frosted glass over whatever is behind the dock.</summary>
    Glass,

    /// <summary>An opaque theme colour.</summary>
    Solid,

    /// <summary>Pure black, for OLED screens.</summary>
    TrueBlack,
}

/// <summary>What the dock's Search button opens.</summary>
public enum DockSearchTarget
{
    /// <summary>Flash's launcher.</summary>
    Flash,

    /// <summary>Windows Search.</summary>
    Windows,
}

/// <summary>The set of icon effects the dock plays (hover, launch, restore, attention).</summary>
public enum DockIconAnimation
{
    /// <summary>Short, low hops; nothing on hover.</summary>
    Subtle,

    /// <summary>Livelier motion on every event.</summary>
    Playful,

    /// <summary>No effects.</summary>
    Off,
}

/// <summary>A pinned app: what to open, the key its windows are matched by, and its name.</summary>
/// <param name="Target">A program, a shortcut, or <c>shell:AppsFolder\&lt;app id&gt;</c>.</param>
/// <param name="MatchKey">The app id or program path its windows carry, in lower case.</param>
/// <param name="Label">The name shown on hover.</param>
public sealed record DockPin(string Target, string MatchKey, string Label);

/// <summary>
/// The dock's switches. Off by default, at the bottom of the primary monitor, always visible, magnifying on
/// hover, with the Recycle Bin shown; the native taskbar is never hidden unless asked. Lists compare by content,
/// so a settings file read back equals what was saved.
/// </summary>
public sealed record DockSettings
{
    /// <summary>Everything at its default.</summary>
    public static DockSettings Default { get; } = new();

    /// <summary>Whether the dock shows.</summary>
    public bool Enabled { get; init; }

    /// <summary>The edge it sits on.</summary>
    public DockEdge Edge { get; init; } = DockEdge.Bottom;

    /// <summary>The monitors it shows on.</summary>
    public DockMonitorMode Monitors { get; init; } = DockMonitorMode.All;

    /// <summary>The icon size in DIPs.</summary>
    public double IconSize { get; init; } = FlashTokens.Dock.IconSize;

    /// <summary>The gap between icons in DIPs.</summary>
    public double Spacing { get; init; } = FlashTokens.Dock.IconSpacing;

    /// <summary>Whether icons grow under the pointer.</summary>
    public bool Magnify { get; init; } = true;

    /// <summary>How much the hovered icon grows, as a share of its size.</summary>
    public double Magnification { get; init; } = FlashTokens.Dock.Magnification;

    /// <summary>When the dock slides away.</summary>
    public DockAutoHideMode AutoHide { get; init; } = DockAutoHideMode.AlwaysVisible;

    /// <summary>Whether an always-visible dock reserves its strip, so maximized windows stop above it; on by default,
    /// so the dock never covers the bottom of an app.</summary>
    public bool ReserveSpace { get; init; } = true;

    /// <summary>Whether the Windows taskbar is hidden while the dock shows (restored on every way out); on by default, so
    /// the dock replaces the taskbar instead of stacking above it.</summary>
    public bool HideNativeTaskbar { get; init; } = true;

    /// <summary>Whether resting the pointer at the bottom-right corner peeks the native Windows taskbar while it is hidden.</summary>
    public bool TrayPeek { get; init; }

    /// <summary>Whether the Recycle Bin sits at the end of the dock.</summary>
    public bool ShowRecycleBin { get; init; } = true;

    /// <summary>How the dock's surface is filled.</summary>
    public DockGlassMode Glass { get; init; } = DockGlassMode.Glass;

    /// <summary>How much tint covers the glass, 0..1.</summary>
    public double GlassOpacity { get; init; } = FlashTokens.Dock.GlassTint;

    /// <summary>The pinned apps in dock order.</summary>
    public IReadOnlyList<DockPin> Pins { get; init; } = [];

    /// <summary>The folder stacks in dock order.</summary>
    public IReadOnlyList<string> Stacks { get; init; } = [];

    /// <summary>Whether a Start button leads the dock.</summary>
    public bool ShowStartButton { get; init; }

    /// <summary>Whether a File Explorer button leads the dock.</summary>
    public bool ShowFileExplorerButton { get; init; }

    /// <summary>Whether a Search button leads the dock.</summary>
    public bool ShowSearchButton { get; init; }

    /// <summary>Whether a Task View button leads the dock.</summary>
    public bool ShowTaskViewButton { get; init; }

    /// <summary>Whether a Show Desktop button ends the dock.</summary>
    public bool ShowDesktopButton { get; init; }

    /// <summary>What the Search button opens.</summary>
    public DockSearchTarget SearchOpens { get; init; } = DockSearchTarget.Flash;

    /// <summary>The icon effects.</summary>
    public DockIconAnimation IconAnimation { get; init; } = DockIconAnimation.Subtle;

    /// <summary>Whether minimizing to and restoring from the dock plays the genie effect.</summary>
    public bool GenieMinimize { get; init; }

    /// <summary>The same switches with every number inside its allowed range.</summary>
    public DockSettings Clamped() => this with
    {
        IconSize = Math.Clamp(Finite(IconSize, FlashTokens.Dock.IconSize), FlashTokens.Dock.IconSizeMin, FlashTokens.Dock.IconSizeMax),
        Spacing = Math.Clamp(Finite(Spacing, FlashTokens.Dock.IconSpacing), 0, FlashTokens.Dock.IconSpacingMax),
        Magnification = Math.Clamp(Finite(Magnification, FlashTokens.Dock.Magnification), 0, FlashTokens.Dock.MagnificationMax),
        GlassOpacity = Math.Clamp(Finite(GlassOpacity, FlashTokens.Dock.GlassTint), 0, 1),
    };

    /// <summary>The state only, for the log (counts, never a path or a name).</summary>
    public string LogFields() => string.Create(CultureInfo.InvariantCulture,
        $"dock={Enabled} edge={Edge} monitors={Monitors} auto_hide={AutoHide} reserve={ReserveSpace} hide_taskbar={HideNativeTaskbar} tray_peek={TrayPeek} glass={Glass} buttons={ShowStartButton}/{ShowFileExplorerButton}/{ShowSearchButton}/{ShowTaskViewButton}/{ShowDesktopButton} search={SearchOpens} animation={IconAnimation} genie={GenieMinimize} pins={Pins.Count} stacks={Stacks.Count}");

    /// <inheritdoc />
    public bool Equals(DockSettings? other) =>
        other is not null
        && Enabled == other.Enabled
        && Edge == other.Edge
        && Monitors == other.Monitors
        && IconSize.Equals(other.IconSize)
        && Spacing.Equals(other.Spacing)
        && Magnify == other.Magnify
        && Magnification.Equals(other.Magnification)
        && AutoHide == other.AutoHide
        && ReserveSpace == other.ReserveSpace
        && HideNativeTaskbar == other.HideNativeTaskbar
        && TrayPeek == other.TrayPeek
        && ShowRecycleBin == other.ShowRecycleBin
        && Glass == other.Glass
        && GlassOpacity.Equals(other.GlassOpacity)
        && ShowStartButton == other.ShowStartButton
        && ShowFileExplorerButton == other.ShowFileExplorerButton
        && ShowSearchButton == other.ShowSearchButton
        && ShowTaskViewButton == other.ShowTaskViewButton
        && ShowDesktopButton == other.ShowDesktopButton
        && SearchOpens == other.SearchOpens
        && IconAnimation == other.IconAnimation
        && GenieMinimize == other.GenieMinimize
        && Pins.SequenceEqual(other.Pins)
        && Stacks.SequenceEqual(other.Stacks, StringComparer.Ordinal);

    /// <inheritdoc />
    public override int GetHashCode()
    {
        var hash = new HashCode();
        hash.Add(Enabled);
        hash.Add(Edge);
        hash.Add(Monitors);
        hash.Add(IconSize);
        hash.Add(Spacing);
        hash.Add(Magnify);
        hash.Add(Magnification);
        hash.Add(AutoHide);
        hash.Add(ReserveSpace);
        hash.Add(HideNativeTaskbar);
        hash.Add(TrayPeek);
        hash.Add(ShowRecycleBin);
        hash.Add(Glass);
        hash.Add(GlassOpacity);
        hash.Add(ShowStartButton);
        hash.Add(ShowFileExplorerButton);
        hash.Add(ShowSearchButton);
        hash.Add(ShowTaskViewButton);
        hash.Add(ShowDesktopButton);
        hash.Add(SearchOpens);
        hash.Add(IconAnimation);
        hash.Add(GenieMinimize);
        hash.Add(Pins.Count);
        hash.Add(Stacks.Count);
        return hash.ToHashCode();
    }

    private static double Finite(double value, double fallback) => double.IsFinite(value) ? value : fallback;
}

/// <summary>The dock's part of the desktop shell file, read and written without reflection.</summary>
public static class DockSettingsJson
{
    /// <summary>The dock switches in <paramref name="dock"/>; a missing or mistyped field keeps its default.</summary>
    public static DockSettings Read(JsonElement dock)
    {
        var d = DockSettings.Default;
        if (dock.ValueKind != JsonValueKind.Object)
        {
            return d;
        }
        return new DockSettings
        {
            Enabled = Flag(dock, "enabled", d.Enabled),
            Edge = Choice(dock, "edge", d.Edge),
            Monitors = Choice(dock, "monitors", d.Monitors),
            IconSize = Number(dock, "icon_size", d.IconSize),
            Spacing = Number(dock, "spacing", d.Spacing),
            Magnify = Flag(dock, "magnify", d.Magnify),
            Magnification = Number(dock, "magnification", d.Magnification),
            AutoHide = Choice(dock, "auto_hide", d.AutoHide),
            ReserveSpace = Flag(dock, "reserve", d.ReserveSpace),
            HideNativeTaskbar = Flag(dock, "hide_taskbar", d.HideNativeTaskbar),
            TrayPeek = Flag(dock, "tray_peek", d.TrayPeek),
            ShowRecycleBin = Flag(dock, "recycle_bin", d.ShowRecycleBin),
            Glass = Choice(dock, "glass", d.Glass),
            GlassOpacity = Number(dock, "glass_opacity", d.GlassOpacity),
            Pins = ReadPins(dock),
            Stacks = ReadStacks(dock),
            ShowStartButton = Flag(dock, "start_button", d.ShowStartButton),
            ShowFileExplorerButton = Flag(dock, "file_explorer_button", d.ShowFileExplorerButton),
            ShowSearchButton = Flag(dock, "search_button", d.ShowSearchButton),
            ShowTaskViewButton = Flag(dock, "task_view_button", d.ShowTaskViewButton),
            ShowDesktopButton = Flag(dock, "show_desktop_button", d.ShowDesktopButton),
            SearchOpens = Choice(dock, "search_opens", d.SearchOpens),
            IconAnimation = Choice(dock, "icon_animation", d.IconAnimation),
            GenieMinimize = Flag(dock, "genie", d.GenieMinimize),
        }.Clamped();
    }

    /// <summary>Writes <paramref name="settings"/> as the object named <paramref name="name"/>.</summary>
    public static void Write(Utf8JsonWriter writer, string name, DockSettings settings) => Write(writer, name, settings, null);

    /// <summary>Writes <paramref name="settings"/> as the object named <paramref name="name"/>, with the icon file of
    /// each pin (by its match key) when <paramref name="icons"/> knows it.</summary>
    public static void Write(Utf8JsonWriter writer, string name, DockSettings settings, IReadOnlyDictionary<string, string>? icons)
    {
        ArgumentNullException.ThrowIfNull(writer);
        ArgumentNullException.ThrowIfNull(settings);
        writer.WriteStartObject(name);
        writer.WriteBoolean("enabled", settings.Enabled);
        writer.WriteString("edge", settings.Edge.ToString());
        writer.WriteString("monitors", settings.Monitors.ToString());
        writer.WriteNumber("icon_size", settings.IconSize);
        writer.WriteNumber("spacing", settings.Spacing);
        writer.WriteBoolean("magnify", settings.Magnify);
        writer.WriteNumber("magnification", settings.Magnification);
        writer.WriteString("auto_hide", settings.AutoHide.ToString());
        writer.WriteBoolean("reserve", settings.ReserveSpace);
        writer.WriteBoolean("hide_taskbar", settings.HideNativeTaskbar);
        writer.WriteBoolean("tray_peek", settings.TrayPeek);
        writer.WriteBoolean("recycle_bin", settings.ShowRecycleBin);
        writer.WriteString("glass", settings.Glass.ToString());
        writer.WriteNumber("glass_opacity", settings.GlassOpacity);
        writer.WriteBoolean("start_button", settings.ShowStartButton);
        writer.WriteBoolean("file_explorer_button", settings.ShowFileExplorerButton);
        writer.WriteBoolean("search_button", settings.ShowSearchButton);
        writer.WriteBoolean("task_view_button", settings.ShowTaskViewButton);
        writer.WriteBoolean("show_desktop_button", settings.ShowDesktopButton);
        writer.WriteString("search_opens", settings.SearchOpens.ToString());
        writer.WriteString("icon_animation", settings.IconAnimation.ToString());
        writer.WriteBoolean("genie", settings.GenieMinimize);
        writer.WriteStartArray("pins");
        foreach (var pin in settings.Pins)
        {
            writer.WriteStartObject();
            writer.WriteString("target", pin.Target);
            writer.WriteString("match", pin.MatchKey);
            writer.WriteString("label", pin.Label);
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        writer.WriteStartArray("stacks");
        foreach (var stack in settings.Stacks)
        {
            writer.WriteStringValue(stack);
        }
        writer.WriteEndArray();
        if (icons is { Count: > 0 })
        {
            writer.WriteStartObject("icons");
            foreach (var (key, file) in icons)
            {
                writer.WriteString(key, file);
            }
            writer.WriteEndObject();
        }
        writer.WriteEndObject();
    }

    private static List<DockPin> ReadPins(JsonElement dock)
    {
        var pins = new List<DockPin>();
        if (!dock.TryGetProperty("pins", out var list) || list.ValueKind != JsonValueKind.Array)
        {
            return pins;
        }
        foreach (var item in list.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.Object && Text(item, "target") is { Length: > 0 } target)
            {
                var pin = new DockPin(target, DockKeys.Normalize(Text(item, "match") ?? target), Text(item, "label") ?? "");
                if (!pins.Exists(p => p.MatchKey == pin.MatchKey))
                {
                    pins.Add(pin);
                }
            }
        }
        return pins;
    }

    private static List<string> ReadStacks(JsonElement dock)
    {
        var stacks = new List<string>();
        if (!dock.TryGetProperty("stacks", out var list) || list.ValueKind != JsonValueKind.Array)
        {
            return stacks;
        }
        foreach (var item in list.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { Length: > 0 } path
                && !stacks.Exists(s => string.Equals(s, path, StringComparison.OrdinalIgnoreCase)))
            {
                stacks.Add(path);
            }
        }
        return stacks;
    }

    private static string? Text(JsonElement root, string name) =>
        root.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    private static bool Flag(JsonElement root, string name, bool fallback) =>
        root.TryGetProperty(name, out var value) && value.ValueKind is JsonValueKind.True or JsonValueKind.False
            ? value.GetBoolean()
            : fallback;

    private static double Number(JsonElement root, string name, double fallback) =>
        root.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number && value.TryGetDouble(out var n) ? n : fallback;

    private static T Choice<T>(JsonElement root, string name, T fallback)
        where T : struct, Enum =>
        Text(root, name) is { } text && Enum.TryParse<T>(text, ignoreCase: false, out var value) && Enum.IsDefined(value) ? value : fallback;
}
