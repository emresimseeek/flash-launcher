using Flash.Kit.Launcher;
using Flash.Kit.Look;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>Shared theme and accent selection contract used by the Appearance picker.</summary>
public interface IAppearanceSettingsModel
{
    /// <summary>The curated theme's setting value.</summary>
    string Theme { get; }

    /// <summary>The accent's setting value.</summary>
    string Accent { get; }

    /// <summary>Writes <paramref name="value"/> unless the store already holds it.</summary>
    bool PickTheme(string value);

    /// <summary>Writes <paramref name="value"/> unless the store already holds it.</summary>
    bool PickAccent(string value);
}

/// <summary>Appearance: theme, accent colour, surface/sizing, density chrome and emoji skin tone.</summary>
public sealed class AppearancePageModel(ICoreClient core, SettingsServices services) : PageModel(core), IAppearanceSettingsModel
{
    /// <summary>Core sections whose changes reload this page.</summary>
    public static readonly string[] Sections = ["ui", "emoji"];

    /// <summary>The control names error lines are keyed by.</summary>
    public const string ThemeControl = GeneralPageModel.ThemeControl,
        AccentControl = GeneralPageModel.AccentControl,
        WindowSizeControl = GeneralPageModel.WindowSizeControl,
        ModeControl = GeneralPageModel.ModeControl,
        SkinToneControl = GeneralPageModel.SkinToneControl;

    /// <summary>The curated theme's setting value.</summary>
    public string Theme { get; private set; } = ThemeCatalog.DefaultValue;

    /// <summary>The accent's setting value.</summary>
    public string Accent { get; private set; } = ThemeCatalog.DefaultValue;

    /// <summary>"compact", "default" or "large": the launcher panel's size.</summary>
    public string WindowSize { get; private set; } = GeneralPageModel.WindowSizeDefault;

    /// <summary>"expanded" or "compact": launcher chrome density when empty.</summary>
    public string WindowMode { get; private set; } = "expanded";

    /// <summary>The emoji skin tone.</summary>
    public string EmojiSkinTone { get; private set; } = EmojiGrid.DefaultSkinTone;

    /// <summary>The active custom theme id, or empty when using a built-in curated theme.</summary>
    public string ActiveCustomThemeId { get; private set; } = "";

    /// <inheritdoc />
    public override void Reload()
    {
        _ = services;
        Theme = StoredTheme();
        Accent = StoredAccent();
        WindowSize = Read(GeneralPageModel.WindowSizeKey) is { } z && Toml.String(z) is { } zv ? zv : GeneralPageModel.WindowSizeDefault;
        WindowMode = Read("ui.window_mode") is { } m && Toml.String(m) is { } mv ? mv : "expanded";
        EmojiSkinTone = EmojiGrid.SkinToneOf(Read(EmojiGrid.SkinToneKey) is { } t ? Toml.String(t) : null);
        ActiveCustomThemeId = Read("ui.custom_theme") is { } ct && Toml.String(ct) is { } ctv ? ctv : "";
        RaiseChanged();
    }

    /// <summary>Sets the curated theme; every window repaints when the core reports the change.</summary>
    public void SetTheme(string value) => Write(ThemeControl, () => Core.SetSetting(ThemeCatalog.ThemeKey, Toml.Quote(value)));

    /// <inheritdoc />
    public bool PickTheme(string value)
    {
        if (StoredTheme() == value)
        {
            return false;
        }
        SetTheme(value);
        return ErrorOf(ThemeControl) is null;
    }

    /// <summary>Sets the accent; every window repaints when the core reports the change.</summary>
    public void SetAccent(string value) => Write(AccentControl, () => Core.SetSetting(ThemeCatalog.AccentKey, Toml.Quote(value)));

    /// <inheritdoc />
    public bool PickAccent(string value)
    {
        if (StoredAccent() == value)
        {
            return false;
        }
        SetAccent(value);
        return ErrorOf(AccentControl) is null;
    }

    /// <summary>Sets the launcher window size ("compact", "default", "large").</summary>
    public void SetWindowSize(string value) => Write(WindowSizeControl, () => Core.SetSetting(GeneralPageModel.WindowSizeKey, Toml.Quote(value)));

    /// <summary>Sets the launcher chrome mode ("expanded" or "compact").</summary>
    public void SetWindowMode(string value) => Write(ModeControl, () => Core.SetSetting("ui.window_mode", Toml.Quote(value)));

    /// <summary>Sets the emoji skin tone.</summary>
    public void SetEmojiSkinTone(string value) => Write(SkinToneControl, () => Core.SetSetting(EmojiGrid.SkinToneKey, Toml.Quote(value)));

    private string StoredTheme() =>
        ThemeCatalog.ValueOf(ThemeCatalog.ParseTheme(Read(ThemeCatalog.ThemeKey) is { } th ? Toml.String(th) : null));

    private string StoredAccent() =>
        ThemeCatalog.ValueOf(ThemeCatalog.ParseAccent(Read(ThemeCatalog.AccentKey) is { } ac ? Toml.String(ac) : null));
}
