using Flash.Kit.NowPlaying;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Shell;

/// <summary>
/// The notification-area player's icon: a second Shell_NotifyIcon, version 4, beside Flash's own, there only
/// while a track is followed. Its glyph is the shell's stock audio icon, so it adds no asset and follows the
/// system's look; its tooltip names the track.
/// </summary>
internal sealed unsafe partial class MediaTrayIcon(HWND owner) : IDisposable
{
    // Its own identity, so Windows keeps the user's "show in taskbar" choice for it apart from Flash's icon.
    private static readonly Guid _iconId = new("5d0c6a3e-2f7b-4c1e-9a64-8f3b1d7e2c59");

    private HICON _icon;
    private string _tip = NowPlayingTray.Fallback;

    /// <summary>Whether the icon is in the notification area.</summary>
    public bool IsShown { get; private set; }

    /// <summary>Puts the icon in the notification area with <paramref name="tip"/>, or changes its tooltip;
    /// false when the shell refused.</summary>
    public bool Show(string tip)
    {
        _tip = tip;
        if (IsShown)
        {
            var change = Data(NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
            change.szTip = tip;
            return Call(NOTIFY_ICON_MESSAGE.NIM_MODIFY, ref change);
        }
        LoadGlyph();
        // An icon this GUID left behind (a crash, or a taskbar that came back for a DPI change and kept it)
        // would make the add fail; removing it first, as Flash's own icon does, makes the add start clean.
        var stale = Data(0);
        _ = Call(NOTIFY_ICON_MESSAGE.NIM_DELETE, ref stale);
        var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_MESSAGE | NOTIFY_ICON_DATA_FLAGS.NIF_ICON | NOTIFY_ICON_DATA_FLAGS.NIF_TIP
            | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        data.uCallbackMessage = OwnerWindow.MediaTrayCallbackMessage;
        data.szTip = tip;
        if (!Call(NOTIFY_ICON_MESSAGE.NIM_ADD, ref data))
        {
            return false;
        }
        var version = Data(0);
        version.uVersion = PInvoke.NOTIFYICON_VERSION_4;
        _ = Call(NOTIFY_ICON_MESSAGE.NIM_SETVERSION, ref version);
        IsShown = true;
        return true;
    }

    /// <summary>Takes the icon out of the notification area.</summary>
    public void Hide()
    {
        if (!IsShown)
        {
            return;
        }
        var data = Data(0);
        _ = Call(NOTIFY_ICON_MESSAGE.NIM_DELETE, ref data);
        IsShown = false;
    }

    /// <summary>A restarted Explorer lost every icon: one that was shown is added again.</summary>
    public bool Restore()
    {
        if (!IsShown)
        {
            return true;
        }
        IsShown = false;
        return Show(_tip);
    }

    /// <summary>The centre of the icon on the screen, in physical pixels; false when the shell does not
    /// place it (hidden in the overflow, or not added).</summary>
    public bool TryGetCentre(out int x, out int y)
    {
        x = y = 0;
        if (!IsShown)
        {
            return false;
        }
        var identifier = new NOTIFYICONIDENTIFIER { cbSize = (uint)sizeof(NOTIFYICONIDENTIFIER), hWnd = owner, guidItem = _iconId };
        if (PInvoke.Shell_NotifyIconGetRect(identifier, out var rect).Failed)
        {
            return false;
        }
        x = rect.left + ((rect.right - rect.left) / 2);
        y = rect.top + ((rect.bottom - rect.top) / 2);
        return true;
    }

    /// <inheritdoc />
    public void Dispose()
    {
        Hide();
        if (!_icon.IsNull)
        {
            _ = PInvoke.DestroyIcon(_icon);
            _icon = HICON.Null;
        }
    }

    // The stock icon is the caller's to destroy; it is loaded once and kept until the icon is disposed.
    private void LoadGlyph()
    {
        if (!_icon.IsNull)
        {
            return;
        }
        var info = new SHSTOCKICONINFO { cbSize = (uint)sizeof(SHSTOCKICONINFO) };
        if (PInvoke.SHGetStockIconInfo(SHSTOCKICONID.SIID_AUDIOFILES, SHGSI_FLAGS.SHGSI_ICON | SHGSI_FLAGS.SHGSI_SMALLICON, ref info).Succeeded)
        {
            _icon = info.hIcon;
        }
    }

    private NOTIFYICONDATAW Data(NOTIFY_ICON_DATA_FLAGS flags) => new()
    {
        cbSize = (uint)sizeof(NOTIFYICONDATAW),
        hWnd = owner,
        uFlags = flags | NOTIFY_ICON_DATA_FLAGS.NIF_GUID,
        guidItem = _iconId,
        hIcon = _icon,
    };

    private static bool Call(NOTIFY_ICON_MESSAGE message, ref NOTIFYICONDATAW data)
    {
        fixed (NOTIFYICONDATAW* p = &data)
        {
            return PInvoke.Shell_NotifyIcon(message, p);
        }
    }
}
