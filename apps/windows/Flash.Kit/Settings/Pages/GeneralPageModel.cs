using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Look;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One pinned item as the General page lists it.</summary>
/// <param name="ItemKey">The core's item key.</param>
/// <param name="Title">Its title, or the key itself when nothing names it.</param>
/// <param name="Missing">True when no title was found: the item is not installed or not shown.</param>
public sealed record PinRow(string ItemKey, string Title, bool Missing);

/// <summary>General: the launcher shortcut, login, updates and launcher behavior.</summary>
public sealed class GeneralPageModel(ICoreClient core, SettingsServices services) : PageModel(core), IAppearanceSettingsModel
{
    /// <summary>The control names the error lines are keyed by.</summary>
    public const string ShortcutControl = "shortcut", AppearanceControl = "appearance", ModeControl = "mode",
        SuggestionsControl = "suggestions", CountControl = "count", PinsControl = "pins", HiddenControl = "hidden", HistoryControl = "history",
        SkinToneControl = "skintone", WindowSizeControl = "windowsize", ThemeControl = "theme", AccentControl = "accent";

    /// <summary>The window size setting and its default.</summary>
    public const string WindowSizeKey = "ui.window_size", WindowSizeDefault = "default";

    /// <summary>The window sizes the picker offers, as the Mac names them.</summary>
    public static IReadOnlyList<(string Value, string Label)> WindowSizes { get; } =
        new (string, string)[] { ("compact", "Compact"), ("default", "Default"), ("large", "Large") };

    /// <summary>The clear-history question.</summary>
    public const string ClearHistoryQuestion = "Clear search history? Flash forgets what you opened and how often. Pins, aliases and shortcuts stay.";

    /// <summary>The launcher combo the core holds.</summary>
    public Combo? LauncherCombo { get; private set; }

    /// <summary>The launcher hotkey's status line.</summary>
    public string? LauncherStatus => services.LauncherStatus();

    /// <summary>"system", "light" or "dark".</summary>
    public string Appearance { get; private set; } = "system";

    /// <summary>The emoji skin tone: one of <see cref="EmojiGrid.SkinTones"/>' values.</summary>
    public string EmojiSkinTone { get; private set; } = EmojiGrid.DefaultSkinTone;

    /// <summary>The curated theme's setting value (<see cref="ThemeCatalog.Themes"/>); unknown values read as the default.</summary>
    public string Theme { get; private set; } = ThemeCatalog.DefaultValue;

    /// <summary>The accent's setting value (<see cref="ThemeCatalog.Accents"/>); unknown values read as the default.</summary>
    public string Accent { get; private set; } = ThemeCatalog.DefaultValue;

    /// <summary>"compact", "default" or "large": the panel's size on top of the screen-based one.</summary>
    public string WindowSize { get; private set; } = WindowSizeDefault;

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

    /// <summary>The auto-updater, when this run has one.</summary>
    public Flash.Kit.Update.UpdateService? Updates => services.Updates;

    /// <summary>Whether the core failed to start and Settings is running in recovery mode.</summary>
    public bool IsCoreUnavailable => services.IsCoreUnavailable;

    /// <summary>The core start-up failure line shown in recovery mode.</summary>
    public string? CoreStartError => services.CoreStartError;

    /// <summary>Whether the start-up failure was <c>DatabaseTooNew</c>.</summary>
    public bool IsDatabaseTooNew => services.IsDatabaseTooNew;

    /// <summary>Switches the update track to Nightly to recover from a newer <c>flash.db</c>.</summary>
    public void SwitchToNightlyToRecover() => services.SwitchToNightlyToRecover?.Invoke();

    /// <summary>Opens the Flash log folder from recovery mode.</summary>
    public void OpenLogs() => services.OpenLogs?.Invoke();

    /// <summary>The Game Mode Guard, when the app runs one.</summary>
    public Flash.Kit.GameMode.GameModeGuard? GameMode => services.GameMode;

    /// <summary>Space Quick Look, when the app runs it.</summary>
    public Flash.Kit.QuickLook.SpaceQuickLookSession? QuickLook => services.QuickLook;

    /// <summary>The desktop shell switches (Flash Island and Flash Top Bar), when the app runs them.</summary>
    public Flash.Kit.DesktopShell.DesktopShellSession? DesktopShell => services.DesktopShell;

    /// <summary>The login switch, when the app has one.</summary>
    public LoginToggle? Login => services.Login;

    /// <summary>What Esc does, shown on this page.</summary>
    public ErgonomicsPageModel Ergonomics { get; } = new(core, services);

    /// <inheritdoc />
    public override void Reload()
    {
        LauncherCombo = Read("commands.launcher_hotkey") is { } h ? Combo.FromSettingFragment(h).Combo : null;
        Appearance = Read("ui.appearance") is { } a && Toml.String(a) is { } av ? av : "system";
        // Retired or unknown values show as what they draw: the default theme and the theme's own accent.
        Theme = StoredTheme();
        Accent = StoredAccent();
        EmojiSkinTone = EmojiGrid.SkinToneOf(Read(EmojiGrid.SkinToneKey) is { } t ? Toml.String(t) : null);
        WindowSize = Read(WindowSizeKey) is { } z && Toml.String(z) is { } zv ? zv : WindowSizeDefault;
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
        Ergonomics.Reload();
        RaiseChanged();
    }

    /// <summary>Writes the launcher combo the recorder took, after its checks; a combo Windows also answers
    /// is kept with the amber line, as a command's is.</summary>
    public string? SetLauncherCombo(Combo combo) => SetLauncher(combo, isReset: false);

    /// <summary>Backspace or Delete in the recorder: back to the default. The default is Flash's own choice,
    /// so going back to it draws no amber line even though Windows' window menu uses it too.</summary>
    public string? ClearLauncherCombo() => SetLauncher(new Combo(HotKeyModifiers.Alt, "Space"), isReset: true);

    private string? SetLauncher(Combo combo, bool isReset)
    {
        SetWarning(ShortcutControl, null);
        var refusal = services.RecorderRefusal(combo)
            ?? (combo != LauncherCombo ? ShortcutCheck.Trial(services.TrialRegister(combo)) : null);
        if (refusal is not null)
        {
            SetError(ShortcutControl, refusal);
            RaiseChanged();
            return refusal;
        }
        SetWarning(ShortcutControl, isReset ? null : ShortcutCheck.SystemOverlap(combo));
        if (!Write(ShortcutControl, () => Core.SetSetting("commands.launcher_hotkey", combo.SettingFragment)))
        {
            SetWarning(ShortcutControl, null);
            RaiseChanged();
        }
        return ErrorOf(ShortcutControl);
    }

    /// <summary>Sets the appearance.</summary>
    public void SetAppearance(string value) => Write(AppearanceControl, () => Core.SetSetting("ui.appearance", Toml.Quote(value)));

    /// <summary>Sets the curated theme; every window repaints when the core reports the change.</summary>
    public void SetTheme(string value) => Write(ThemeControl, () => Core.SetSetting(ThemeCatalog.ThemeKey, Toml.Quote(value)));

    /// <summary>A theme tile was clicked: writes <paramref name="value"/> unless the store already holds it. The
    /// store is read at the click, never a flag kept from when the tiles were built, so a tile that was chosen
    /// when the page was drawn still switches back after another theme was picked.</summary>
    public bool PickTheme(string value)
    {
        if (StoredTheme() == value)
        {
            return false;
        }
        SetTheme(value);
        return ErrorOf(ThemeControl) is null;
    }

    /// <summary>An accent swatch was clicked: as <see cref="PickTheme"/>, for the accent.</summary>
    public bool PickAccent(string value)
    {
        if (StoredAccent() == value)
        {
            return false;
        }
        SetAccent(value);
        return ErrorOf(AccentControl) is null;
    }

    private string StoredTheme() =>
        ThemeCatalog.ValueOf(ThemeCatalog.ParseTheme(Read(ThemeCatalog.ThemeKey) is { } th ? Toml.String(th) : null));

    private string StoredAccent() =>
        ThemeCatalog.ValueOf(ThemeCatalog.ParseAccent(Read(ThemeCatalog.AccentKey) is { } ac ? Toml.String(ac) : null));

    /// <summary>Sets the accent; every window repaints when the core reports the change.</summary>
    public void SetAccent(string value) => Write(AccentControl, () => Core.SetSetting(ThemeCatalog.AccentKey, Toml.Quote(value)));

    /// <summary>Sets the emoji skin tone; the core tones the grid's rows from its next results.</summary>
    public void SetEmojiSkinTone(string value) => Write(SkinToneControl, () => Core.SetSetting(EmojiGrid.SkinToneKey, Toml.Quote(value)));

    /// <summary>Sets the window size; the launcher resizes when the core reports the change.</summary>
    public void SetWindowSize(string value) => Write(WindowSizeControl, () => Core.SetSetting(WindowSizeKey, Toml.Quote(value)));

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
