using System.Buffers.Binary;
using System.IO.Compression;

namespace Flash.Kit.Clipboard;

/// <summary>
/// Turns a device-independent bitmap from the clipboard into PNG bytes, the only image form the core
/// keeps. Clipboard data is not trusted, so every header field is checked against the block before a
/// pixel is read. Only the forms apps put on the clipboard for photos and screenshots are taken:
/// uncompressed 24 and 32 bits per pixel, with or without colour masks; anything else gives null.
/// </summary>
public static class DibPng
{
    private const uint BiRgb = 0;
    private const uint BiBitfields = 3;
    private static readonly byte[] _signature = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    private static readonly uint[] _crcTable = BuildCrcTable();

    /// <summary>The pixel count × 4 the conversion may hold, so a huge bitmap is never expanded.</summary>
    public const long MaxPixelBytes = 50L << 20;

    /// <summary>The PNG for <paramref name="dib"/>, or null when it is not a form this reads.</summary>
    public static byte[]? Encode(ReadOnlySpan<byte> dib)
    {
        if (dib.Length < 40)
        {
            return null;
        }
        var headerSize = BinaryPrimitives.ReadUInt32LittleEndian(dib);
        if (headerSize < 40 || headerSize > dib.Length)
        {
            return null;
        }
        var width = BinaryPrimitives.ReadInt32LittleEndian(dib[4..]);
        var rawHeight = BinaryPrimitives.ReadInt32LittleEndian(dib[8..]);
        var bits = BinaryPrimitives.ReadUInt16LittleEndian(dib[14..]);
        var compression = BinaryPrimitives.ReadUInt32LittleEndian(dib[16..]);
        var colorsUsed = BinaryPrimitives.ReadUInt32LittleEndian(dib[32..]);
        if (width <= 0 || rawHeight == 0 || rawHeight == int.MinValue || (bits != 24 && bits != 32))
        {
            return null;
        }
        var topDown = rawHeight < 0;
        var height = Math.Abs(rawHeight);
        if ((long)width * height * 4 > MaxPixelBytes)
        {
            return null;
        }
        uint red = 0x00FF0000, green = 0x0000FF00, blue = 0x000000FF, alpha = 0;
        var pixelsAt = (long)headerSize;
        if (compression == BiBitfields)
        {
            if (bits != 32)
            {
                return null;
            }
            ReadOnlySpan<byte> masks;
            if (headerSize >= 56)
            {
                // A version 4 or 5 header carries the masks inside itself, alpha included.
                masks = dib.Slice(40, 16);
                alpha = BinaryPrimitives.ReadUInt32LittleEndian(masks[12..]);
            }
            else
            {
                if (dib.Length < headerSize + 12)
                {
                    return null;
                }
                masks = dib.Slice((int)headerSize, 12);
                pixelsAt += 12;
            }
            red = BinaryPrimitives.ReadUInt32LittleEndian(masks);
            green = BinaryPrimitives.ReadUInt32LittleEndian(masks[4..]);
            blue = BinaryPrimitives.ReadUInt32LittleEndian(masks[8..]);
            if (red == 0 || green == 0 || blue == 0)
            {
                return null;
            }
        }
        else if (compression != BiRgb)
        {
            return null;
        }
        // Even 24 and 32 bits per pixel may carry a palette of that many entries before the pixels.
        if (colorsUsed > 256)
        {
            return null;
        }
        pixelsAt += colorsUsed * 4L;
        var stride = ((((long)width * bits) + 31) & ~31L) >> 3;
        if (pixelsAt + (stride * height) > dib.Length)
        {
            return null;
        }
        var rows = new byte[height * (1 + (width * 4))];
        var at = 0;
        for (var y = 0; y < height; y++)
        {
            var source = topDown ? y : height - 1 - y;
            var row = dib.Slice((int)(pixelsAt + (source * stride)), (int)stride);
            rows[at++] = 0;
            for (var x = 0; x < width; x++)
            {
                if (bits == 24)
                {
                    rows[at++] = row[(x * 3) + 2];
                    rows[at++] = row[(x * 3) + 1];
                    rows[at++] = row[x * 3];
                    rows[at++] = 0xFF;
                    continue;
                }
                var pixel = BinaryPrimitives.ReadUInt32LittleEndian(row[(x * 4)..]);
                rows[at++] = Channel(pixel, red);
                rows[at++] = Channel(pixel, green);
                rows[at++] = Channel(pixel, blue);
                rows[at++] = alpha == 0 ? (byte)0xFF : Channel(pixel, alpha);
            }
        }
        return Png(width, height, rows);
    }

    // The mask's bits, shifted down and scaled to 8 bits (masks are contiguous by the format's rule).
    private static byte Channel(uint pixel, uint mask)
    {
        var shift = System.Numerics.BitOperations.TrailingZeroCount(mask);
        var width = System.Numerics.BitOperations.PopCount(mask);
        var value = (pixel & mask) >> shift;
        if (width >= 8)
        {
            return (byte)(value >> (width - 8));
        }
        var max = (1u << width) - 1;
        return (byte)((value * 255) / max);
    }

    private static byte[] Png(int width, int height, byte[] rows)
    {
        using var output = new MemoryStream();
        output.Write(_signature);
        Span<byte> header = stackalloc byte[13];
        BinaryPrimitives.WriteInt32BigEndian(header, width);
        BinaryPrimitives.WriteInt32BigEndian(header[4..], height);
        header[8] = 8;
        header[9] = 6;
        Chunk(output, "IHDR"u8, header);
        using (var compressed = new MemoryStream())
        {
            using (var zlib = new ZLibStream(compressed, CompressionLevel.Fastest, leaveOpen: true))
            {
                zlib.Write(rows);
            }
            Chunk(output, "IDAT"u8, compressed.GetBuffer().AsSpan(0, (int)compressed.Length));
        }
        Chunk(output, "IEND"u8, []);
        return output.ToArray();
    }

    private static void Chunk(Stream output, ReadOnlySpan<byte> type, ReadOnlySpan<byte> data)
    {
        Span<byte> number = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(number, data.Length);
        output.Write(number);
        output.Write(type);
        output.Write(data);
        var crc = Crc(Crc(0xFFFFFFFF, type), data) ^ 0xFFFFFFFF;
        BinaryPrimitives.WriteUInt32BigEndian(number, crc);
        output.Write(number);
    }

    private static uint Crc(uint crc, ReadOnlySpan<byte> data)
    {
        foreach (var b in data)
        {
            crc = _crcTable[(crc ^ b) & 0xFF] ^ (crc >> 8);
        }
        return crc;
    }

    private static uint[] BuildCrcTable()
    {
        var table = new uint[256];
        for (uint n = 0; n < 256; n++)
        {
            var c = n;
            for (var k = 0; k < 8; k++)
            {
                c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
            }
            table[n] = c;
        }
        return table;
    }
}
