using System.Runtime.InteropServices;
using Flash.Kit.Files;
using Flash.Kit.Support;
using Microsoft.Win32.SafeHandles;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Storage.FileSystem;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// Device-removal notifications for removable roots, through the owner window: one handle of our own on
/// each such root, registered so the system asks before the device goes. On the ask every handle on
/// the device is closed (the watch path closes its watches before the ask returns), so the eject goes
/// ahead; a cancelled removal reopens the handle; a finished one unregisters. Registrations are made
/// and released on the UI thread, which owns the window.
/// </summary>
internal sealed unsafe partial class DeviceNotifications : IDeviceWatch
{
    private const nint BroadcastQueryGranted = 1;

    private readonly HWND _window;
    private readonly Microsoft.UI.Dispatching.DispatcherQueue _queue;
    private readonly Action _volumeArrived;
    private readonly List<Registration> _live = [];

    /// <summary>Notifications to <paramref name="window"/> (a top-level window, which also receives the
    /// volume arrival broadcasts).</summary>
    public DeviceNotifications(HWND window, Microsoft.UI.Dispatching.DispatcherQueue queue, Action volumeArrived)
    {
        _window = window;
        _queue = queue;
        _volumeArrived = volumeArrived;
    }

    public IDisposable? Register(string root, IDeviceEvents events)
    {
        var registration = new Registration(this, root, events);
        if (!_queue.TryEnqueue(registration.Open))
        {
            return null;
        }
        return registration;
    }

    /// <summary>One WM_DEVICECHANGE; returns what the window answers.</summary>
    public LRESULT? OnDeviceChange(WPARAM wParam, LPARAM lParam)
    {
        var code = (uint)wParam.Value;
        if (lParam.Value == 0)
        {
            return null;
        }
        var header = (DEV_BROADCAST_HDR*)lParam.Value;
        if (header->dbch_devicetype == DEV_BROADCAST_HDR_DEVICE_TYPE.DBT_DEVTYP_VOLUME)
        {
            if (code == PInvoke.DBT_DEVICEARRIVAL)
            {
                _volumeArrived();
            }
            return null;
        }
        if (header->dbch_devicetype != DEV_BROADCAST_HDR_DEVICE_TYPE.DBT_DEVTYP_HANDLE)
        {
            return null;
        }
        var notify = ((DEV_BROADCAST_HANDLE*)lParam.Value)->dbch_hdevnotify;
        var registration = _live.FirstOrDefault(r => r.Notify == (nint)notify.Value);
        if (registration is null)
        {
            return null;
        }
        switch (code)
        {
            case PInvoke.DBT_DEVICEQUERYREMOVE:
                registration.Events.QueryRemove();
                registration.CloseHandle();
                return new LRESULT(BroadcastQueryGranted);
            case PInvoke.DBT_DEVICEQUERYREMOVEFAILED:
                registration.Reopen();
                registration.Events.QueryRemoveFailed();
                return new LRESULT(BroadcastQueryGranted);
            case PInvoke.DBT_DEVICEREMOVEPENDING:
            case PInvoke.DBT_DEVICEREMOVECOMPLETE:
                registration.Release();
                registration.Events.RemoveComplete();
                return new LRESULT(BroadcastQueryGranted);
            default:
                return null;
        }
    }

    /// <summary>Releases every registration; on the UI thread at quit.</summary>
    public void ReleaseAll()
    {
        foreach (var registration in _live.ToList())
        {
            registration.Release();
        }
    }

    private sealed partial class Registration(DeviceNotifications owner, string root, IDeviceEvents events) : IDisposable
    {
        private SafeFileHandle? _handle;
        private bool _released;

        public IDeviceEvents Events { get; } = events;

        public nint Notify { get; private set; }

        public void Open()
        {
            if (_released)
            {
                return;
            }
            if (!OpenHandle())
            {
                return;
            }
            var filter = new DEV_BROADCAST_HANDLE
            {
                dbch_size = (uint)sizeof(DEV_BROADCAST_HANDLE),
                dbch_devicetype = (uint)DEV_BROADCAST_HDR_DEVICE_TYPE.DBT_DEVTYP_HANDLE,
                dbch_handle = (HANDLE)_handle!.DangerousGetHandle(),
            };
            var notify = PInvoke.RegisterDeviceNotification((HANDLE)owner._window.Value, &filter, REGISTER_NOTIFICATION_FLAGS.DEVICE_NOTIFY_WINDOW_HANDLE);
            if (notify.IsNull)
            {
                AppLog.Warn($"files device notification error={Marshal.GetLastPInvokeError()}");
                CloseHandle();
                return;
            }
            Notify = (nint)notify.Value;
            owner._live.Add(this);
        }

        public void Reopen()
        {
            if (!_released && _handle is null)
            {
                _ = OpenHandle();
            }
        }

        public void CloseHandle()
        {
            _handle?.Dispose();
            _handle = null;
        }

        public void Release()
        {
            _released = true;
            if (Notify != 0)
            {
                _ = PInvoke.UnregisterDeviceNotification((HDEVNOTIFY)Notify);
                Notify = 0;
            }
            CloseHandle();
            _ = owner._live.Remove(this);
        }

        public void Dispose() => _ = owner._queue.TryEnqueue(Release);

        // Access 0 with backup semantics opens a folder without reading it; the share mode lets every
        // other open, rename and delete go ahead.
        private bool OpenHandle()
        {
            _handle = PInvoke.CreateFile(FilePaths.ForWin32(root), 0, FILE_SHARE_MODE.FILE_SHARE_READ | FILE_SHARE_MODE.FILE_SHARE_WRITE | FILE_SHARE_MODE.FILE_SHARE_DELETE,
                null, FILE_CREATION_DISPOSITION.OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES.FILE_FLAG_BACKUP_SEMANTICS, null);
            if (_handle.IsInvalid)
            {
                AppLog.Warn($"files device handle error={Marshal.GetLastPInvokeError()}");
                _handle.Dispose();
                _handle = null;
                return false;
            }
            return true;
        }
    }
}
