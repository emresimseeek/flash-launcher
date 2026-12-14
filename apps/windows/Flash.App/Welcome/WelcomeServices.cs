using Flash.Kit.DesktopShell;
using Flash.Kit.GameMode;
using Flash.Kit.HotKey;
using Flash.Kit.QuickLook;
using Flash.Kit.Settings;
using Flash.Kit.Welcome;

namespace Flash.App.Welcome;

/// <summary>What the welcome window's pages change: the same services the Settings pages use, so a switch
/// here is the switch there. A missing one hides its card.</summary>
internal sealed class WelcomeServices
{
    /// <summary>The pages and the done flag.</summary>
    public required WelcomeModel Model { get; init; }

    /// <summary>The launcher combo registered now, or null.</summary>
    public Combo? Registered { get; init; }

    /// <summary>The first page's shortcut line: the combo, or why there is none.</summary>
    public required string ShortcutLine { get; init; }

    /// <summary>Open Flash at login.</summary>
    public LoginToggle? Login { get; init; }

    /// <summary>The recorder of the custom hotkey card; it pauses every Flash hotkey while it listens.</summary>
    public ShortcutRecorder? Recorder { get; init; }

    /// <summary>Writes the launcher combo after Settings' checks: the refusal, or null and an overlap warning.</summary>
    public Func<Combo, (string? Error, string? Warning)>? SetHotkey { get; init; }

    /// <summary>Space Quick Look in File Explorer.</summary>
    public SpaceQuickLookSession? QuickLook { get; init; }

    /// <summary>Game Mode Guard.</summary>
    public GameModeGuard? GameMode { get; init; }

    /// <summary>Flash Island, Flash Top Bar and Flash Dock.</summary>
    public DesktopShellSession? Shell { get; init; }

    /// <summary>Shows the launcher, after the window closed.</summary>
    public Action? OpenLauncher { get; init; }
}
