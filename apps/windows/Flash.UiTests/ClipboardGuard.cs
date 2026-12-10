using System.Collections.Concurrent;
using System.Text;
using Flash.Kit.Paste;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Memory;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.UiTests;

/// <summary>
/// The test's own clipboard access: a hidden window on its own thread that keeps pumping messages, so
/// another app that empties the clipboard while this window owns it is never held up, and every
/// clipboard call runs on the window's thread.
/// </summary>
internal sealed unsafe class TestClipboard : IClipboardIo, IDisposable
{
    private readonly BlockingCollection<Action> _jobs = [];
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _created = new();
    private HWND _window;

    public TestClipboard()
    {
        _thread = new Thread(Run) { IsBackground = true, Name = "test clipboard" };
        _thread.SetApartmentState(ApartmentState.STA);
        _thread.Start();
        if (!_created.Wait(TimeSpan.FromSeconds(5)) || _window.IsNull)
        {
            throw new InvalidOperationException("the test clipboard window was not created");
        }
        Ids = Invoke(() => ClipFormats.Register(this));
    }

    /// <summary>The registered marker and own format ids.</summary>
    public ClipFormats Ids { get; }

    /// <summary>Runs <paramref name="job"/> on the window's thread and returns its result.</summary>
    public T Invoke<T>(Func<T> job)
    {
        T result = default!;
        Exception? failure = null;
        using var done = new ManualResetEventSlim();
        _jobs.Add(() =>
        {
            try
            {
                result = job();
            }
            catch (Exception e)
            {
                failure = e;
            }
            finally
            {
                done.Set();
            }
        });
        if (!done.Wait(TimeSpan.FromSeconds(10)))
        {
            throw new TimeoutException("the test clipboard thread did not answer within 10 s");
        }
        return failure is null ? result : throw new InvalidOperationException("a test clipboard job failed", failure);
    }

    /// <summary>Opens with the same retries as Flash's writer (10 tries, 20 ms apart); false when another app keeps it open.</summary>
    public bool OpenWithRetries()
    {
        for (var i = 0; i < 10; i++)
        {
            if (Open())
            {
                return true;
            }
            Thread.Sleep(20);
        }
        return false;
    }

    /// <summary>Writes one text copy; with <paramref name="markers"/> each id gets a zero DWORD.</summary>
    public void WriteText(string text, params uint[] markers) => Invoke(() =>
    {
        Assert.True(OpenWithRetries(), "the test could not open the clipboard");
        try
        {
            Assert.True(Empty(), "the test could not empty the clipboard");
            var bytes = Encoding.Unicode.GetBytes(text + "\0");
            Assert.True(Put(StandardFormats.UnicodeText, bytes), "the test could not write its text");
            foreach (var marker in markers)
            {
                Assert.True(Put(marker, ClipFormats.Dword(0)), "the test could not write a marker");
            }
        }
        finally
        {
            Close();
        }
        return true;
    });

    /// <summary>A test copy kept out of cloud sync: it still enters the local history and Flash's.</summary>
    public void WriteTestText(string text) => WriteText(text, Ids.Cloud);

    /// <summary>The clipboard's Unicode text, or null.</summary>
    public string? ReadText() => Invoke(() =>
    {
        if (!OpenWithRetries())
        {
            return null;
        }
        try
        {
            if (Read(StandardFormats.UnicodeText, ClipboardSnapshot.MaxBytes, out var data) != FormatRead.Read)
            {
                return null;
            }
            return Encoding.Unicode.GetString(data).Split('\0')[0];
        }
        finally
        {
            Close();
        }
    });

    public bool Open() => PInvoke.OpenClipboard(_window);

    public void Close() => _ = PInvoke.CloseClipboard();

    public uint Sequence() => PInvoke.GetClipboardSequenceNumber();

    public bool Has(uint format) => PInvoke.IsClipboardFormatAvailable(format);

    public IReadOnlyList<uint> Formats()
    {
        var formats = new List<uint>();
        uint format = 0;
        while ((format = PInvoke.EnumClipboardFormats(format)) != 0)
        {
            formats.Add(format);
        }
        return formats;
    }

    public bool OwnerHung()
    {
        var owner = PInvoke.GetClipboardOwner();
        return !owner.IsNull && PInvoke.IsHungAppWindow(owner);
    }

    public FormatRead Read(uint format, long budget, out byte[] data)
    {
        data = [];
        // Clipboard data is not trusted: the size comes from the block, never from its content.
        var handle = (HGLOBAL)(nint)PInvoke.GetClipboardData(format).Value;
        if (handle.IsNull)
        {
            return FormatRead.Missing;
        }
        var size = (long)PInvoke.GlobalSize(handle);
        if (size == 0)
        {
            return FormatRead.Missing;
        }
        if (size > budget)
        {
            return FormatRead.TooBig;
        }
        var source = PInvoke.GlobalLock(handle);
        if (source is null)
        {
            return FormatRead.Missing;
        }
        try
        {
            data = new ReadOnlySpan<byte>(source, (int)size).ToArray();
        }
        finally
        {
            _ = PInvoke.GlobalUnlock(handle);
        }
        return FormatRead.Read;
    }

    public bool Empty() => PInvoke.EmptyClipboard();

    public bool Put(uint format, ReadOnlySpan<byte> data)
    {
        // Moveable and never zero bytes: a zero-byte moveable block reads as discarded.
        var block = PInvoke.GlobalAlloc(GLOBAL_ALLOC_FLAGS.GMEM_MOVEABLE, (nuint)Math.Max(1, data.Length));
        if (block.IsNull)
        {
            return false;
        }
        var target = PInvoke.GlobalLock(block);
        if (target is null)
        {
            _ = PInvoke.GlobalFree(block);
            return false;
        }
        data.CopyTo(new Span<byte>(target, data.Length));
        _ = PInvoke.GlobalUnlock(block);
        if (PInvoke.SetClipboardData(format, (HANDLE)(nint)block.Value).IsNull)
        {
            _ = PInvoke.GlobalFree(block);
            return false;
        }
        return true;
    }

    public uint Register(string name) => PInvoke.RegisterClipboardFormat(name);

    private void Run()
    {
        // A plain static control, never shown: SetClipboardData needs a window to own the clipboard.
        fixed (char* cls = "STATIC")
        fixed (char* title = "Flash test clipboard")
        {
            _window = PInvoke.CreateWindowEx(0, cls, title, WINDOW_STYLE.WS_OVERLAPPED, 0, 0, 0, 0, HWND.Null, HMENU.Null, HINSTANCE.Null, null);
        }
        _created.Set();
        if (_window.IsNull)
        {
            return;
        }
        MSG msg;
        while (!_jobs.IsCompleted)
        {
            while (PInvoke.PeekMessage(&msg, HWND.Null, 0, 0, PEEK_MESSAGE_REMOVE_TYPE.PM_REMOVE))
            {
                _ = PInvoke.DispatchMessage(&msg);
            }
            // A short wait, so a message sent to the window waits at most this long.
            if (_jobs.TryTake(out var job, 5))
            {
                job();
            }
        }
        _ = PInvoke.DestroyWindow(_window);
    }

    public void Dispose()
    {
        _jobs.CompleteAdding();
        _ = _thread.Join(TimeSpan.FromSeconds(5));
        _jobs.Dispose();
        _created.Dispose();
    }
}

/// <summary>
/// Saves the owner's clipboard before the first step that writes it and puts it back after every Flash
/// process the run started is gone, with the same save rule Flash uses for its own temporary pastes.
/// A clipboard a password manager marked private is neither saved nor written back, so the manager's
/// own timed clear still finds its copy.
/// </summary>
internal sealed class ClipboardGuard
{
    private readonly TestClipboard _clipboard;
    private ClipboardSnapshot? _saved;
    private bool _skipped;
    private uint _sequence;

    private ClipboardGuard(TestClipboard clipboard) => _clipboard = clipboard;

    /// <summary>Takes the save; fails before any step when the clipboard cannot be saved.</summary>
    public static ClipboardGuard Save(TestClipboard clipboard)
    {
        var guard = new ClipboardGuard(clipboard);
        var reason = clipboard.Invoke(() =>
        {
            if (!clipboard.OpenWithRetries())
            {
                return "Another app is holding the clipboard open; close it and run again";
            }
            try
            {
                var clock = System.Diagnostics.Stopwatch.StartNew();
                guard._saved = ClipboardSnapshot.Take(clipboard, clipboard.Ids, () => clock.Elapsed, out var why);
                if (guard._saved is null)
                {
                    return $"the clipboard cannot be saved for the run ({why}); copy some plain text and run again";
                }
                guard._skipped = guard._saved.Marked;
                guard._sequence = clipboard.Sequence();
                return null;
            }
            finally
            {
                clipboard.Close();
            }
        });
        Assert.True(reason is null, reason);
        return guard;
    }

    /// <summary>Whether the save was left alone because a password manager marked it.</summary>
    public bool Skipped => _skipped;

    /// <summary>Puts the saved clipboard back; call only once every Flash process of the run has ended.</summary>
    public string Restore()
    {
        if (_saved is null || _skipped)
        {
            return "clipboard=left";
        }
        // Nothing wrote the clipboard since the save: the owner's copy is still the original.
        if (_clipboard.Invoke(_clipboard.Sequence) == _sequence)
        {
            return "clipboard=untouched";
        }
        var saved = _saved;
        var ok = _clipboard.Invoke(() =>
        {
            if (!_clipboard.OpenWithRetries())
            {
                return false;
            }
            try
            {
                if (!_clipboard.Empty())
                {
                    return false;
                }
                var all = true;
                foreach (var format in saved.Formats)
                {
                    all &= _clipboard.Put(format.Format, format.Data);
                }
                return all;
            }
            finally
            {
                _clipboard.Close();
            }
        });
        return ok ? "clipboard=restored" : "clipboard=not_restored";
    }
}
