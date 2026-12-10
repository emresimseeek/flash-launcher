using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>The one way a page binds a recorded combo or an alias to an item and takes it off again.</summary>
public abstract partial class PageModel
{
    private readonly Dictionary<string, string> _warnings = new(StringComparer.Ordinal);

    /// <summary>The amber line under <paramref name="control"/>, or null. It lives until the next recording
    /// or clear of that control, so a combo Windows also uses is pointed out once, as it is set.</summary>
    public string? WarningOf(string control) => _warnings.GetValueOrDefault(control);

    /// <summary>The control an item's hotkey recorder reports under.</summary>
    public static string HotkeyControl(string itemKey) => itemKey + ".hotkey";

    /// <summary>The control an item's alias editor reports under.</summary>
    public static string AliasControl(string itemKey) => itemKey + ".alias";

    /// <summary>Adds <paramref name="alias"/>, trimmed, to <paramref name="itemKey"/>; a blank one is refused
    /// before the core.</summary>
    public bool AddAlias(string itemKey, string alias) =>
        !string.IsNullOrWhiteSpace(alias) && Write(AliasControl(itemKey), () => Core.AddAlias(alias.Trim(), itemKey));

    /// <summary>Removes <paramref name="alias"/> from <paramref name="itemKey"/>.</summary>
    public bool RemoveAlias(string itemKey, string alias) => Write(AliasControl(itemKey), () => Core.RemoveAlias(alias));

    /// <summary>Sets or, with null, removes the amber line under <paramref name="control"/>.</summary>
    protected void SetWarning(string control, string? line)
    {
        if (line is null)
        {
            _ = _warnings.Remove(control);
        }
        else
        {
            _warnings[control] = line;
        }
    }

    /// <summary>
    /// Binds <paramref name="combo"/> to <paramref name="itemKey"/> after the recorder's refusals, the other
    /// shortcuts of Flash and a trial registration, all while Flash's hotkeys are paused, so its own old
    /// combo never counts against it. Returns the red line, or null when the combo was written.
    /// </summary>
    protected string? AssignHotkey(string itemKey, Combo combo, SettingsServices services)
    {
        ArgumentNullException.ThrowIfNull(combo);
        ArgumentNullException.ThrowIfNull(services);
        var control = HotkeyControl(itemKey);
        SetWarning(control, null);
        if (Refusal(itemKey, combo, services) is { } refusal)
        {
            SetError(control, refusal);
            RaiseChanged();
            return refusal;
        }
        SetWarning(control, ShortcutCheck.SystemOverlap(combo));
        if (!Write(control, () => Core.SetHotkey(combo.Canonical, itemKey)))
        {
            // A combo the core refused is not set, so Windows answering it too no longer matters.
            SetWarning(control, null);
            RaiseChanged();
        }
        return ErrorOf(control);
    }

    /// <summary>Removes <paramref name="itemKey"/>'s hotkey and every line under its recorder.</summary>
    protected bool ClearHotkey(string itemKey)
    {
        var control = HotkeyControl(itemKey);
        SetWarning(control, null);
        return Write(control, () => Core.RemoveHotkey(itemKey));
    }

    private string? Refusal(string itemKey, Combo combo, SettingsServices services) =>
        services.RecorderRefusal(combo)
        ?? ShortcutCheck.Conflict(combo, itemKey, ClaimsNow(services))
        ?? ShortcutCheck.Trial(services.TrialRegister(combo));

    private ShortcutClaims ClaimsNow(SettingsServices services)
    {
        IReadOnlyList<(string Combo, string ItemKey)> hotkeys;
        try
        {
            hotkeys = Core.Hotkeys();
        }
        catch (FlashException e)
        {
            // The core's own refusal of a taken combo still stands behind this check.
            AppLog.Warn($"hotkeys not read kind={e.Kind}");
            hotkeys = [];
        }
        var launcher = Read("commands.launcher_hotkey") is { } fragment ? Combo.FromSettingFragment(fragment).Combo : null;
        return new ShortcutClaims(hotkeys, launcher, services.TitleOf);
    }
}
