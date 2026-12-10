using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Welcome;

/// <summary>
/// The welcome window: shown once after the first app scan, never at a sign-in start, in timing mode only
/// when the run asks for it, and never again once Done, Skip or Open Settings stored the flag in the
/// data-folder store (a cleared cache does not bring it back).
/// </summary>
public sealed class WelcomeModel(IKeyValueStore state)
{
    /// <summary>The flag's key.</summary>
    public const string DoneKey = "welcomeDone";

    /// <summary>The privacy row.</summary>
    public const string PrivacyText = "Flash remembers what you copy and expands your snippets as you type. Copies that password managers mark as private are never kept, and Flash never stores what you type.";

    /// <summary>Whether the window shows at this start.</summary>
    /// <param name="state">The data-folder store.</param>
    /// <param name="storeWritable">False when that store fell back to memory: a flag that cannot be kept
    /// would show the window at every start.</param>
    /// <param name="timingMode">A test run.</param>
    /// <param name="welcomeSwitch">The run's --welcome show.</param>
    /// <param name="startupActivation">A start at sign-in.</param>
    public static bool ShouldShow(IKeyValueStore state, bool storeWritable, bool timingMode, bool welcomeSwitch, bool startupActivation)
    {
        if (startupActivation || (timingMode && !welcomeSwitch) || state.Get(DoneKey) is not null)
        {
            return false;
        }
        if (!storeWritable)
        {
            AppLog.Info("welcome not shown: its flag could not be kept");
            return false;
        }
        return true;
    }

    /// <summary>The first line: the registered combo, or the conflict text when none is registered.</summary>
    public static string ShortcutLine(Combo? registered, string? conflict) =>
        registered is not null ? $"Press {registered.Display} to open Flash from anywhere." : conflict ?? "Flash has no shortcut yet. Choose one in Settings.";

    /// <summary>Done, Skip or Open Settings: the window never comes back on its own.</summary>
    public void Finish() => state.Set(DoneKey, "1");
}
