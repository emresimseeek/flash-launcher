using System.Runtime.InteropServices;
using Flash.Kit.Paste;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Memory;

namespace Flash.App.Platform;

/// <summary>The Win32 clipboard for the clipboard thread; every call runs there, opened for its window.</summary>
internal sealed unsafe class Win32ClipboardIo(Func<HWND> window) : IClipboardIo
{
    public bool Open() => PInvoke.OpenClipboard(window());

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
        // Clipboard data is not trusted: the size comes from the block itself, never from its content.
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
        // Moveable, never zero bytes: a zero-byte moveable block reads as discarded.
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
        // The system owns the block now.
        return true;
    }

    public uint Register(string name) => PInvoke.RegisterClipboardFormat(name);

    /// <summary>The error number of the last failed call.</summary>
    public static int LastError => Marshal.GetLastPInvokeError();
}
