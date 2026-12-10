using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Strip lifecycle state for the Quick-Tools Tray Organizer.</summary>
public enum TrayOrganizerState
{
    /// <summary>Strip is disabled (0 strip windows, 0 timers, 0 CPU).</summary>
    Disabled,

    /// <summary>Strip is docked as a single compact capsule button (0 auto-rehide timer).</summary>
    Collapsed,

    /// <summary>Strip is expanded to show pinned quick-tool buttons.</summary>
    Expanded,
}

/// <summary>Auto-rehide countdown interval while the tray strip is expanded.</summary>
public enum TrayAutoRehideInterval
{
    /// <summary>Never auto-collapse (0 timers).</summary>
    Off = 0,

    /// <summary>Auto-collapse after 5 seconds.</summary>
    Seconds5 = 5,

    /// <summary>Auto-collapse after 10 seconds.</summary>
    Seconds10 = 10,

    /// <summary>Auto-collapse after 30 seconds.</summary>
    Seconds30 = 30,
}

/// <summary>Screen dock edge for the collapsible quick-tools strip.</summary>
public enum TrayDockEdge
{
    /// <summary>Docked near the top-right corner of the primary display.</summary>
    TopRight,

    /// <summary>Docked near the bottom-right corner above the Windows taskbar.</summary>
    BottomRight,

    /// <summary>Docked centered near the top edge of the primary display.</summary>
    TopCenter,
}

/// <summary>Flash quick tools that can be pinned onto the collapsible tray strip.</summary>
public enum TrayQuickToolKind
{
    /// <summary>Per-App and Per-Device Audio Mixer HUD.</summary>
    AudioMixer,

    /// <summary>External DDC/CI and Per-Display Monitor Brightness HUD.</summary>
    MonitorBrightness,

    /// <summary>Global Microphone Mute Toggle.</summary>
    MicMute,

    /// <summary>Visual Window Switcher / AltTab Card Overlay.</summary>
    VisualSwitcher,

    /// <summary>File Locksmith Restart Manager HUD.</summary>
    FileLocksmith,

    /// <summary>Screen Color Loupe Eyedropper.</summary>
    ColorLoupe,

    /// <summary>Battery Health and Charge Target Alert HUD.</summary>
    BatteryHealth,

    /// <summary>Quick Camera Mirror Pre-Meeting HUD.</summary>
    CameraMirror,

    /// <summary>Mini System Monitor HUD.</summary>
    TrayMonitor,

    /// <summary>Floating Always-on-Top Quick Checklist HUD.</summary>
    QuickChecklist,
}

/// <summary>Actions exposed in the launcher Actions panel for the Tray Organizer.</summary>
public enum TrayOrganizerActionKind
{
    /// <summary>Toggle the Tray Organizer configuration HUD.</summary>
    ToggleHud,

    /// <summary>Enable or disable the floating quick-tools strip.</summary>
    ToggleStripEnabled,

    /// <summary>Expand or collapse the floating quick-tools strip.</summary>
    ToggleExpandCollapse,
}

/// <summary>Sizing constants and tool labels for the Tray Organizer.</summary>
public static class TrayOrganizerMetrics
{
    /// <summary>Organizer HUD window width in DIPs.</summary>
    public const int HudWidth = 460;

    /// <summary>Organizer HUD window height in DIPs.</summary>
    public const int HudHeight = 500;

    /// <summary>Collapsed capsule width in DIPs.</summary>
    public const int StripCollapsedWidth = 96;

    /// <summary>Strip height in DIPs.</summary>
    public const int StripHeight = 44;

    /// <summary>Approximate width per pinned tool chip in DIPs.</summary>
    public const int StripToolChipWidth = 94;

    /// <summary>All supported pinnable tools in canonical display order.</summary>
    public static readonly TrayQuickToolKind[] AllTools =
    [
        TrayQuickToolKind.AudioMixer,
        TrayQuickToolKind.MonitorBrightness,
        TrayQuickToolKind.MicMute,
        TrayQuickToolKind.VisualSwitcher,
        TrayQuickToolKind.FileLocksmith,
        TrayQuickToolKind.ColorLoupe,
        TrayQuickToolKind.BatteryHealth,
        TrayQuickToolKind.CameraMirror,
        TrayQuickToolKind.TrayMonitor,
        TrayQuickToolKind.QuickChecklist,
    ];

    /// <summary>Short UI label for a pinnable quick tool.</summary>
    public static string ToolLabel(TrayQuickToolKind tool) => tool switch
    {
        TrayQuickToolKind.AudioMixer => "Audio Mixer",
        TrayQuickToolKind.MonitorBrightness => "Brightness",
        TrayQuickToolKind.MicMute => "Mic Mute",
        TrayQuickToolKind.VisualSwitcher => "Windows",
        TrayQuickToolKind.FileLocksmith => "Locksmith",
        TrayQuickToolKind.ColorLoupe => "Color Loupe",
        TrayQuickToolKind.BatteryHealth => "Battery",
        TrayQuickToolKind.CameraMirror => "Camera",
        TrayQuickToolKind.TrayMonitor => "Sys Monitor",
        TrayQuickToolKind.QuickChecklist => "Checklist",
        _ => "Tool",
    };
}

/// <summary>Host callbacks for strip window visibility, auto-rehide timer, rendering, and tool dispatch.</summary>
public interface ITrayOrganizerHost
{
    /// <summary>Shows or hides/destroys the docked strip window (false when Disabled).</summary>
    void SetStripVisible(bool visible);

    /// <summary>Starts or cancels the auto-rehide timer (non-null ONLY when Expanded and AutoRehide != Off).</summary>
    void SetAutoRehideTimer(int? seconds);

    /// <summary>Renders updates to the Organizer HUD and/or docked strip window.</summary>
    void RenderAll();

    /// <summary>Launches the corresponding Flash HUD or overlay for <paramref name="tool"/>.</summary>
    void LaunchTool(TrayQuickToolKind tool);
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Tray Organizer.</summary>
public static class TrayOrganizerAction
{
    /// <summary>Icon key for toggling the Tray Organizer HUD.</summary>
    public const string ToggleHudIcon = "tray-organizer-toggle";

    /// <summary>Icon key for enabling/disabling the floating quick-tools strip.</summary>
    public const string EnableStripIcon = "tray-organizer-enable";

    /// <summary>Icon key for expanding/collapsing the strip.</summary>
    public const string ExpandIcon = "tray-organizer-expand";

    /// <summary>Global shortcut to toggle the Tray Organizer HUD (Ctrl+Alt+Shift+O, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('O', Primary: true, Shift: true, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Tray Organizer.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Quick-Tools Tray Organizer & Strip HUD",
            Footer: "Tray Organizer",
            NamesFrontApp: false,
            Icon: ToggleHudIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Tray Strip: Toggle On / Off",
            Footer: "Toggle Strip",
            NamesFrontApp: false,
            Icon: EnableStripIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Tray Strip: Expand / Collapse",
            Footer: "Expand / Collapse",
            NamesFrontApp: false,
            Icon: ExpandIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="TrayOrganizerActionKind"/>.</summary>
    public static TrayOrganizerActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleHudIcon => TrayOrganizerActionKind.ToggleHud,
        EnableStripIcon => TrayOrganizerActionKind.ToggleStripEnabled,
        ExpandIcon => TrayOrganizerActionKind.ToggleExpandCollapse,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Collapsible Quick-Tools Tray Organizer and Auto-Hide Strip HUD.
/// Disabled by default (0 strip windows, 0 timers, 0 CPU); runs auto-rehide timer strictly when
/// enabled + expanded + AutoRehide != Off; logs counts and enum values only.
/// </summary>
public sealed class TrayOrganizerModel
{
    private readonly ITrayOrganizerStore _store;

    /// <summary>Creates a new model backed by <paramref name="store"/>.</summary>
    public TrayOrganizerModel(ITrayOrganizerStore store)
    {
        _store = store;
        Config = _store.Load();
        State = Config.IsEnabled ? TrayOrganizerState.Collapsed : TrayOrganizerState.Disabled;
    }

    /// <summary>Current persisted configuration.</summary>
    public TrayOrganizerConfig Config { get; private set; }

    /// <summary>Whether the Organizer configuration HUD window is visible.</summary>
    public bool IsHudVisible { get; private set; }

    /// <summary>Current strip state (Disabled, Collapsed, or Expanded).</summary>
    public TrayOrganizerState State { get; private set; }

    /// <summary>Whether the floating strip is enabled.</summary>
    public bool IsEnabled => Config.IsEnabled;

    /// <summary>Active auto-rehide countdown interval.</summary>
    public TrayAutoRehideInterval AutoRehide => Config.AutoRehide;

    /// <summary>Active screen dock edge.</summary>
    public TrayDockEdge DockEdge => Config.DockEdge;

    /// <summary>Pinned quick tools displayed when expanded.</summary>
    public IReadOnlyList<TrayQuickToolKind> PinnedTools => Config.PinnedTools;

    /// <summary>Whether the auto-rehide timer should currently be running.</summary>
    public bool ShouldRunAutoRehideTimer =>
        Config.IsEnabled
        && State == TrayOrganizerState.Expanded
        && Config.AutoRehide != TrayAutoRehideInterval.Off;

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Shows the Organizer configuration HUD.</summary>
    public void ShowHud(ITrayOrganizerHost? host = null)
    {
        IsHudVisible = true;
        LastAction = "show_hud";
        host?.RenderAll();
    }

    /// <summary>Hides the Organizer configuration HUD.</summary>
    public void HideHud(ITrayOrganizerHost? host = null)
    {
        IsHudVisible = false;
        LastAction = "hide_hud";
        host?.RenderAll();
    }

    /// <summary>Enables or disables the floating quick-tools strip and syncs strip window + timer.</summary>
    public void SetEnabled(bool enabled, ITrayOrganizerHost? host = null)
    {
        Config = Config with { IsEnabled = enabled };
        _store.Save(Config);
        State = enabled ? TrayOrganizerState.Expanded : TrayOrganizerState.Disabled;
        LastAction = enabled ? "enable" : "disable";
        SyncHost(host);
    }

    /// <summary>Toggles between Expanded and Collapsed states (enables strip first if currently Disabled).</summary>
    public void ToggleExpandCollapse(ITrayOrganizerHost? host = null)
    {
        if (!Config.IsEnabled)
        {
            SetEnabled(true, host);
            return;
        }
        if (State == TrayOrganizerState.Expanded)
        {
            Collapse(host);
        }
        else
        {
            Expand(host);
        }
    }

    /// <summary>Expands the strip to show pinned tools and starts auto-rehide timer if configured.</summary>
    public void Expand(ITrayOrganizerHost? host = null)
    {
        if (!Config.IsEnabled)
        {
            return;
        }
        State = TrayOrganizerState.Expanded;
        LastAction = "expand";
        SyncHost(host);
    }

    /// <summary>Collapses the strip to a single compact capsule and cancels any auto-rehide timer.</summary>
    public void Collapse(ITrayOrganizerHost? host = null)
    {
        if (!Config.IsEnabled)
        {
            return;
        }
        State = TrayOrganizerState.Collapsed;
        LastAction = "collapse";
        SyncHost(host);
    }

    /// <summary>Handles auto-rehide timer expiration by collapsing cleanly.</summary>
    public void OnAutoRehideElapsed(ITrayOrganizerHost? host = null)
    {
        if (!ShouldRunAutoRehideTimer)
        {
            host?.SetAutoRehideTimer(null);
            return;
        }
        State = TrayOrganizerState.Collapsed;
        LastAction = "auto_rehide";
        SyncHost(host);
    }

    /// <summary>Updates the auto-rehide interval and persists it.</summary>
    public void SetAutoRehide(TrayAutoRehideInterval interval, ITrayOrganizerHost? host = null)
    {
        Config = Config with { AutoRehide = interval };
        _store.Save(Config);
        LastAction = "set_auto_rehide";
        SyncHost(host);
    }

    /// <summary>Updates the screen dock edge and persists it.</summary>
    public void SetDockEdge(TrayDockEdge edge, ITrayOrganizerHost? host = null)
    {
        Config = Config with { DockEdge = edge };
        _store.Save(Config);
        LastAction = "set_edge";
        SyncHost(host);
    }

    /// <summary>Pins or unpins a quick tool (keeps at least 1 tool pinned) and persists the list.</summary>
    public bool TogglePinnedTool(TrayQuickToolKind tool, ITrayOrganizerHost? host = null)
    {
        var list = Config.PinnedTools.ToList();
        if (list.Contains(tool))
        {
            if (list.Count <= 1)
            {
                return false;
            }
            list.Remove(tool);
        }
        else
        {
            list.Add(tool);
        }

        Config = Config with { PinnedTools = list };
        _store.Save(Config);
        LastAction = "toggle_pin";
        SyncHost(host);
        return true;
    }

    /// <summary>Dispatches a pinned quick tool via <paramref name="host"/> and resets the auto-rehide timer if active.</summary>
    public void InvokePinnedTool(TrayQuickToolKind tool, ITrayOrganizerHost host)
    {
        LastAction = "launch_tool";
        host.LaunchTool(tool);
        if (ShouldRunAutoRehideTimer)
        {
            host.SetAutoRehideTimer((int)Config.AutoRehide);
        }
    }

    /// <summary>Shuts down the organizer cleanly, closing the strip and cancelling any timer.</summary>
    public void Shutdown(ITrayOrganizerHost? host)
    {
        IsHudVisible = false;
        State = TrayOrganizerState.Disabled;
        LastAction = "shutdown";
        host?.SetAutoRehideTimer(null);
        host?.SetStripVisible(false);
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts and state only).</summary>
    public string FormatSummary() => State switch
    {
        TrayOrganizerState.Expanded => string.Format(CultureInfo.InvariantCulture, "Tray Organizer: Expanded ({0} tools)", PinnedTools.Count),
        TrayOrganizerState.Collapsed => string.Format(CultureInfo.InvariantCulture, "Tray Organizer: Collapsed ({0} tools)", PinnedTools.Count),
        _ => "Tray Organizer: Off",
    };

    /// <summary>Formats a strictly privacy-safe log line (booleans, counts, and enum tokens only).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "tray_organizer enabled={0} collapsed={1} auto_hide={2} pinned={3} edge={4} action={5}",
        IsEnabled,
        State == TrayOrganizerState.Collapsed,
        (int)AutoRehide,
        PinnedTools.Count,
        DockEdge,
        LastAction);

    private void SyncHost(ITrayOrganizerHost? host)
    {
        if (host is null)
        {
            return;
        }
        host.SetStripVisible(Config.IsEnabled);
        host.SetAutoRehideTimer(ShouldRunAutoRehideTimer ? (int)Config.AutoRehide : null);
        host.RenderAll();
    }
}
