using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Operation code carried by <see cref="PluginHostCallEvent"/>; matches <c>FlashPluginHostOp</c>.</summary>
public enum PluginHostOp : uint
{
    /// <summary>Read frontmost application info (<c>context.frontApp</c>).</summary>
    FrontApp = (uint)FlashPluginHostOp.FrontApp,

    /// <summary>Read active browser tab (<c>context.frontTab</c>).</summary>
    FrontTab = (uint)FlashPluginHostOp.FrontTab,

    /// <summary>Read File Explorer selected file paths (<c>context.fileSelection</c>).</summary>
    FileSelection = (uint)FlashPluginHostOp.FileSelection,

    /// <summary>Export current clipboard image to a temp PNG path (<c>context.clipboardImage</c>).</summary>
    ClipboardImage = (uint)FlashPluginHostOp.ClipboardImage,

    /// <summary>List open tabs across allowed browsers (<c>browsers.tabs</c>).</summary>
    BrowserTabs = (uint)FlashPluginHostOp.BrowserTabs,

    /// <summary>Search bookmarks across allowed browsers (<c>browsers.bookmarks</c>).</summary>
    BrowserBookmarks = (uint)FlashPluginHostOp.BrowserBookmarks,

    /// <summary>List open desktop windows (<c>windows.list</c>).</summary>
    WindowsList = (uint)FlashPluginHostOp.WindowsList,

    /// <summary>Move/resize a window (<c>windows.place</c>).</summary>
    WindowsPlace = (uint)FlashPluginHostOp.WindowsPlace,

    /// <summary>Focus a window (<c>windows.focus</c>).</summary>
    WindowsFocus = (uint)FlashPluginHostOp.WindowsFocus,

    /// <summary>Read currently playing media info (<c>nowPlaying.get</c>).</summary>
    NowPlayingGet = (uint)FlashPluginHostOp.NowPlayingGet,

    /// <summary>Send a media playback command (<c>nowPlaying.command</c>).</summary>
    NowPlayingCommand = (uint)FlashPluginHostOp.NowPlayingCommand,

    /// <summary>List audio input/output devices (<c>audio.list</c>).</summary>
    AudioList = (uint)FlashPluginHostOp.AudioList,

    /// <summary>Switch default audio device (<c>audio.set</c>).</summary>
    AudioSet = (uint)FlashPluginHostOp.AudioSet,

    /// <summary>Show OS file picker (<c>files.pick</c>).</summary>
    FilesPick = (uint)FlashPluginHostOp.FilesPick,

    /// <summary>Move a verified host path to Recycle Bin (<c>files.trash</c>).</summary>
    FilesTrash = (uint)FlashPluginHostOp.FilesTrash,

    /// <summary>Open a verified target path or URL in a specific app (<c>apps.openWith</c>).</summary>
    AppsOpenWith = (uint)FlashPluginHostOp.AppsOpenWith,

    /// <summary>Show a local desktop notification (<c>notify.send</c>).</summary>
    NotifySend = (uint)FlashPluginHostOp.NotifySend,

    /// <summary>List OS reminders (<c>reminders.list</c>).</summary>
    RemindersList = (uint)FlashPluginHostOp.RemindersList,

    /// <summary>Create an OS reminder (<c>reminders.create</c>).</summary>
    RemindersCreate = (uint)FlashPluginHostOp.RemindersCreate,

    /// <summary>Search OS contacts (<c>contacts.search</c>).</summary>
    ContactsSearch = (uint)FlashPluginHostOp.ContactsSearch,

    /// <summary>Translate text via OS service (<c>util.translate</c>).</summary>
    Translate = (uint)FlashPluginHostOp.Translate,

    /// <summary>Look up word definition via OS dictionary (<c>util.define</c>).</summary>
    DefineWord = (uint)FlashPluginHostOp.DefineWord,
}

/// <summary>Reply status passed to <see cref="Core.ReplyPluginHostCall"/>; matches <c>FlashPluginHostReplyStatus</c>.</summary>
public enum PluginHostReplyStatus : uint
{
    /// <summary>Succeeded; payload holds UTF-8 JSON result.</summary>
    Ok = (uint)FlashPluginHostReplyStatus.Ok,

    /// <summary>Denied by OS permission or policy.</summary>
    Denied = (uint)FlashPluginHostReplyStatus.Denied,

    /// <summary>Target or OS service unavailable / not found.</summary>
    Unavailable = (uint)FlashPluginHostReplyStatus.Unavailable,

    /// <summary>Cancelled (for example user dismissed picker or shutdown).</summary>
    Cancelled = (uint)FlashPluginHostReplyStatus.Cancelled,

    /// <summary>Internal OS/app error.</summary>
    Error = (uint)FlashPluginHostReplyStatus.Error,
}

/// <summary>A plugin system capability requested an asynchronous OS RPC call.</summary>
public sealed record PluginHostCallEvent(
    ulong RequestId,
    PluginHostOp Op,
    string PluginId,
    string Payload) : FlashEvent;

/// <summary>Host environment snapshot handed to plugins in <c>start.env</c> and <c>envChanged</c>.</summary>
public sealed record PluginEnv(
    string Theme,
    string Locale,
    string Timezone,
    string HourCycle);

public sealed partial class Core
{
    /// <summary>Delivers the app's asynchronous reply to a pending <see cref="PluginHostCallEvent"/>.</summary>
    public unsafe void ReplyPluginHostCall(ulong requestId, PluginHostReplyStatus status, string payload = "{}")
    {
        ArgumentNullException.ThrowIfNull(payload);
        var bytes = Encoding.UTF8.GetBytes(payload);
        FlashError* error = null;
        FlashStatus callStatus;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            callStatus = NativeMethods.flash_plugin_host_reply(
                lease.Raw,
                requestId,
                (uint)status,
                bytes.Length == 0 ? null : ptr,
                (nuint)bytes.Length,
                &error);
        }
        FlashException.Check(callStatus, error);
    }

    /// <summary>Updates the host environment snapshot delivered to plugins in <c>start.env</c> and <c>envChanged</c>.</summary>
    public unsafe void SetPluginEnv(PluginEnv env)
    {
        ArgumentNullException.ThrowIfNull(env);
        var themeBytes = Encoding.UTF8.GetBytes(env.Theme ?? string.Empty);
        var localeBytes = Encoding.UTF8.GetBytes(env.Locale ?? string.Empty);
        var tzBytes = Encoding.UTF8.GetBytes(env.Timezone ?? string.Empty);
        var hcBytes = Encoding.UTF8.GetBytes(env.HourCycle ?? string.Empty);
        FlashError* error = null;
        FlashStatus callStatus;
        fixed (byte* themePtr = themeBytes)
        fixed (byte* localePtr = localeBytes)
        fixed (byte* tzPtr = tzBytes)
        fixed (byte* hcPtr = hcBytes)
        {
            var raw = new FlashPluginEnv
            {
                struct_size = (uint)sizeof(FlashPluginEnv),
                reserved = 0,
                theme = new FlashStr { ptr = themeBytes.Length == 0 ? null : themePtr, len = (nuint)themeBytes.Length },
                locale = new FlashStr { ptr = localeBytes.Length == 0 ? null : localePtr, len = (nuint)localeBytes.Length },
                timezone = new FlashStr { ptr = tzBytes.Length == 0 ? null : tzPtr, len = (nuint)tzBytes.Length },
                hour_cycle = new FlashStr { ptr = hcBytes.Length == 0 ? null : hcPtr, len = (nuint)hcBytes.Length },
            };
            using var lease = Acquire();
            callStatus = NativeMethods.flash_plugin_env_set(lease.Raw, &raw, &error);
        }
        FlashException.Check(callStatus, error);
    }

    /// <summary>Runs a declared plugin command (<c>view</c> or <c>noView</c>) with up to 3 inline argument values.</summary>
    public unsafe FlashAction RunPluginCommand(
        string pluginId,
        string commandId,
        IReadOnlyList<string>? arguments = null)
    {
        ArgumentNullException.ThrowIfNull(pluginId);
        ArgumentNullException.ThrowIfNull(commandId);
        var argCount = arguments?.Count ?? 0;
        if (argCount > 3)
        {
            throw new ArgumentOutOfRangeException(nameof(arguments), "At most 3 inline arguments are supported.");
        }

        var pidBytes = Encoding.UTF8.GetBytes(pluginId);
        var cmdBytes = Encoding.UTF8.GetBytes(commandId);
        var arg0 = argCount > 0 ? Encoding.UTF8.GetBytes(arguments![0] ?? string.Empty) : [];
        var arg1 = argCount > 1 ? Encoding.UTF8.GetBytes(arguments![1] ?? string.Empty) : [];
        var arg2 = argCount > 2 ? Encoding.UTF8.GetBytes(arguments![2] ?? string.Empty) : [];

        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus callStatus;
        fixed (byte* pidPtr = pidBytes)
        fixed (byte* cmdPtr = cmdBytes)
        fixed (byte* p0 = arg0)
        fixed (byte* p1 = arg1)
        fixed (byte* p2 = arg2)
        {
            var rawArgs = stackalloc FlashStr[3];
            rawArgs[0] = new FlashStr { ptr = arg0.Length == 0 ? null : p0, len = (nuint)arg0.Length };
            rawArgs[1] = new FlashStr { ptr = arg1.Length == 0 ? null : p1, len = (nuint)arg1.Length };
            rawArgs[2] = new FlashStr { ptr = arg2.Length == 0 ? null : p2, len = (nuint)arg2.Length };
            using var lease = Acquire();
            callStatus = NativeMethods.flash_plugin_command_run(
                lease.Raw,
                pidBytes.Length == 0 ? null : pidPtr,
                (nuint)pidBytes.Length,
                cmdBytes.Length == 0 ? null : cmdPtr,
                (nuint)cmdBytes.Length,
                argCount == 0 ? null : rawArgs,
                (nuint)argCount,
                &action,
                &error);
        }

        try
        {
            FlashException.Check(callStatus, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }
}
