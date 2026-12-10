using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.UiTests;

/// <summary>
/// A low-level keyboard hook on its own thread (the hook runs on the installing thread, which must pump
/// messages) that swallows every F11 while it is installed, to see whether a registered hotkey still fires.
/// </summary>
internal sealed unsafe class F11Swallower : IDisposable
{
    private static int _swallowed;
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _ready = new();
    private uint _threadId;
    private bool _installed;

    public F11Swallower()
    {
        _thread = new Thread(Run) { IsBackground = true, Name = "keyboard hook" };
        _thread.Start();
        if (!_ready.Wait(TimeSpan.FromSeconds(5)) || !_installed)
        {
            throw new InvalidOperationException("the keyboard hook was not installed");
        }
    }

    /// <summary>F11 key events swallowed so far.</summary>
    public static int Swallowed => Volatile.Read(ref _swallowed);

    private void Run()
    {
        _threadId = PInvoke.GetCurrentThreadId();
        var hook = PInvoke.SetWindowsHookEx(WINDOWS_HOOK_ID.WH_KEYBOARD_LL, &Proc, PInvoke.GetModuleHandle((PCWSTR)null), 0);
        _installed = !hook.IsNull;
        _ready.Set();
        if (!_installed)
        {
            return;
        }
        MSG msg;
        while (PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
        {
            _ = PInvoke.TranslateMessage(&msg);
            _ = PInvoke.DispatchMessage(&msg);
        }
        _ = PInvoke.UnhookWindowsHookEx(hook);
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static LRESULT Proc(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0 && ((KBDLLHOOKSTRUCT*)lParam.Value)->vkCode == (uint)VIRTUAL_KEY.VK_F11)
        {
            Interlocked.Increment(ref _swallowed);
            return (LRESULT)1;
        }
        return PInvoke.CallNextHookEx(HHOOK.Null, code, wParam, lParam);
    }

    public void Dispose()
    {
        if (_threadId != 0)
        {
            _ = PInvoke.PostThreadMessage(_threadId, PInvoke.WM_QUIT, default, default);
            _ = _thread.Join(TimeSpan.FromSeconds(5));
        }
        _ready.Dispose();
    }
}

/// <summary>
/// A window the test owns, on its own thread with its own message loop: a top-level edit control, so
/// the window and its focused element are one, and focus can be compared before and after Flash.
/// </summary>
internal sealed unsafe class TestWindow : IDisposable
{
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _created = new();
    private uint _threadId;
    private bool _disposed;

    private TestWindow(int x, int y, int width, int height, bool popup, int editStyle = 0)
    {
        _thread = new Thread(() => Run(x, y, width, height, popup, editStyle)) { IsBackground = true, Name = "test window" };
        _thread.SetApartmentState(ApartmentState.STA);
        _thread.Start();
        if (!_created.Wait(TimeSpan.FromSeconds(5)) || Handle.IsNull)
        {
            throw new InvalidOperationException("the test window was not created");
        }
    }

    /// <summary>The window handle.</summary>
    public HWND Handle { get; private set; }

    private readonly System.Collections.Concurrent.ConcurrentQueue<long> _keyDowns = new();

    /// <summary>The key-down messages received and not yet taken.</summary>
    public int KeyDownCount => _keyDowns.Count;

    /// <summary>Takes the clock readings of the key-down messages the window received so far.</summary>
    public List<long> TakeKeyDowns()
    {
        var taken = new List<long>();
        while (_keyDowns.TryDequeue(out var stamp))
        {
            taken.Add(stamp);
        }
        return taken;
    }

    /// <summary>Empties the edit, so a single-line edit always has room for the next text.</summary>
    public void Clear()
    {
        fixed (char* empty = "")
        {
            _ = PInvoke.SetWindowText(Handle, empty);
        }
    }

    /// <summary>The edit's text (a message to this process's own window thread, which keeps pumping).</summary>
    public string Text()
    {
        var length = PInvoke.GetWindowTextLength(Handle);
        if (length <= 0)
        {
            return "";
        }
        var buffer = new char[length + 1];
        fixed (char* p = buffer)
        {
            var copied = PInvoke.GetWindowText(Handle, p, buffer.Length);
            return new string(p, 0, Math.Max(0, copied));
        }
    }

    /// <summary>A small edit window near the top-left of the primary monitor.</summary>
    public static TestWindow Edit() => new(PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, popup: false);

    /// <summary>A multiline edit, so a pasted line break stays in its text; Enter starts a new line.</summary>
    public static TestWindow MultiLine() => new(PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, popup: false,
        PInvoke.ES_MULTILINE | PInvoke.ES_AUTOVSCROLL | PInvoke.ES_WANTRETURN);

    /// <summary>A single-line password edit: UI Automation reports it as a password field.</summary>
    public static TestWindow Password() => new(PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, PInvoke.CW_USEDEFAULT, popup: false, PInvoke.ES_PASSWORD);

    /// <summary>
    /// A borderless window covering the given rectangle, painted black. The panel's shadow darkens what
    /// is behind it (measured 2 levels on near-black, 7 on mid grey, 17 on an edit window's white), and
    /// it cannot darken black, so beside the panel any lighter pixel is something drawn, whatever the
    /// theme. The system colours (an edit window's fill, the window-frame colour) differ by theme and
    /// scheme, so neither is used.
    /// </summary>
    public static TestWindow Covering(int x, int y, int width, int height) => new(x, y, width, height, popup: true);

    /// <summary>
    /// Brings this window to the front. The test process did not receive the last input, so one empty
    /// mouse event is sent first: Windows lets the process that sent the last input set the foreground.
    /// </summary>
    public bool BringToFront()
    {
        Span<INPUT> nudge = [new INPUT { type = INPUT_TYPE.INPUT_MOUSE, Anonymous = new() { mi = new MOUSEINPUT { dwFlags = MOUSE_EVENT_FLAGS.MOUSEEVENTF_MOVE } } }];
        fixed (INPUT* p = nudge)
        {
            _ = PInvoke.SendInput(1, p, sizeof(INPUT));
        }
        _ = PInvoke.SetForegroundWindow(Handle);
        var until = DateTime.UtcNow + TimeSpan.FromSeconds(2);
        while (DateTime.UtcNow < until)
        {
            if (PInvoke.GetForegroundWindow() == Handle)
            {
                return true;
            }
            Thread.Sleep(5);
        }
        return false;
    }

    private void Run(int x, int y, int width, int height, bool popup, int editStyle)
    {
        _threadId = PInvoke.GetCurrentThreadId();
        // The edit styles share the window style's low word; they are fixed once the window exists.
        var style = popup ? WINDOW_STYLE.WS_POPUP | WINDOW_STYLE.WS_VISIBLE : WINDOW_STYLE.WS_OVERLAPPEDWINDOW | WINDOW_STYLE.WS_VISIBLE | (WINDOW_STYLE)(uint)editStyle;
        if (popup)
        {
            RegisterBlackClass();
        }
        fixed (char* cls = popup ? BlackClass : "EDIT")
        fixed (char* title = "Flash test window")
        {
            Handle = PInvoke.CreateWindowEx(0, cls, title, style, x, y, width, height, HWND.Null, HMENU.Null, HINSTANCE.Null, null);
        }
        _created.Set();
        if (Handle.IsNull)
        {
            return;
        }
        MSG msg;
        while (PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
        {
            // Stamped as the message leaves the queue: the delay a key watcher could add to typing.
            if (msg.message == PInvoke.WM_KEYDOWN && msg.hwnd == Handle)
            {
                _keyDowns.Enqueue(System.Diagnostics.Stopwatch.GetTimestamp());
            }
            _ = PInvoke.TranslateMessage(&msg);
            _ = PInvoke.DispatchMessage(&msg);
        }
        _ = PInvoke.DestroyWindow(Handle);
    }

    private const string BlackClass = "FlashTestBlack";

    // Registered once per process; a second registration fails with "class already exists", which is fine.
    private static void RegisterBlackClass()
    {
        fixed (char* name = BlackClass)
        {
            var cls = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &PlainWindowProc,
                hInstance = (HINSTANCE)PInvoke.GetModuleHandle((PCWSTR)null).Value,
                hbrBackground = (Windows.Win32.Graphics.Gdi.HBRUSH)PInvoke.GetStockObject(Windows.Win32.Graphics.Gdi.GET_STOCK_OBJECT_FLAGS.BLACK_BRUSH).Value,
                lpszClassName = name,
            };
            _ = PInvoke.RegisterClassEx(&cls);
        }
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static LRESULT PlainWindowProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam) => PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);

    /// <summary>Ends the loop; the window is destroyed on its own thread.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        if (_threadId != 0)
        {
            _ = PInvoke.PostThreadMessage(_threadId, PInvoke.WM_QUIT, default, default);
            _ = _thread.Join(TimeSpan.FromSeconds(5));
        }
        _created.Dispose();
    }
}
