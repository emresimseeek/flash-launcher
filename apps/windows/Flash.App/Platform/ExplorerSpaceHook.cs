using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.QuickLook;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// Space Quick Look's low-level keyboard hook, on a thread of its own like the other hooks so a busy UI thread
/// never delays typing. It exists only while the feature is on. Per key it reads three window classes and asks
/// <see cref="SpaceQuickLookGuard"/>; a key it takes is posted to the UI thread with the focused tab's view
/// window, and everything slow (asking File Explorer for the selection) happens there, never in the hook.
/// </summary>
internal sealed unsafe partial class ExplorerSpaceHook : IDisposable
{
    private const int ClassChars = 64;
    private const int VkShift = 0x10;
    private const int VkControl = 0x11;
    private const int VkMenu = 0x12;
    private const int VkLeftWin = 0x5B;
    private const int VkRightWin = 0x5C;

    // Set on the UI thread, read on the hook thread; each is one word.
    private static volatile bool _gameMode;
    private static volatile bool _previewOpen;
    private static volatile bool _running;
    private static Action<QuickLookDecision, nint>? _sink;

    // Only the hook thread touches these.
    private static bool _spaceHeld;
    private static bool _spaceTaken;

    private KeyboardHookThread? _thread;

    /// <summary>Whether the hook is installed.</summary>
    public bool IsRunning => _thread is not null;

    /// <summary>Whether a fullscreen game is in front (the hook then takes nothing).</summary>
    public static bool GameMode
    {
        set => _gameMode = value;
    }

    /// <summary>Whether the preview is open (Space and Esc then close it).</summary>
    public static bool PreviewOpen
    {
        set => _previewOpen = value;
    }

    /// <summary>Installs the hook; <paramref name="sink"/> runs on the hook thread and must only post.</summary>
    public void Start(Action<QuickLookDecision, nint> sink)
    {
        if (_thread is not null)
        {
            return;
        }
        _sink = sink;
        _spaceHeld = false;
        _spaceTaken = false;
        _running = true;
        _thread = KeyboardHookThread.Start("space quick look hook", &LowLevelKeyboardProc);
        if (_thread is null)
        {
            _running = false;
            AppLog.Warn("space quick look hook not started");
        }
    }

    /// <summary>Removes the hook.</summary>
    public void Stop()
    {
        _running = false;
        _thread?.Dispose();
        _thread = null;
        _sink = null;
    }

    public void Dispose() => Stop();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT LowLevelKeyboardProc(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0 && _running)
        {
            try
            {
                if (Handle((KBDLLHOOKSTRUCT*)lParam.Value))
                {
                    return new LRESULT(1);
                }
            }
            catch (Exception)
            {
                // Nothing may cross back into the system's call; the key goes on.
            }
        }
        return PInvoke.CallNextHookEx(HHOOK.Null, code, wParam, lParam);
    }

    // True when the key is taken.
    private static bool Handle(KBDLLHOOKSTRUCT* info)
    {
        var vk = (int)info->vkCode;
        var isUp = (info->flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_UP) != 0;
        var isRepeat = false;
        if (vk == SpaceQuickLookGuard.Space)
        {
            if (isUp)
            {
                _spaceHeld = false;
                if (_spaceTaken)
                {
                    // The release of a taken press is taken too, so File Explorer never sees half a key.
                    _spaceTaken = false;
                    return true;
                }
                return false;
            }
            isRepeat = _spaceHeld;
            _spaceHeld = true;
        }
        else if (!_previewOpen)
        {
            // With no preview open only Space matters; every other key leaves at once.
            return false;
        }
        var key = new QuickLookKey(
            vk,
            isUp,
            (info->flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_INJECTED) != 0,
            Held(VkShift) || Held(VkControl) || Held(VkMenu) || Held(VkLeftWin) || Held(VkRightWin),
            isRepeat);
        var (focus, defView) = ReadFocus();
        var decision = SpaceQuickLookGuard.Decide(key, focus, enabled: true, _gameMode, _previewOpen);
        if (decision == QuickLookDecision.Pass)
        {
            return isRepeat && _spaceTaken;
        }
        _sink?.Invoke(decision, defView);
        var taken = decision is QuickLookDecision.Open or QuickLookDecision.Close;
        if (taken && vk == SpaceQuickLookGuard.Space)
        {
            _spaceTaken = true;
        }
        return taken;
    }

    private static bool Held(int vk) => (PInvoke.GetAsyncKeyState(vk) & 0x8000) != 0;

    private static (ExplorerFocus Focus, nint DefView) ReadFocus()
    {
        var front = PInvoke.GetForegroundWindow();
        if (front.IsNull)
        {
            return (default, 0);
        }
        var frontClass = ClassOf(front);
        if (!SpaceQuickLookGuard.IsExplorerFrame(frontClass))
        {
            return (new ExplorerFocus(frontClass, "", ""), 0);
        }
        var thread = PInvoke.GetWindowThreadProcessId(front, null);
        var gui = new GUITHREADINFO { cbSize = (uint)sizeof(GUITHREADINFO) };
        if (thread == 0 || !PInvoke.GetGUIThreadInfo(thread, ref gui) || gui.hwndFocus.IsNull)
        {
            return (new ExplorerFocus(frontClass, "", ""), 0);
        }
        var parent = PInvoke.GetParent(gui.hwndFocus);
        return (new ExplorerFocus(frontClass, ClassOf(gui.hwndFocus), parent.IsNull ? "" : ClassOf(parent)), (nint)parent.Value);
    }

    private static string ClassOf(HWND window)
    {
        var buffer = stackalloc char[ClassChars];
        var length = PInvoke.GetClassName(window, buffer, ClassChars);
        return length > 0 ? new string(buffer, 0, length) : "";
    }
}
