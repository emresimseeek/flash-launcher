using System.Runtime.InteropServices;
using Flash.Kit.Actions;
using Flash.Kit.Support;
using Microsoft.Win32;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Security;
using Windows.Win32.System.Power;
using Windows.Win32.System.Shutdown;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// The live system calls behind the core's system commands. Built only for a normal start: a process
/// with a timing file gets the recording runner and never constructs this.
/// </summary>
internal sealed unsafe partial class Win32SystemApi(HWND owner, Func<bool> bringOwnerForward) : ISystemApi
{
    public int LockWorkStation() => PInvoke.LockWorkStation() ? 0 : Error();

    public bool IsModernStandby()
    {
        SYSTEM_POWER_CAPABILITIES caps;
        return PInvoke.GetPwrCapabilities(&caps) && caps.AoAc;
    }

    public (int Error, IDisposable? Restore) EnableShutdownPrivilege()
    {
        HANDLE token;
        if (!PInvoke.OpenProcessToken(PInvoke.GetCurrentProcess(), TOKEN_ACCESS_MASK.TOKEN_ADJUST_PRIVILEGES | TOKEN_ACCESS_MASK.TOKEN_QUERY, &token))
        {
            return (Error(), null);
        }
        LUID luid;
        fixed (char* name = "SeShutdownPrivilege")
        {
            if (!PInvoke.LookupPrivilegeValue(null, name, &luid))
            {
                var error = Error();
                _ = PInvoke.CloseHandle(token);
                return (error, null);
            }
        }
        var wanted = new TOKEN_PRIVILEGES { PrivilegeCount = 1 };
        wanted.Privileges[0] = new LUID_AND_ATTRIBUTES { Luid = luid, Attributes = TOKEN_PRIVILEGES_ATTRIBUTES.SE_PRIVILEGE_ENABLED };
        var previous = new TOKEN_PRIVILEGES();
        uint length = 0;
        var ok = PInvoke.AdjustTokenPrivileges(token, false, &wanted, (uint)sizeof(TOKEN_PRIVILEGES), &previous, &length);
        // Success can still mean the token does not hold the privilege; the last error says which.
        var last = Marshal.GetLastPInvokeError();
        if (!ok || last != 0)
        {
            _ = PInvoke.CloseHandle(token);
            return (ok ? last : Error(), null);
        }
        return (0, new PrivilegeRestore(token, previous));
    }

    public int Suspend() => PInvoke.SetSuspendState(false, false, false) ? 0 : Error();

    public int ExitWindows(uint flags, uint reason) =>
        PInvoke.ExitWindowsEx((EXIT_WINDOWS_FLAGS)flags, (SHUTDOWN_REASON)reason) ? 0 : Error();

    public void GrantOwnerForeground()
    {
        if (!bringOwnerForward())
        {
            AppLog.Info("system empty_trash owner not in front");
        }
    }

    public int EmptyRecycleBin(uint flags) => PInvoke.SHEmptyRecycleBin(owner, null, flags).Value;

    public void StartScreenSaver() =>
        _ = PInvoke.DefWindowProc(owner, PInvoke.WM_SYSCOMMAND, new WPARAM(PInvoke.SC_SCREENSAVE), new LPARAM(0));

    // The SC_MONITORPOWER value that turns the display off (1 is low power, -1 on).
    private const int MonitorOff = 2;

    public void TurnOffDisplays() =>
        _ = PInvoke.DefWindowProc(owner, PInvoke.WM_SYSCOMMAND, new WPARAM(PInvoke.SC_MONITORPOWER), new LPARAM(MonitorOff));

    public void SendMediaKey(string name)
    {
        if (!MediaKeyCodes.TryGet(name, out var vk))
        {
            return;
        }
        Span<INPUT> inputs = stackalloc INPUT[2];
        inputs[0] = KeyInput((VIRTUAL_KEY)vk, keyUp: false);
        inputs[1] = KeyInput((VIRTUAL_KEY)vk, keyUp: true);
        _ = PInvoke.SendInput(inputs, sizeof(INPUT));
    }

    public void ShowDesktop()
    {
        Span<INPUT> inputs = stackalloc INPUT[4];
        inputs[0] = KeyInput(VIRTUAL_KEY.VK_LWIN, keyUp: false);
        inputs[1] = KeyInput(VIRTUAL_KEY.VK_D, keyUp: false);
        inputs[2] = KeyInput(VIRTUAL_KEY.VK_D, keyUp: true);
        inputs[3] = KeyInput(VIRTUAL_KEY.VK_LWIN, keyUp: true);
        _ = PInvoke.SendInput(inputs, sizeof(INPUT));
    }

    public string? ToggleHiddenFiles()
    {
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", writable: true);
            if (key is null)
            {
                return "Could not update hidden files setting";
            }
            var current = key.GetValue("Hidden") is int v ? v : 2;
            key.SetValue("Hidden", current == 1 ? 2 : 1, RegistryValueKind.DWord);
            BroadcastSettingChange("ShellState");
            PInvoke.SHChangeNotify(SHCNE_ID.SHCNE_ASSOCCHANGED, SHCNF_FLAGS.SHCNF_IDLIST, null, null);
            return null;
        }
        catch (Exception e)
        {
            AppLog.Warn($"toggle hidden files failed type={e.GetType().Name}");
            return "Could not update hidden files setting";
        }
    }

    public string? ToggleDarkMode()
    {
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", writable: true);
            if (key is null)
            {
                return "Could not update appearance setting";
            }
            var currentLight = key.GetValue("AppsUseLightTheme") is int v ? v : 0;
            var next = currentLight == 0 ? 1 : 0;
            key.SetValue("AppsUseLightTheme", next, RegistryValueKind.DWord);
            key.SetValue("SystemUsesLightTheme", next, RegistryValueKind.DWord);
            BroadcastSettingChange("ImmersiveColorSet");
            return null;
        }
        catch (Exception e)
        {
            AppLog.Warn($"toggle dark mode failed type={e.GetType().Name}");
            return "Could not update appearance setting";
        }
    }

    private static INPUT KeyInput(VIRTUAL_KEY vk, bool keyUp)
    {
        var input = new INPUT { type = INPUT_TYPE.INPUT_KEYBOARD };
        input.Anonymous.ki = new KEYBDINPUT
        {
            wVk = vk,
            dwFlags = keyUp ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0,
        };
        return input;
    }

    private static void BroadcastSettingChange(string area)
    {
        fixed (char* ptr = area)
        {
            nuint result = 0;
            _ = PInvoke.SendMessageTimeout(
                HWND.HWND_BROADCAST,
                PInvoke.WM_SETTINGCHANGE,
                new WPARAM(0),
                new LPARAM((nint)ptr),
                SEND_MESSAGE_TIMEOUT_FLAGS.SMTO_ABORTIFHUNG,
                1000,
                &result);
        }
    }

    // The generated wrappers copy the system error into the interop error right after each call.
    private static int Error() => Marshal.GetLastPInvokeError();

    // Passing the previous state back as the new state restores it, as the privilege page describes.
    private sealed partial class PrivilegeRestore(HANDLE token, TOKEN_PRIVILEGES previous) : IDisposable
    {
        public void Dispose()
        {
            var state = previous;
            if (state.PrivilegeCount > 0 && !PInvoke.AdjustTokenPrivileges(token, false, &state, (uint)sizeof(TOKEN_PRIVILEGES), null, null))
            {
                AppLog.Warn($"shutdown privilege not restored error={Marshal.GetLastPInvokeError()}");
            }
            _ = PInvoke.CloseHandle(token);
        }
    }
}

/// <summary>
/// The thread the blocking system commands run on: an STA set up as the shell's pages ask, because the
/// Recycle Bin call goes through the shell and some shell extensions need a single-threaded apartment.
/// </summary>
internal sealed partial class SystemCommandWorker : IDisposable
{
    private readonly System.Collections.Concurrent.BlockingCollection<Action> _work = [];
    private readonly Thread _thread;

    public SystemCommandWorker()
    {
        _thread = new Thread(Loop) { IsBackground = true, Name = "system commands" };
        _thread.SetApartmentState(ApartmentState.STA);
        _thread.Start();
    }

    /// <summary>Queues work; false once quitting began.</summary>
    public bool Post(Action work)
    {
        try
        {
            _work.Add(work);
            return true;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }

    private unsafe void Loop()
    {
        var hr = PInvoke.CoInitializeEx(null, Windows.Win32.System.Com.COINIT.COINIT_APARTMENTTHREADED | Windows.Win32.System.Com.COINIT.COINIT_DISABLE_OLE1DDE);
        if (hr.Failed)
        {
            AppLog.Warn($"system command apartment hr=0x{hr.Value:X8}");
        }
        try
        {
            foreach (var work in _work.GetConsumingEnumerable())
            {
                try
                {
                    work();
                }
                catch (Exception e)
                {
                    AppLog.Error($"system command failed type={e.GetType().Name} hr=0x{e.HResult:X8}");
                }
            }
        }
        finally
        {
            if (hr.Succeeded)
            {
                PInvoke.CoUninitialize();
            }
        }
    }

    public void Dispose()
    {
        _work.CompleteAdding();
        // A pending Recycle Bin dialog can hold the thread; quitting does not wait for the owner's answer.
        _ = _thread.Join(TimeSpan.FromSeconds(1));
    }
}
