using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Where an installed plugin stands; same numbers as the native <c>FlashPluginState</c>. A state a newer
/// core adds passes through as its number.</summary>
public enum PluginState : uint
{
    /// <summary>Approved and on; it runs when needed.</summary>
    Ready = 0,
    /// <summary>Turned off by the user (<c>[plugins] disabled</c>).</summary>
    Off = 1,
    /// <summary>Stopped after repeated crashes; turning it on again retries.</summary>
    Crashed = 2,
    /// <summary>The folder no longer matches its approved contents: install it again to approve them.</summary>
    Changed = 3,
    /// <summary>plugin.json is missing, broken or refused; <see cref="InstalledPlugin.Detail"/> names the field.</summary>
    Invalid = 4,
    /// <summary>A Node plugin, and no Node.js was found.</summary>
    NoNode = 5,
    /// <summary>Node.js older than 24.12; <see cref="InstalledPlugin.Detail"/> holds the version found.</summary>
    OldNode = 6,
    /// <summary>It needs a newer plugin API than this Flash has; <see cref="InstalledPlugin.Detail"/> holds the API it
    /// asks for.</summary>
    NeedsNewerFlash = 7,
    /// <summary>An exec plugin that names no program for this OS.</summary>
    NoBuildForOs = 8,
    /// <summary>Another folder with the same plugin id came first.</summary>
    Duplicate = 9,
    /// <summary>plugin.json is not read yet: only the folder and the detail are set, and a
    /// <see cref="PluginsChangedEvent"/> follows once it is.</summary>
    Loading = 10,
    /// <summary>A sandboxed plugin's compiled code cache is being built on first run.</summary>
    Preparing = 11,
    /// <summary>The <c>flash-box</c> helper is unavailable, so this sandboxed plugin cannot run.</summary>
    NoBox = 12,
    /// <summary>A required setting has no value; Enter answers OpenPluginSettings.</summary>
    NeedsSetup = 13,
    /// <summary>Manifest platforms leaves out this OS; Detail names the OS it is made for.</summary>
    OtherOs = 14,
    /// <summary>Its files are being fetched and verified from the store.</summary>
    Downloading = 15,
    /// <summary>The store revoked this plugin for safety; it never runs.</summary>
    Revoked = 16,
    /// <summary>A Create Plugin dev folder failed to start in developer mode; Detail holds the error's first line.</summary>
    StartFailed = 17,
}

/// <summary>Origin of a <see cref="PluginActionEvent"/>.</summary>
public enum PluginActionOrigin : uint
{
    /// <summary>Originated from a launcher scope row or page.</summary>
    Scope = NativeMethods.FLASH_PLUGIN_ACTION_ORIGIN_SCOPE,
    /// <summary>Originated from a menu-bar / tray menu item.</summary>
    Menu = NativeMethods.FLASH_PLUGIN_ACTION_ORIGIN_MENU,
}

/// <summary>One <c>[plugins] local</c> entry with its state, as the core lists it.</summary>
/// <param name="State">Where it stands.</param>
/// <param name="IsRunning">A process of it is alive now.</param>
/// <param name="Id"><c>author/name</c>; empty while <see cref="PluginState.Loading"/>.</param>
/// <param name="Name">The display name.</param>
/// <param name="Keyword">Empty when it has none or another plugin came first with it.</param>
/// <param name="Description">The description.</param>
/// <param name="Folder">Absolute, in the core's spelling.</param>
/// <param name="IconPath">The absolute path of its PNG icon; empty when it has none.</param>
/// <param name="Detail">The core's words for its state, for a status line or a row; empty when ready.</param>
/// <param name="IsScripts">True when this entry is a script folder rather than a plugin.</param>
/// <param name="IsBox">True when this entry is a sandboxed box plugin.</param>
/// <param name="IsGit">True when this plugin was installed from a git URL into Flash's own folder.</param>
/// <param name="Version">Version from plugin.json; empty for scripts or while loading.</param>
/// <param name="Author">Author from plugin.json; empty when absent.</param>
/// <param name="Source">Git repository URL when IsGit is true; empty otherwise.</param>
/// <param name="IsStore">True when installed from the Flash Store.</param>
/// <param name="HasMenuBar">True when plugin.json declares a menu-bar / tray item.</param>
/// <param name="MenuBarOn">True when the user enabled the menu-bar / tray item.</param>
/// <param name="InputSelection">True when plugin.json declares selection input.</param>
/// <param name="InputClipboard">True when plugin.json declares clipboard-history input.</param>
/// <param name="InputAllowed">True when the user allowed invoke-time input.</param>
/// <param name="IsDev">True when created by Create Plugin and eligible for hot reload.</param>
/// <param name="HasSignIn">True when the manifest declares an OAuth sign-in block.</param>
/// <param name="IsInstant">True when the manifest declares instant zero-Enter keyword activation.</param>
/// <param name="WindowPreset">Responsive window preset declared by the plugin manifest.</param>
public sealed record InstalledPlugin(
    PluginState State,
    bool IsRunning,
    string Id,
    string Name,
    string Keyword,
    string Description,
    string Folder,
    string IconPath,
    string Detail,
    bool IsScripts = false,
    bool IsBox = false,
    bool IsGit = false,
    string Version = "",
    string Author = "",
    string Source = "",
    bool IsStore = false,
    bool HasMenuBar = false,
    bool MenuBarOn = false,
    bool InputSelection = false,
    bool InputClipboard = false,
    bool InputAllowed = false,
    bool IsDev = false,
    bool HasSignIn = false,
    bool IsInstant = false,
    WindowPreset WindowPreset = WindowPreset.Default);

/// <summary>A plugin declaring secret settings is about to start; answer with <see cref="Core.ProvidePluginSecret"/>.</summary>
/// <param name="Plugin">The plugin id whose secrets are needed.</param>
public sealed record PluginSecretsWantedEvent(string Plugin) : FlashEvent;

/// <summary>A plugin's run action asked for a follow-up: an open, a reveal, a copy, a paste or a new query. Perform it
/// only while the panel shows that plugin's scope, and drop it otherwise.</summary>
/// <param name="Plugin">The plugin whose run action this answers.</param>
/// <param name="Action">What to do.</param>
/// <param name="Origin">Whether the run originated from the launcher scope or a menu-bar / tray menu.</param>
public sealed record PluginActionEvent(
    string Plugin,
    FlashAction Action,
    PluginActionOrigin Origin = PluginActionOrigin.Scope) : FlashEvent
{
    /// <summary>Copies a borrowed native payload; its strings are never freed here.</summary>
    internal static unsafe PluginActionEvent Copy(FlashPluginActionEvent* native)
    {
        var origin = native->struct_size >= (uint)sizeof(FlashPluginActionEvent)
            ? (PluginActionOrigin)native->origin
            : PluginActionOrigin.Scope;
        return new(
            Strings.Read(native->plugin),
            FlashAction.FromNative(native->action.kind, Strings.Read(native->action.arg)),
            origin);
    }
}

/// <summary>The installed plugins or their states changed: read <see cref="Core.Plugins"/> again.</summary>
public sealed record PluginsChangedEvent : FlashEvent;

/// <summary>Installed local plugins: install, remove, turn on and off, and the list.</summary>
public sealed partial class Core
{
    /// <summary>Installs the plugin folder <paramref name="folder"/> (absolute) and approves its current contents;
    /// installing it again approves a changed folder. It returns once config.toml is written, and a
    /// <see cref="PluginsChangedEvent"/> follows. It blocks while it hashes the whole folder (up to 256 MiB), so never
    /// call it on the UI thread.</summary>
    /// <remarks>A folder without plugin.json throws NotFound. A broken or refused plugin.json, a link that leaves the
    /// folder, an id or keyword another plugin has and more than 64 plugins throw InvalidArgument, whose message names
    /// the field or the rule; an unreadable folder throws Io.</remarks>
    public unsafe void InstallPlugin(string folder) =>
        Call(folder, static (c, a, al, e) => NativeMethods.flash_plugin_install((Native.FlashCore*)c, a, al, e));

    /// <summary>Installs the sandboxed box plugin folder <paramref name="folder"/> (absolute) and pins its hash under
    /// <c>[plugins] box</c>. Blocks while it hashes the folder, so never call it on the UI thread.</summary>
    public unsafe void InstallBoxPlugin(string folder) =>
        Call(folder, static (c, a, al, e) => NativeMethods.flash_plugin_install_box((Native.FlashCore*)c, a, al, e));

    /// <summary>Installs the script command folder <paramref name="folder"/> (absolute) and pins its hash under
    /// <c>[plugins] scripts</c>. Blocks while it hashes the folder, so never call it on the UI thread.</summary>
    public unsafe void ScriptsInstall(string folder) =>
        Call(folder, static (c, a, al, e) => NativeMethods.flash_scripts_install((Native.FlashCore*)c, a, al, e));

    /// <summary>Removes the installed plugin <paramref name="id"/> and stops its process; its own folder is never
    /// touched, and its data folder goes once the process is gone. A <see cref="PluginsChangedEvent"/> follows. An id
    /// that is not installed throws NotFound.</summary>
    public unsafe void RemovePlugin(string id) =>
        Call(id, static (c, a, al, e) => NativeMethods.flash_plugin_remove((Native.FlashCore*)c, a, al, e));

    /// <summary>Turns the installed plugin <paramref name="id"/> on (which also clears a stop after repeated crashes)
    /// or off (which stops its process). A <see cref="PluginsChangedEvent"/> follows. An id that is not installed throws
    /// NotFound.</summary>
    public unsafe void SetPluginEnabled(string id, bool enabled)
    {
        ArgumentNullException.ThrowIfNull(id);
        var bytes = Encoding.UTF8.GetBytes(id);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_set_enabled(lease.Raw, ptr, (nuint)bytes.Length, enabled ? 1u : 0u, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every <c>[plugins] local</c> entry in file order, with its state. It reads the core's memory only and
    /// records nothing, so it may run on any thread.</summary>
    public unsafe IReadOnlyList<InstalledPlugin> Plugins()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_plugin_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Plugins,
            sizeof(FlashPluginRecord),
            static (record, bytes, textOffset) =>
            {
                var flags = MemoryMarshal.Read<uint>(record[4..]);
                var hasV2 = record.Length >= sizeof(FlashPluginRecordV2);
                return new InstalledPlugin(
                    (PluginState)MemoryMarshal.Read<uint>(record),
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_RUNNING) != 0,
                    ListBlock.Text(record, 8, bytes, textOffset),
                    ListBlock.Text(record, 16, bytes, textOffset),
                    ListBlock.Text(record, 24, bytes, textOffset),
                    ListBlock.Text(record, 32, bytes, textOffset),
                    ListBlock.Text(record, 40, bytes, textOffset),
                    ListBlock.Text(record, 48, bytes, textOffset),
                    ListBlock.Text(record, 56, bytes, textOffset),
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_SCRIPTS) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_BOX) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_GIT) != 0,
                    hasV2 ? ListBlock.Text(record, 64, bytes, textOffset) : string.Empty,
                    hasV2 ? ListBlock.Text(record, 72, bytes, textOffset) : string.Empty,
                    hasV2 ? ListBlock.Text(record, 80, bytes, textOffset) : string.Empty,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_STORE) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_MENU_BAR) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_MENU_BAR_ON) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_INPUT_SELECTION) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_INPUT_CLIPBOARD) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_INPUT_ALLOWED) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_DEV) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_SIGN_IN) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_INSTANT) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_FLAG_WINDOW_BROWSER) != 0
                        ? WindowPreset.Browser
                        : (flags & NativeMethods.FLASH_PLUGIN_FLAG_WINDOW_STUDIO) != 0
                            ? WindowPreset.Studio
                            : WindowPreset.Default);
            });
    }
}
