using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Kind of one record in a plugin menu-bar / tray menu; same numbers as <c>FlashPluginMenuItemKind</c>.</summary>
public enum PluginMenuItemKind : uint
{
    /// <summary>Record 0 only: status title, tooltip, and optional template icon path.</summary>
    Head = 1,
    /// <summary>Interactive or disabled menu item.</summary>
    Item = 2,
    /// <summary>Non-interactive section header.</summary>
    Section = 3,
    /// <summary>Visual separator line.</summary>
    Separator = 4,
    /// <summary>Submenu item; its child items follow with Depth 1.</summary>
    Submenu = 5,
}

/// <summary>One record in a plugin menu block returned by <see cref="Core.PluginMenu"/>.</summary>
public sealed record PluginMenuItem(
    PluginMenuItemKind Kind,
    uint Depth,
    bool IsDisabled,
    bool IsChecked,
    uint Snapshot,
    string Title,
    string Subtitle,
    string IconPath);

/// <summary>A plugin's menu-bar / tray item changed or was toggled; read <see cref="Core.PluginMenu"/>.</summary>
public sealed record PluginMenuChangedEvent(string Plugin) : FlashEvent;

/// <summary>Plugin menu bar, invoke-time input, and Create Plugin operations.</summary>
public sealed partial class Core
{
    /// <summary>Reads the current menu block for <paramref name="plugin"/> (empty when off or hidden).</summary>
    public unsafe IReadOnlyList<PluginMenuItem> PluginMenu(string plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_menu(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.PluginMenu,
            sizeof(FlashPluginMenuItemRecord),
            static (record, raw, textOffset) =>
            {
                var flags = MemoryMarshal.Read<uint>(record[8..]);
                return new PluginMenuItem(
                    (PluginMenuItemKind)MemoryMarshal.Read<uint>(record),
                    MemoryMarshal.Read<uint>(record[4..]),
                    (flags & NativeMethods.FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_MENU_ITEM_FLAG_CHECKED) != 0,
                    MemoryMarshal.Read<uint>(record[12..]),
                    ListBlock.Text(record, 16, raw, textOffset),
                    ListBlock.Text(record, 24, raw, textOffset),
                    ListBlock.Text(record, 32, raw, textOffset));
            });
    }

    /// <summary>Activates record <paramref name="index"/> of <paramref name="plugin"/>'s menu <paramref name="snapshot"/>.</summary>
    public unsafe FlashAction ActivatePluginMenuItem(string plugin, uint snapshot, uint index)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashActionNative raw = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_menu_activate(
                lease.Raw, ptr, (nuint)bytes.Length, snapshot, index, (Native.FlashAction*)&raw, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(raw.Kind, Strings.Read(raw.Arg));
        }
        finally
        {
            if (raw.Arg.ptr != null)
            {
                NativeMethods.flash_string_free(raw.Arg);
            }
        }
    }

    /// <summary>Notes that the user opened <paramref name="plugin"/>'s menu; requests a background refresh at most once every 10 s.</summary>
    public unsafe void PluginMenuOpened(string plugin) =>
        Call(plugin, static (c, a, al, e) => NativeMethods.flash_plugin_menu_opened((Native.FlashCore*)c, a, al, e));

    /// <summary>Turns <paramref name="plugin"/>'s menu-bar / tray item on or off. Never call on the UI thread.</summary>
    public unsafe void SetPluginMenuEnabled(string plugin, bool enabled)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_menu_set_enabled(
                lease.Raw, ptr, (nuint)bytes.Length, enabled ? 1u : 0u, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Sets RAM-only invoke-time input for <paramref name="plugin"/>. Never call on the UI thread for clipboard history.</summary>
    public unsafe void SetPluginInput(
        string plugin,
        string text,
        TextSource source,
        TextInputFlags flags = TextInputFlags.None)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(text);
        var pluginBytes = Encoding.UTF8.GetBytes(plugin);
        var textBytes = Encoding.UTF8.GetBytes(text);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* pPtr = pluginBytes)
        fixed (byte* tPtr = textBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_input_set(
                lease.Raw,
                pPtr,
                (nuint)pluginBytes.Length,
                tPtr,
                (nuint)textBytes.Length,
                (uint)source,
                (uint)flags,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Grants or revokes <c>[plugins] input</c> for <paramref name="plugin"/>. Never call on the UI thread.</summary>
    public unsafe void AllowPluginInput(string plugin, bool allowed)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_input_allow(
                lease.Raw, ptr, (nuint)bytes.Length, allowed ? 1u : 0u, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Creates a new plugin from <paramref name="templateId"/> and <paramref name="name"/>, returning the editor open action. Never call on the UI thread.</summary>
    public unsafe FlashAction CreatePlugin(string templateId, string name)
    {
        ArgumentNullException.ThrowIfNull(templateId);
        ArgumentNullException.ThrowIfNull(name);
        var tmplBytes = Encoding.UTF8.GetBytes(templateId);
        var nameBytes = Encoding.UTF8.GetBytes(name);
        FlashActionNative raw = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* tPtr = tmplBytes)
        fixed (byte* nPtr = nameBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_create(
                lease.Raw,
                tPtr,
                (nuint)tmplBytes.Length,
                nPtr,
                (nuint)nameBytes.Length,
                (Native.FlashAction*)&raw,
                &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(raw.Kind, Strings.Read(raw.Arg));
        }
        finally
        {
            if (raw.Arg.ptr != null)
            {
                NativeMethods.flash_string_free(raw.Arg);
            }
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FlashActionNative
    {
        public uint Kind;
        public FlashStr Arg;
    }
}
