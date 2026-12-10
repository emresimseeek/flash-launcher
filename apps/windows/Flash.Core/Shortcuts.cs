using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>How many shortcuts in config.toml name items that do not exist now.</summary>
/// <param name="Aliases">Alias names, one per name in an item's list.</param>
/// <param name="Hotkeys">Hotkey entries.</param>
public readonly record struct DanglingShortcuts(uint Aliases, uint Hotkeys);

/// <summary>The dangling-shortcut counts changed; the first apps sync always sends one.</summary>
public sealed record ShortcutsDanglingChangedEvent(DanglingShortcuts Counts) : FlashEvent;

/// <summary>Aliases and per-item hotkeys. Both live in config.toml under
/// <c>[commands]</c>; every change is followed by a <see cref="SettingsChangedEvent"/> for <c>commands</c>.</summary>
public sealed partial class Core
{
    private unsafe delegate FlashStatus TwoStrings(Native.FlashCore* core, byte* a, nuint aLen, byte* b, nuint bLen, FlashError** error);

    private unsafe delegate FlashStatus OneString(Native.FlashCore* core, byte* a, nuint aLen, FlashError** error);

    private unsafe delegate FlashStatus ListCall(Native.FlashCore* core, FlashListHeader** list, FlashError** error);

    private unsafe void Call(string first, string second, TwoStrings call)
    {
        ArgumentNullException.ThrowIfNull(first);
        ArgumentNullException.ThrowIfNull(second);
        var a = Encoding.UTF8.GetBytes(first);
        var b = Encoding.UTF8.GetBytes(second);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* pa = a)
        fixed (byte* pb = b)
        {
            using var lease = Acquire();
            status = call(lease.Raw, pa, (nuint)a.Length, pb, (nuint)b.Length, &error);
        }
        FlashException.Check(status, error);
    }

    private unsafe void Call(string text, OneString call)
    {
        ArgumentNullException.ThrowIfNull(text);
        var a = Encoding.UTF8.GetBytes(text);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* pa = a)
        {
            using var lease = Acquire();
            status = call(lease.Raw, pa, (nuint)a.Length, &error);
        }
        FlashException.Check(status, error);
    }

    private unsafe IReadOnlyList<(string, string)> Pairs(ListCall call, FlashListKind kind)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = call(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            kind,
            16,
            static (record, bytes, textOffset) =>
                (ListBlock.Text(record, 0, bytes, textOffset), ListBlock.Text(record, 8, bytes, textOffset)));
    }

    /// <summary>Makes <paramref name="alias"/> put the item <paramref name="itemKey"/> (<c>plugin:stable-id</c>) first.</summary>
    public unsafe void AddAlias(string alias, string itemKey) =>
        Call(itemKey, alias, static (c, a, al, b, bl, e) => NativeMethods.flash_alias_add((Native.FlashCore*)c, a, al, b, bl, e));

    /// <summary>Removes an alias (compared folded); an unknown one throws NotFound.</summary>
    public unsafe void RemoveAlias(string alias) =>
        Call(alias, static (c, a, al, e) => NativeMethods.flash_alias_remove((Native.FlashCore*)c, a, al, e));

    /// <summary>Every alias as written, in folded order.</summary>
    public unsafe IReadOnlyList<(string Alias, string ItemKey)> Aliases() =>
        Pairs(static (c, l, e) => NativeMethods.flash_alias_list((Native.FlashCore*)c, l, e), FlashListKind.Aliases);

    /// <summary>Binds <paramref name="combo"/> (for example <c>cmd+shift+KeyS</c>) to <paramref name="itemKey"/>; the app registers it.</summary>
    public unsafe void SetHotkey(string combo, string itemKey) =>
        Call(itemKey, combo, static (c, a, al, b, bl, e) => NativeMethods.flash_hotkey_set((Native.FlashCore*)c, a, al, b, bl, e));

    /// <summary>Removes the hotkey of <paramref name="itemKey"/>; none throws NotFound.</summary>
    public unsafe void RemoveHotkey(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_hotkey_remove((Native.FlashCore*)c, a, al, e));

    /// <summary>Every hotkey with its canonical combo, in item-key order. The launcher hotkey is not in it:
    /// read it with <c>GetSetting("commands.launcher_hotkey")</c>.</summary>
    public unsafe IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() =>
        Pairs(static (c, l, e) => NativeMethods.flash_hotkey_list((Native.FlashCore*)c, l, e), FlashListKind.Hotkeys);

    /// <summary>Counts the aliases and hotkeys whose item does not exist now. Ask when the settings UI opens
    /// and again on a <see cref="SettingsChangedEvent"/> for <c>commands</c>: apps arrive after start-up.</summary>
    public unsafe DanglingShortcuts GetDanglingShortcuts()
    {
        uint aliases = 0;
        uint hotkeys = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_shortcuts_dangling(lease.Raw, &aliases, &hotkeys, &error);
        }
        FlashException.Check(status, error);
        return new DanglingShortcuts(aliases, hotkeys);
    }

    /// <summary>The action for a pressed hotkey; the launcher combo and unknown combos throw NotFound.</summary>
    public unsafe FlashAction HotkeyFired(string combo)
    {
        ArgumentNullException.ThrowIfNull(combo);
        var bytes = Encoding.UTF8.GetBytes(combo);
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_hotkey_fired(lease.Raw, p, (nuint)bytes.Length, &action, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            // The app owns the native string; it is copied above and freed here either way.
            NativeMethods.flash_string_free(action.arg);
        }
    }
}
