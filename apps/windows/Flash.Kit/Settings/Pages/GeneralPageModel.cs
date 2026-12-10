using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One pinned item as the General page lists it.</summary>
/// <param name="ItemKey">The core's item key.</param>
/// <param name="Title">Its title, or the key itself when nothing names it.</param>
/// <param name="Missing">True when no title was found: the item is not installed or not shown.</param>
public sealed record PinRow(string ItemKey, string Title, bool Missing);

/// <summary>General: the launcher shortcut, login, appearance and the empty window.</summary>
public sealed class GeneralPageModel(ICoreClient core, SettingsServices services) : PageModel(core)
{
    /// <summary>The control names the error lines are keyed by.</summary>
    public const string ShortcutControl = "shortcut", AppearanceControl = "appearance", ModeControl = "mode",
        SuggestionsControl = "suggestions", CountControl = "count", PinsControl = "pins", HiddenControl = "hidden", HistoryControl = "history";

    /// <summary>The clear-history question.</summary>
    public const string ClearHistoryQuestion = "Clear search history? Flash forgets what you opened and how often. Pins, aliases and shortcuts stay.";

    /// <summary>The launcher combo the core holds.</summary>
    public Combo? LauncherCombo { get; private set; }

    /// <summary>The launcher hotkey's status line.</summary>
    public string? LauncherStatus => services.LauncherStatus();

    /// <summary>"system", "light" or "dark".</summary>
    public string Appearance { get; private set; } = "system";

    /// <summary>"expanded" or "compact".</summary>
    public string WindowMode { get; private set; } = "expanded";

    /// <summary>Whether suggestions show.</summary>
    public bool ShowSuggestions { get; private set; } = true;

    /// <summary>How many suggestions show (1-12).</summary>
    public int SuggestionCount { get; private set; } = 6;

    /// <summary>The pins in order.</summary>
    public IReadOnlyList<PinRow> Pins { get; private set; } = [];

    /// <summary>Whether hidden suggestions exist to reset.</summary>
    public bool CanResetHidden { get; private set; }

    /// <summary>The login switch, when the app has one.</summary>
    public LoginToggle? Login => services.Login;

    /// <inheritdoc />
    public override void Reload()
    {
        LauncherCombo = Read("commands.launcher_hotkey") is { } h ? Combo.FromSettingFragment(h).Combo : null;
        Appearance = Read("ui.appearance") is { } a && Toml.String(a) is { } av ? av : "system";
        WindowMode = Read("ui.window_mode") is { } m && Toml.String(m) is { } mv ? mv : "expanded";
        ShowSuggestions = Read("ui.suggestions") is not { } s || Toml.Bool(s) != false;
        SuggestionCount = Read("ui.suggestion_count") is { } c && Toml.Int(c) is { } n ? (int)n : 6;
        CanResetHidden = Read("home.hidden") is { } hidden && Toml.StringArray(hidden) is { Count: > 0 };
        try
        {
            Pins = Core.Pins().Select(key => services.TitleOf(key) is { } title ? new PinRow(key, title, false) : new PinRow(key, key, true)).ToList();
        }
        catch (Flash.Core.FlashException e)
        {
            AppLog.Warn($"pins not read kind={e.Kind}");
            Pins = [];
        }
        RaiseChanged();
    }

    /// <summary>Writes the launcher combo the recorder took, after its checks.</summary>
    public string? SetLauncherCombo(Combo combo)
    {
        if (services.RecorderRefusal(combo) is { } refusal)
        {
            SetError(ShortcutControl, refusal);
            RaiseChanged();
            return refusal;
        }
        if (combo != LauncherCombo && services.TrialRegister(combo) is var error and not 0)
        {
            var line = error == HotKeyCenter.ErrorHotkeyAlreadyRegistered ? "Used by another app" : $"could not be registered (error {error})";
            SetError(ShortcutControl, line);
            RaiseChanged();
            return line;
        }
        _ = Write(ShortcutControl, () => Core.SetSetting("commands.launcher_hotkey", combo.SettingFragment));
        return ErrorOf(ShortcutControl);
    }

    /// <summary>Backspace or Delete in the recorder: back to the default.</summary>
    public string? ClearLauncherCombo() => SetLauncherCombo(new Combo(HotKeyModifiers.Alt, "Space"));

    /// <summary>Sets the appearance.</summary>
    public void SetAppearance(string value) => Write(AppearanceControl, () => Core.SetSetting("ui.appearance", Toml.Quote(value)));

    /// <summary>Sets the window mode.</summary>
    public void SetWindowMode(string value) => Write(ModeControl, () => Core.SetSetting("ui.window_mode", Toml.Quote(value)));

    /// <summary>Turns suggestions on or off.</summary>
    public void SetShowSuggestions(bool on) => Write(SuggestionsControl, () => Core.SetSetting("ui.suggestions", on ? "true" : "false"));

    /// <summary>Sets the number of suggestions; the core checks the range.</summary>
    public void SetSuggestionCount(int count) => Write(CountControl, () => Core.SetSetting("ui.suggestion_count", count.ToString(System.Globalization.CultureInfo.InvariantCulture)));

    /// <summary>Moves a pin one place, past neighbours that are not installed; nothing at an edge.</summary>
    public void MovePin(int index, int direction)
    {
        if (index < 0 || index >= Pins.Count)
        {
            return;
        }
        var target = index + direction;
        while (target >= 0 && target < Pins.Count && Pins[target].Missing)
        {
            target += direction;
        }
        if (target < 0 || target >= Pins.Count)
        {
            return;
        }
        var key = Pins[index].ItemKey;
        _ = Write(PinsControl, () => Core.SetPin(key, (uint)target));
        services.Prefetch();
    }

    /// <summary>Unpins an item.</summary>
    public void RemovePin(int index)
    {
        if (index < 0 || index >= Pins.Count)
        {
            return;
        }
        var key = Pins[index].ItemKey;
        _ = Write(PinsControl, () => Core.RemovePin(key));
        services.Prefetch();
    }

    /// <summary>Pins an item at the end; the cap has its own line.</summary>
    public void AddPin(string itemKey)
    {
        if (Pins.Count >= SettingErrors.PinCap)
        {
            SetError(PinsControl, SettingErrors.PinCapText);
            RaiseChanged();
            return;
        }
        _ = Write(PinsControl, () => Core.SetPin(itemKey));
        services.Prefetch();
    }

    /// <summary>Lets every hidden suggestion show again.</summary>
    public void ResetHidden()
    {
        _ = Write(HiddenControl, Core.UnhideAllSuggestions);
        services.Prefetch();
    }

    /// <summary>Forgets what was learned (after the user confirmed), then rebuilds the home.</summary>
    public void ClearHistory()
    {
        if (Write(HistoryControl, Core.ClearLearnedHistory))
        {
            services.Prefetch();
        }
    }
}
