using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Welcome;

/// <summary>The four pages of the welcome window, in order.</summary>
public enum WelcomeStep
{
    /// <summary>The app icon, the title and what Flash is.</summary>
    Welcome,

    /// <summary>The launcher shortcut.</summary>
    Hotkey,

    /// <summary>The optional Windows switches: login, Space Quick Look, Game Mode Guard, the desktop shell.</summary>
    Setup,

    /// <summary>The chosen shortcut as keycaps, and the way into the launcher.</summary>
    Ready,
}

/// <summary>The three hotkey cards.</summary>
public enum HotkeyChoice
{
    /// <summary>Alt+Space, the default.</summary>
    AltSpace,

    /// <summary>Ctrl+Space.</summary>
    CtrlSpace,

    /// <summary>Any other combo, taken by the recorder.</summary>
    Custom,
}

/// <summary>
/// The welcome window: shown once after the first app scan, never at a sign-in start, in timing mode only
/// when the run asks for it, and never again once a way out (Skip, close, or the last page's button) stored
/// the flag in the data-folder store (a cleared cache does not bring it back). It walks four pages; the
/// state of each page's switches lives with the services they control, not here.
/// </summary>
public sealed class WelcomeModel(IKeyValueStore state)
{
    /// <summary>The flag's key.</summary>
    public const string DoneKey = "welcomeDone";

    /// <summary>The window title and the first page's heading.</summary>
    public const string Title = "Welcome to Flash";

    /// <summary>The first page's line under the title.</summary>
    public const string Tagline = "Launch apps, search files, and act faster, without leaving your keyboard. Everything stays on this PC.";

    /// <summary>The three pills on the first page.</summary>
    public static readonly IReadOnlyList<string> Highlights = ["Instant Search", "Local AI & MCP", "Zero Telemetry"];

    /// <summary>The hotkey page's heading and line.</summary>
    public const string HotkeyTitle = "Choose your hotkey";

    /// <summary>The line under the hotkey page's heading.</summary>
    public const string HotkeySubtitle = "Open Flash from anywhere on Windows.";

    /// <summary>The setup page's heading.</summary>
    public const string SetupTitle = "Set up Windows";

    /// <summary>The line under the setup page's heading.</summary>
    public const string SetupSubtitle = "All optional. Change any of these later in Settings.";

    /// <summary>The last page's line under its heading.</summary>
    public const string ReadySubtitle = "Flash waits in the notification area whenever you need it.";

    /// <summary>The privacy row.</summary>
    public const string PrivacyText = "Flash remembers what you copy and expands your snippets as you type. Copies that password managers mark as private are never kept, and Flash never stores what you type.";

    /// <summary>The page on show.</summary>
    public WelcomeStep Step { get; private set; } = WelcomeStep.Welcome;

    /// <summary>The selected hotkey card.</summary>
    public HotkeyChoice Choice { get; private set; } = HotkeyChoice.AltSpace;

    /// <summary>The page count, for the dots.</summary>
    public static int StepCount => Enum.GetValues<WelcomeStep>().Length;

    /// <summary>What the dots say to a screen reader.</summary>
    public string StepLabel => $"Step {(int)Step + 1} of {StepCount}";

    /// <summary>The primary button's words on this page.</summary>
    public string PrimaryTitle => Step switch
    {
        WelcomeStep.Welcome => "Get Started",
        WelcomeStep.Ready => "Open Flash Now",
        _ => "Continue",
    };

    /// <summary>Whether the page has a way back.</summary>
    public bool CanGoBack => Step != WelcomeStep.Welcome;

    /// <summary>Whether the window was finished, by any way out.</summary>
    public bool IsFinished => state.Get(DoneKey) is not null;

    /// <summary>Raised after the page changed.</summary>
    public event Action<WelcomeStep>? StepChanged;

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

    /// <summary>The first page's shortcut line: the registered combo, or the conflict text when none is registered.</summary>
    public static string ShortcutLine(Combo? registered, string? conflict) =>
        registered is not null ? $"Press {registered.Display} to open Flash from anywhere." : conflict ?? "Flash has no shortcut yet. Choose one in Settings.";

    /// <summary>The last page's heading for <paramref name="combo"/>.</summary>
    public static string ReadyTitle(Combo? combo) =>
        combo is not null ? $"Press {combo.Display} to open Flash" : "Choose a shortcut to open Flash";

    /// <summary>The combo of a fixed card; null for the custom one, whose combo the recorder takes.</summary>
    public static Combo? ComboOf(HotkeyChoice choice) => choice switch
    {
        HotkeyChoice.AltSpace => new Combo(HotKeyModifiers.Alt, "Space"),
        HotkeyChoice.CtrlSpace => new Combo(HotKeyModifiers.Control, "Space"),
        _ => null,
    };

    /// <summary>The card that shows <paramref name="registered"/>: a fixed one when it matches, custom otherwise,
    /// the default card when none is registered.</summary>
    public static HotkeyChoice ChoiceOf(Combo? registered)
    {
        if (registered is null)
        {
            return HotkeyChoice.AltSpace;
        }
        var bare = registered with { Modifiers = registered.Modifiers & ~HotKeyModifiers.NoRepeat };
        return bare == ComboOf(HotkeyChoice.AltSpace) ? HotkeyChoice.AltSpace
            : bare == ComboOf(HotkeyChoice.CtrlSpace) ? HotkeyChoice.CtrlSpace
            : HotkeyChoice.Custom;
    }

    /// <summary>The keycaps of <paramref name="combo"/>, one per modifier and the key.</summary>
    public static IReadOnlyList<string> Keycaps(Combo? combo) => combo?.Display.Split('+') ?? [];

    /// <summary>Shows <paramref name="choice"/> as selected; the window writes its combo.</summary>
    public void Select(HotkeyChoice choice) => Choice = choice;

    /// <summary>The primary button: the next page, or true on the last page, where it finishes the window.</summary>
    public bool GoNext()
    {
        if (Step == WelcomeStep.Ready)
        {
            Finish();
            return true;
        }
        Move(Step + 1);
        return false;
    }

    /// <summary>Back: the page before, nothing on the first.</summary>
    public void GoBack()
    {
        if (CanGoBack)
        {
            Move(Step - 1);
        }
    }

    /// <summary>A way out: the window never comes back on its own.</summary>
    public void Finish() => state.Set(DoneKey, "1");

    private void Move(WelcomeStep step)
    {
        Step = step;
        StepChanged?.Invoke(step);
    }
}
