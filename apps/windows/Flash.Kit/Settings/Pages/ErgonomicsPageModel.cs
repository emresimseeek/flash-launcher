using System.Globalization;
using Flash.Kit.Apps;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One per-app rule row: an app id and its value (a paste mode, or minutes).</summary>
/// <param name="AppId">The app id.</param>
/// <param name="Value">The value as written.</param>
public sealed record AppRule(string AppId, string Value);

/// <summary>
/// Settings state for the v0.1.4 ergonomics, as on the Mac: <c>[hyperkey]</c>, <c>[auto_quit]</c>,
/// <c>[quicklinks]</c>, <c>[paste]</c>, <c>[notes]</c>, <c>launcher.escape_behavior</c> and
/// <c>windows.screen_gap</c>. Every write goes through the core, which validates it; a refused write keeps the
/// old value and shows the core's line under its control.
/// </summary>
public sealed class ErgonomicsPageModel(ICoreClient core, SettingsServices services) : PageModel(core)
{
    /// <summary>The idle choices the picker offers, in minutes.</summary>
    public static IReadOnlyList<int> IdleChoices { get; } = [5, 15, 30, 60, 120];

    /// <summary>The largest screen gap the core takes.</summary>
    public const int MaxScreenGap = 64;

    /// <summary>The sections whose change reloads this model.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["hyperkey", "auto_quit", "quicklinks", "paste", "notes", "launcher", "windows"];

    /// <summary>Whether the Hyper key is on.</summary>
    public bool HyperEnabled { get; private set; }

    /// <summary>What a tap sends.</summary>
    public HyperTapAction HyperTapAction { get; private set; } = HyperTapAction.Escape;

    /// <summary>Whether Shift is part of Hyper.</summary>
    public bool HyperIncludeShift { get; private set; } = true;

    /// <summary>The Hyper key's diagnostics line.</summary>
    public string HyperStatus => services.HyperKeyStatus();

    /// <summary>The Hyper modifier set while the key is on, for the ✦ keycaps; null while off.</summary>
    public HotKeyModifiers? HyperMask => HyperEnabled ? HyperKeyMapper.Mask(HyperIncludeShift) : null;

    /// <summary>Whether Auto-Quit is on.</summary>
    public bool AutoQuitEnabled { get; private set; }

    /// <summary>The default idle minutes.</summary>
    public int AutoQuitMinutes { get; private set; } = AutoQuitSettings.DefaultIdleMinutes;

    /// <summary>App ids never closed, sorted.</summary>
    public IReadOnlyList<string> ExcludedApps { get; private set; } = [];

    /// <summary>Per-app timeouts, sorted by app id.</summary>
    public IReadOnlyList<AppRule> AppTimeouts { get; private set; } = [];

    /// <summary>The favicon provider.</summary>
    public FaviconProvider FaviconProvider { get; private set; } = FaviconProvider.Off;

    /// <summary>Whether a Quicklink's empty argument starts with the selected text.</summary>
    public bool PassSelectedText { get; private set; } = true;

    /// <summary>What Esc does.</summary>
    public EscapeBehavior EscapeBehavior { get; private set; } = EscapeBehavior.Back;

    /// <summary>Per-app paste rules, sorted by app id.</summary>
    public IReadOnlyList<AppRule> PasteRules { get; private set; } = [];

    /// <summary>The gap kept around placed windows, in pixels.</summary>
    public int ScreenGap { get; private set; }

    /// <summary>Hide the Notes window while the screen is shared.</summary>
    public bool NotesHideWhenSharing { get; private set; }

    /// <summary>Completed tasks stay in All, at the bottom.</summary>
    public bool NotesMoveCheckedDown { get; private set; }

    /// <summary>Pinned notes show in Root Search.</summary>
    public bool NotesShowPinnedInRoot { get; private set; } = true;

    /// <inheritdoc />
    public override void Reload()
    {
        HyperEnabled = Bool("hyperkey.enabled", false);
        HyperTapAction = HyperKeySettings.ParseTapAction(Str("hyperkey.tap_action"));
        HyperIncludeShift = Bool("hyperkey.include_shift", true);
        var quit = AutoQuitSettings.FromFragments(Read("auto_quit.enabled"), Read("auto_quit.idle_minutes"), Read("auto_quit.excluded_apps"), Read("auto_quit.app_timeouts"));
        AutoQuitEnabled = quit.IsEnabled;
        AutoQuitMinutes = quit.IdleMinutes;
        ExcludedApps = quit.ExcludedApps.Order(StringComparer.OrdinalIgnoreCase).ToList();
        AppTimeouts = Map("auto_quit.app_timeouts");
        FaviconProvider = FaviconProviders.Parse(Str("quicklinks.favicon_provider"));
        PassSelectedText = Bool("quicklinks.pass_selected_text", true);
        EscapeBehavior = EscapeRules.Parse(Str("launcher.escape_behavior"));
        PasteRules = Map("paste.app_shortcuts");
        ScreenGap = Read("windows.screen_gap") is { } gap && Toml.Int(gap) is { } g ? (int)Math.Clamp(g, 0, MaxScreenGap) : 0;
        NotesHideWhenSharing = Bool("notes.hide_when_sharing", false);
        NotesMoveCheckedDown = Bool("notes.move_checked_tasks_down", false);
        NotesShowPinnedInRoot = Bool("notes.show_pinned_in_root", true);
        RaiseChanged();
    }

    /// <summary>Turns the Hyper key on or off.</summary>
    public void SetHyperEnabled(bool on) => WriteBool("hyper", "hyperkey.enabled", on);

    /// <summary>Sets the tap action.</summary>
    public void SetHyperTapAction(HyperTapAction action) => Write("hyper", () => Core.SetSetting("hyperkey.tap_action", Toml.Quote(HyperKeySettings.TapActionValue(action))));

    /// <summary>Includes Shift in Hyper or not.</summary>
    public void SetHyperIncludeShift(bool on) => WriteBool("hyper", "hyperkey.include_shift", on);

    /// <summary>Restarts the Hyper key's hook.</summary>
    public void RestartHyperKey()
    {
        services.RestartHyperKey();
        RaiseChanged();
    }

    /// <summary>Turns Auto-Quit on or off.</summary>
    public void SetAutoQuitEnabled(bool on) => WriteBool("autoquit", "auto_quit.enabled", on);

    /// <summary>Sets the default idle minutes.</summary>
    public void SetAutoQuitMinutes(int minutes) => Write("autoquit", () => Core.SetSetting("auto_quit.idle_minutes", minutes.ToString(CultureInfo.InvariantCulture)));

    /// <summary>Adds an app id to the excluded list; blank or duplicate input is ignored.</summary>
    public bool AddExcludedApp(string appId)
    {
        var id = appId.Trim();
        if (id.Length == 0 || ExcludedApps.Contains(id, StringComparer.OrdinalIgnoreCase))
        {
            return false;
        }
        var next = ExcludedApps.Append(id).Order(StringComparer.OrdinalIgnoreCase).ToList();
        return Write("excluded", () => Core.SetSetting("auto_quit.excluded_apps", Toml.Array(next)));
    }

    /// <summary>Removes an app id from the excluded list.</summary>
    public void RemoveExcludedApp(string appId)
    {
        var next = ExcludedApps.Where(a => !string.Equals(a, appId, StringComparison.OrdinalIgnoreCase)).ToList();
        _ = Write("excluded", () => Core.SetSetting("auto_quit.excluded_apps", Toml.Array(next)));
    }

    /// <summary>Sets one app's idle timeout; blank input is ignored.</summary>
    public bool SetAppTimeout(string appId, int minutes)
    {
        var id = appId.Trim();
        if (id.Length == 0)
        {
            return false;
        }
        var map = ToMap(AppTimeouts);
        map[id] = minutes.ToString(CultureInfo.InvariantCulture);
        return Write("timeouts", () => Core.SetSetting("auto_quit.app_timeouts", Toml.Map(map)));
    }

    /// <summary>Removes one app's idle timeout.</summary>
    public void RemoveAppTimeout(string appId)
    {
        var map = ToMap(AppTimeouts);
        _ = map.Remove(appId);
        _ = Write("timeouts", () => Core.SetSetting("auto_quit.app_timeouts", Toml.Map(map)));
    }

    /// <summary>Sets the favicon provider.</summary>
    public void SetFaviconProvider(FaviconProvider provider) =>
        Write("favicons", () => Core.SetSetting("quicklinks.favicon_provider", Toml.Quote(FaviconProviders.Value(provider))));

    /// <summary>Turns selection prefill on or off.</summary>
    public void SetPassSelectedText(bool on) => WriteBool("selection", "quicklinks.pass_selected_text", on);

    /// <summary>Sets what Esc does.</summary>
    public void SetEscapeBehavior(EscapeBehavior behavior) =>
        Write("escape", () => Core.SetSetting("launcher.escape_behavior", Toml.Quote(EscapeRules.Value(behavior))));

    /// <summary>Adds or replaces one app's paste rule; blank input is ignored.</summary>
    public bool SetPasteRule(string appId, AppPasteMode mode)
    {
        var id = appId.Trim();
        if (id.Length == 0)
        {
            return false;
        }
        var map = ToMap(PasteRules);
        map[id] = AppPasteModes.Value(mode);
        return Write("paste", () => Core.SetSetting("paste.app_shortcuts", Toml.Map(map)));
    }

    /// <summary>Removes one app's paste rule.</summary>
    public void RemovePasteRule(string appId)
    {
        var map = ToMap(PasteRules);
        _ = map.Remove(appId);
        _ = Write("paste", () => Core.SetSetting("paste.app_shortcuts", Toml.Map(map)));
    }

    /// <summary>Sets the screen gap (0 to 64 px).</summary>
    public void SetScreenGap(int pixels) =>
        Write("gap", () => Core.SetSetting("windows.screen_gap", Math.Clamp(pixels, 0, MaxScreenGap).ToString(CultureInfo.InvariantCulture)));

    /// <summary>Hide the Notes window while sharing.</summary>
    public void SetNotesHideWhenSharing(bool on) => WriteBool("notes", "notes.hide_when_sharing", on);

    /// <summary>Move checked tasks down.</summary>
    public void SetNotesMoveCheckedDown(bool on) => WriteBool("notes", "notes.move_checked_tasks_down", on);

    /// <summary>Show pinned notes in Root Search.</summary>
    public void SetNotesShowPinnedInRoot(bool on) => WriteBool("notes", "notes.show_pinned_in_root", on);

    private void WriteBool(string control, string key, bool on) => Write(control, () => Core.SetSetting(key, on ? "true" : "false"));

    private bool Bool(string key, bool fallback) => Read(key) is { } f && Toml.Bool(f) is { } b ? b : fallback;

    private string? Str(string key) => Read(key) is { } f ? Toml.String(f) : null;

    private List<AppRule> Map(string key) =>
        (Read(key) is { } f ? Toml.StringMap(f) : null)?
            .Select(p => new AppRule(p.Key, p.Value))
            .OrderBy(r => r.AppId, StringComparer.OrdinalIgnoreCase)
            .ToList() ?? [];

    private static Dictionary<string, string> ToMap(IEnumerable<AppRule> rules) =>
        rules.ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
}
