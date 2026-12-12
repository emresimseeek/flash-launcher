using Flash.Kit.Shell;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Controls;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Shell;

/// <summary>The notification-area icon over Shell_NotifyIcon, version 4, owned by the hidden owner window.</summary>
internal sealed unsafe partial class TrayIcon(HWND owner) : ITrayShell, IDisposable
{
    // The icon's identity: Windows keeps the user's "show in taskbar" choice per GUID.
    private static readonly Guid _iconId = new("b72cee4a-7c3e-48a3-aba6-3e319761ae48");

    private HICON _icon;

    /// <summary>The HRESULT of the last glyph load, for the timing line.</summary>
    public int LastLoad { get; private set; }

    /// <inheritdoc />
    public void LoadGlyph(TrayGlyph glyph)
    {
        var file = Path.Combine(AppContext.BaseDirectory, "Assets",
            glyph == TrayGlyph.ForLightTaskbar ? "tray-light-taskbar.ico" : "tray-dark-taskbar.ico");
        HICON icon;
        HRESULT hr;
        try
        {
            fixed (char* name = file)
            {
                hr = PInvoke.LoadIconMetric(HINSTANCE.Null, name, _LI_METRIC.LIM_SMALL, &icon);
            }
        }
        catch (EntryPointNotFoundException)
        {
            // comctl32 before version 6 lacks the export; the icon then has no glyph.
            LastLoad = unchecked((int)0x8007007F);
            return;
        }
        LastLoad = hr.Value;
        if (hr.Failed)
        {
            return;
        }
        Free();
        _icon = icon;
    }

    /// <inheritdoc />
    public int Add()
    {
        var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_MESSAGE | NOTIFY_ICON_DATA_FLAGS.NIF_ICON | NOTIFY_ICON_DATA_FLAGS.NIF_TIP
            | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        data.uCallbackMessage = OwnerWindow.TrayCallbackMessage;
        data.szTip = "Flash";
        return Call(NOTIFY_ICON_MESSAGE.NIM_ADD, ref data);
    }

    /// <inheritdoc />
    public int SetVersion()
    {
        var data = Data(0);
        data.uVersion = PInvoke.NOTIFYICON_VERSION_4;
        return Call(NOTIFY_ICON_MESSAGE.NIM_SETVERSION, ref data);
    }

    /// <inheritdoc />
    public int UpdateGlyph()
    {
        var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_ICON);
        return Call(NOTIFY_ICON_MESSAGE.NIM_MODIFY, ref data);
    }

    /// <summary>NIM_MODIFY with a new standard tooltip (cut to the 127 characters szTip holds); returns 0, or 1
    /// when the shell refused it.</summary>
    public int SetTip(string tip)
    {
        var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        data.szTip = tip.Length > 127 ? tip[..127] : tip;
        return Call(NOTIFY_ICON_MESSAGE.NIM_MODIFY, ref data);
    }

    /// <inheritdoc />
    public int Delete()
    {
        var data = Data(0);
        return Call(NOTIFY_ICON_MESSAGE.NIM_DELETE, ref data);
    }

    /// <inheritdoc />
    public void Dispose() => Free();

    // With a GUID identity every call names it and sets NIF_GUID.
    private NOTIFYICONDATAW Data(NOTIFY_ICON_DATA_FLAGS flags) => new()
    {
        cbSize = (uint)sizeof(NOTIFYICONDATAW),
        hWnd = owner,
        uFlags = flags | NOTIFY_ICON_DATA_FLAGS.NIF_GUID,
        guidItem = _iconId,
        hIcon = _icon,
    };

    // 1 means failed: the call reports only success or failure and its import does not keep the last
    // error, so any number read after it would belong to an earlier call.
    private static int Call(NOTIFY_ICON_MESSAGE message, ref NOTIFYICONDATAW data)
    {
        fixed (NOTIFYICONDATAW* p = &data)
        {
            return PInvoke.Shell_NotifyIcon(message, p) ? 0 : 1;
        }
    }

    private void Free()
    {
        if (!_icon.IsNull)
        {
            _ = PInvoke.DestroyIcon(_icon);
            _icon = HICON.Null;
        }
    }
}
