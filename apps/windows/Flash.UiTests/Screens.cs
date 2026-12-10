using System.Buffers.Binary;
using System.IO.Compression;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;

namespace Flash.UiTests;

/// <summary>
/// One copy of a screen rectangle as DWM composed it, read through GDI from the screen's device
/// context, so the pixels are what a person sees (material and all), not what the app drew.
/// </summary>
internal sealed unsafe class Screens
{
    private readonly byte[] _bgra;

    private Screens(RECT area, byte[] bgra)
    {
        Area = area;
        _bgra = bgra;
    }

    /// <summary>The captured rectangle in screen coordinates (physical pixels).</summary>
    public RECT Area { get; }

    private int Width => Area.right - Area.left;

    private int Height => Area.bottom - Area.top;

    /// <summary>Copies <paramref name="area"/> of the screen.</summary>
    public static Screens Capture(RECT area)
    {
        var width = area.right - area.left;
        var height = area.bottom - area.top;
        if (width <= 0 || height <= 0)
        {
            throw new ArgumentException("an empty rectangle", nameof(area));
        }
        var screen = PInvoke.GetDC(HWND.Null);
        if (screen.IsNull)
        {
            throw new InvalidOperationException("the screen's device context was not opened");
        }
        var memory = HDC.Null;
        var bitmap = HBITMAP.Null;
        try
        {
            memory = PInvoke.CreateCompatibleDC(screen);
            // From the screen's context, not the memory one: a memory context starts as one monochrome pixel.
            bitmap = PInvoke.CreateCompatibleBitmap(screen, width, height);
            if (memory.IsNull || bitmap.IsNull)
            {
                throw new InvalidOperationException("no memory bitmap for the capture");
            }
            var previous = PInvoke.SelectObject(memory, (HGDIOBJ)bitmap.Value);
            var copied = PInvoke.BitBlt(memory, 0, 0, width, height, screen, area.left, area.top, ROP_CODE.SRCCOPY | ROP_CODE.CAPTUREBLT);
            _ = PInvoke.SelectObject(memory, previous);
            if (!copied)
            {
                throw new InvalidOperationException("BitBlt from the screen failed");
            }
            var info = new BITMAPINFO();
            info.bmiHeader.biSize = (uint)sizeof(BITMAPINFOHEADER);
            info.bmiHeader.biWidth = width;
            // Negative: rows top-down, so row 0 is the rectangle's top edge.
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = 0;
            var bgra = new byte[width * height * 4];
            fixed (byte* p = bgra)
            {
                // The bitmap is no longer selected into a context, as the call requires.
                if (PInvoke.GetDIBits(memory, bitmap, 0, (uint)height, p, &info, DIB_USAGE.DIB_RGB_COLORS) != height)
                {
                    throw new InvalidOperationException("GetDIBits did not copy every row");
                }
            }
            return new Screens(area, bgra);
        }
        finally
        {
            if (!bitmap.IsNull)
            {
                _ = PInvoke.DeleteObject((HGDIOBJ)bitmap.Value);
            }
            if (!memory.IsNull)
            {
                _ = PInvoke.DeleteDC(memory);
            }
            _ = PInvoke.ReleaseDC(HWND.Null, screen);
        }
    }

    /// <summary>The colour at a screen point inside the capture, as 0xRRGGBB.</summary>
    public uint Rgb(int screenX, int screenY)
    {
        var x = screenX - Area.left;
        var y = screenY - Area.top;
        if (x < 0 || y < 0 || x >= Width || y >= Height)
        {
            throw new ArgumentOutOfRangeException(nameof(screenX), $"({screenX}, {screenY}) is outside the capture");
        }
        var i = ((y * Width) + x) * 4;
        return ((uint)_bgra[i + 2] << 16) | ((uint)_bgra[i + 1] << 8) | _bgra[i];
    }

    /// <summary>The darkest pixel (lowest sum of channels) inside a screen rectangle, as 0xRRGGBB.</summary>
    public uint Darkest(RECT inside) => Extreme(inside, darkest: true);

    /// <summary>The lightest pixel (highest sum of channels) inside a screen rectangle, as 0xRRGGBB.</summary>
    public uint Lightest(RECT inside) => Extreme(inside, darkest: false);

    private uint Extreme(RECT inside, bool darkest)
    {
        uint best = 0;
        var bestSum = darkest ? int.MaxValue : -1;
        for (var y = Math.Max(inside.top, Area.top); y < Math.Min(inside.bottom, Area.bottom); y++)
        {
            for (var x = Math.Max(inside.left, Area.left); x < Math.Min(inside.right, Area.right); x++)
            {
                var c = Rgb(x, y);
                var sum = (int)((c >> 16) & 0xFF) + (int)((c >> 8) & 0xFF) + (int)(c & 0xFF);
                if (darkest ? sum < bestSum : sum > bestSum)
                {
                    bestSum = sum;
                    best = c;
                }
            }
        }
        return best;
    }

    /// <summary>Writes the capture as a PNG (8-bit RGB, no filter) for the owner to look at.</summary>
    public void SavePng(string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        using var file = File.Create(path);
        file.Write([0x89, (byte)'P', (byte)'N', (byte)'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        var header = new byte[13];
        BinaryPrimitives.WriteInt32BigEndian(header, Width);
        BinaryPrimitives.WriteInt32BigEndian(header.AsSpan(4), Height);
        header[8] = 8;
        header[9] = 2;
        Chunk(file, "IHDR", header);
        using var raw = new MemoryStream();
        using (var z = new ZLibStream(raw, CompressionLevel.Fastest, leaveOpen: true))
        {
            var row = new byte[1 + (Width * 3)];
            for (var y = 0; y < Height; y++)
            {
                row[0] = 0;
                for (var x = 0; x < Width; x++)
                {
                    var i = ((y * Width) + x) * 4;
                    row[1 + (x * 3)] = _bgra[i + 2];
                    row[2 + (x * 3)] = _bgra[i + 1];
                    row[3 + (x * 3)] = _bgra[i];
                }
                z.Write(row);
            }
        }
        Chunk(file, "IDAT", raw.ToArray());
        Chunk(file, "IEND", []);
    }

    private static void Chunk(Stream output, string type, byte[] data)
    {
        Span<byte> length = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(length, data.Length);
        output.Write(length);
        var typed = new byte[4 + data.Length];
        for (var i = 0; i < 4; i++)
        {
            typed[i] = (byte)type[i];
        }
        data.CopyTo(typed, 4);
        output.Write(typed);
        Span<byte> crc = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32BigEndian(crc, Crc32(typed));
        output.Write(crc);
    }

    // The PNG chunk checksum (CRC-32, reflected polynomial 0xEDB88320), over the type and the data.
    private static uint Crc32(byte[] bytes)
    {
        var crc = 0xFFFFFFFFu;
        foreach (var b in bytes)
        {
            crc ^= b;
            for (var k = 0; k < 8; k++)
            {
                crc = (crc & 1) != 0 ? (crc >> 1) ^ 0xEDB88320u : crc >> 1;
            }
        }
        return ~crc;
    }
}
