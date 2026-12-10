using System.Globalization;
using System.Text;

namespace Flash.Kit.Display;

/// <summary>Single BGRA32 animation frame handed to <see cref="AnimatedGifEncoder"/>.</summary>
public sealed record GifFrame(int Width, int Height, byte[] BgraPixels, int DelayCentiseconds)
{
    /// <summary>True when dimensions are positive and <see cref="BgraPixels"/> holds at least <c>Width * Height * 4</c> bytes.</summary>
    public bool IsValid =>
        Width > 0
        && Height > 0
        && BgraPixels is not null
        && (long)BgraPixels.Length >= (long)Width * Height * 4L;
}

/// <summary>
/// Pure headless C# GIF89a animated image encoder with 256-color 6x6x6 RGB + 40-step grayscale palette,
/// NETSCAPE2.0 infinite-loop extension, per-frame Graphic Control Extension delays, and variable-bit LZW compression.
/// Zero external binaries and zero reflection.
/// </summary>
public static class AnimatedGifEncoder
{
    private const int MinCodeSize = 8;
    private const int ClearCode = 1 << MinCodeSize;
    private const int EndOfInfoCode = ClearCode + 1;
    private const int MaxTableSize = 4096;

    private static readonly byte[] _globalPalette = BuildGlobalPalette();

    /// <summary>
    /// Downscales a BGRA32 frame to fit within <paramref name="maxWidth"/> and <paramref name="maxHeight"/>
    /// (defaulting to <paramref name="maxWidth"/> when unspecified) while preserving aspect ratio.
    /// </summary>
    public static GifFrame DownscaleIfNeeded(GifFrame frame, int maxWidth, int maxHeight = 0)
    {
        if (!frame.IsValid || maxWidth <= 0)
        {
            return frame;
        }

        var effectiveMaxHeight = maxHeight > 0 ? maxHeight : maxWidth;
        if (frame.Width <= maxWidth && frame.Height <= effectiveMaxHeight)
        {
            return frame;
        }

        var scale = Math.Min(maxWidth / (double)frame.Width, effectiveMaxHeight / (double)frame.Height);
        var dstW = Math.Clamp((int)Math.Round(frame.Width * scale), 1, maxWidth);
        var dstH = Math.Clamp((int)Math.Round(frame.Height * scale), 1, effectiveMaxHeight);
        var dst = new byte[dstW * dstH * 4];

        for (var y = 0; y < dstH; y++)
        {
            var srcY = Math.Min(frame.Height - 1, (int)((long)y * frame.Height / dstH));
            var srcRow = srcY * frame.Width * 4;
            var dstRow = y * dstW * 4;
            for (var x = 0; x < dstW; x++)
            {
                var srcX = Math.Min(frame.Width - 1, (int)((long)x * frame.Width / dstW));
                var sIdx = srcRow + (srcX * 4);
                var dIdx = dstRow + (x * 4);
                dst[dIdx] = frame.BgraPixels[sIdx];
                dst[dIdx + 1] = frame.BgraPixels[sIdx + 1];
                dst[dIdx + 2] = frame.BgraPixels[sIdx + 2];
                dst[dIdx + 3] = frame.BgraPixels[sIdx + 3];
            }
        }

        return new GifFrame(dstW, dstH, dst, frame.DelayCentiseconds);
    }

    /// <summary>Encodes a non-empty sequence of BGRA32 frames into a standard looping GIF89a byte array.</summary>
    public static byte[] Encode(IReadOnlyList<GifFrame> frames, int maxWidth = 960)
    {
        if (frames.Count == 0 || !frames[0].IsValid)
        {
            return [];
        }

        var first = DownscaleIfNeeded(frames[0], maxWidth);
        var width = first.Width;
        var height = first.Height;

        using var ms = new MemoryStream(width * height);

        // 1. GIF89a Header
        ms.Write(Encoding.ASCII.GetBytes("GIF89a"));

        // 2. Logical Screen Descriptor (Global Color Table = 256 colors)
        WriteUInt16LE(ms, (ushort)width);
        WriteUInt16LE(ms, (ushort)height);
        ms.WriteByte(0xF7); // Global Color Table=1, ColorRes=7 (8-bit), Sort=0, Size=7 (256 entries)
        ms.WriteByte(0x00); // Background color index
        ms.WriteByte(0x00); // Pixel aspect ratio

        // 3. Global Color Table (256 * 3 = 768 bytes)
        ms.Write(_globalPalette);

        // 4. NETSCAPE2.0 Infinite Loop Application Extension
        ms.WriteByte(0x21);
        ms.WriteByte(0xFF);
        ms.WriteByte(0x0B);
        ms.Write(Encoding.ASCII.GetBytes("NETSCAPE2.0"));
        ms.WriteByte(0x03);
        ms.WriteByte(0x01);
        WriteUInt16LE(ms, 0); // 0 = loop forever
        ms.WriteByte(0x00);

        // 5. Encode each frame
        var indices = new byte[width * height];
        for (var i = 0; i < frames.Count; i++)
        {
            var raw = frames[i];
            if (!raw.IsValid)
            {
                continue;
            }
            var frame = i == 0 ? first : FitToDimensions(raw, width, height);
            QuantizeBgraToIndices(frame.BgraPixels, indices, width * height);
            WriteGraphicControlExtension(ms, Math.Clamp(frame.DelayCentiseconds, 2, 65535));
            WriteImageDescriptor(ms, width, height);
            WriteLzwImageData(ms, indices);
        }

        // 6. GIF Trailer
        ms.WriteByte(0x3B);
        return ms.ToArray();
    }

    /// <summary>Builds a collision-free GIF output path (<c>flash-recording-YYYYMMDD-HHMMSS.gif</c>).</summary>
    public static string BuildNonOverwritingGifPath(
        string directory,
        DateTimeOffset now,
        Func<string, bool>? fileExists = null)
    {
        var exists = fileExists ?? File.Exists;
        var stem = string.Format(
            CultureInfo.InvariantCulture,
            "flash-recording-{0:yyyyMMdd-HHmmss}",
            now);
        var candidate = Path.Combine(directory, stem + ".gif");
        if (!exists(candidate))
        {
            return candidate;
        }

        for (var n = 2; n <= 10_000; n++)
        {
            candidate = Path.Combine(
                directory,
                string.Format(CultureInfo.InvariantCulture, "{0}-{1}.gif", stem, n));
            if (!exists(candidate))
            {
                return candidate;
            }
        }

        return Path.Combine(directory, string.Concat(stem, "-", Guid.NewGuid().ToString("N")[..8], ".gif"));
    }

    private static byte[] BuildGlobalPalette()
    {
        var pal = new byte[256 * 3];
        var idx = 0;
        // 0..215: 6x6x6 RGB cube
        for (var r = 0; r < 6; r++)
        {
            for (var g = 0; g < 6; g++)
            {
                for (var b = 0; b < 6; b++)
                {
                    pal[idx++] = (byte)(r * 51);
                    pal[idx++] = (byte)(g * 51);
                    pal[idx++] = (byte)(b * 51);
                }
            }
        }
        // 216..255: 40-step grayscale ramp
        for (var i = 0; i < 40; i++)
        {
            var gray = (byte)Math.Round(i * 255.0 / 39.0);
            pal[idx++] = gray;
            pal[idx++] = gray;
            pal[idx++] = gray;
        }
        return pal;
    }

    private static GifFrame FitToDimensions(GifFrame frame, int targetW, int targetH)
    {
        if (frame.Width == targetW && frame.Height == targetH)
        {
            return frame;
        }
        var dst = new byte[targetW * targetH * 4];
        for (var y = 0; y < targetH; y++)
        {
            var srcY = Math.Min(frame.Height - 1, (int)((long)y * frame.Height / targetH));
            var srcRow = srcY * frame.Width * 4;
            var dstRow = y * targetW * 4;
            for (var x = 0; x < targetW; x++)
            {
                var srcX = Math.Min(frame.Width - 1, (int)((long)x * frame.Width / targetW));
                var sIdx = srcRow + (srcX * 4);
                var dIdx = dstRow + (x * 4);
                dst[dIdx] = frame.BgraPixels[sIdx];
                dst[dIdx + 1] = frame.BgraPixels[sIdx + 1];
                dst[dIdx + 2] = frame.BgraPixels[sIdx + 2];
                dst[dIdx + 3] = frame.BgraPixels[sIdx + 3];
            }
        }
        return new GifFrame(targetW, targetH, dst, frame.DelayCentiseconds);
    }

    private static void QuantizeBgraToIndices(byte[] bgra, byte[] indices, int pixelCount)
    {
        for (var i = 0; i < pixelCount; i++)
        {
            var off = i * 4;
            var b = bgra[off];
            var g = bgra[off + 1];
            var r = bgra[off + 2];

            var max = Math.Max(r, Math.Max(g, b));
            var min = Math.Min(r, Math.Min(g, b));
            if (max - min <= 8)
            {
                var gray = (r + g + b) / 3;
                var graySlot = (gray * 39 + 127) / 255;
                indices[i] = (byte)(216 + graySlot);
            }
            else
            {
                var r6 = (r * 5 + 127) / 255;
                var g6 = (g * 5 + 127) / 255;
                var b6 = (b * 5 + 127) / 255;
                indices[i] = (byte)((r6 * 36) + (g6 * 6) + b6);
            }
        }
    }

    private static void WriteGraphicControlExtension(Stream s, int delayCentiseconds)
    {
        s.WriteByte(0x21);
        s.WriteByte(0xF9);
        s.WriteByte(0x04);
        s.WriteByte(0x04); // Disposal=1 (do not dispose), no user input, no transparency
        WriteUInt16LE(s, (ushort)delayCentiseconds);
        s.WriteByte(0x00);
        s.WriteByte(0x00);
    }

    private static void WriteImageDescriptor(Stream s, int width, int height)
    {
        s.WriteByte(0x2C);
        WriteUInt16LE(s, 0);
        WriteUInt16LE(s, 0);
        WriteUInt16LE(s, (ushort)width);
        WriteUInt16LE(s, (ushort)height);
        s.WriteByte(0x00); // No local color table, not interlaced
    }

    private static void WriteLzwImageData(Stream s, byte[] indices)
    {
        s.WriteByte(MinCodeSize);
        var writer = new GifSubBlockBitWriter(s);

        var codeSize = MinCodeSize + 1;
        var nextCode = EndOfInfoCode + 1;
        var dict = new Dictionary<int, int>(MaxTableSize);

        writer.WriteCode(ClearCode, codeSize);
        if (indices.Length == 0)
        {
            writer.WriteCode(EndOfInfoCode, codeSize);
            writer.Flush();
            s.WriteByte(0x00);
            return;
        }

        var prefix = (int)indices[0];
        for (var i = 1; i < indices.Length; i++)
        {
            var k = indices[i];
            var key = (prefix << 8) | k;
            if (dict.TryGetValue(key, out var existing))
            {
                prefix = existing;
            }
            else
            {
                writer.WriteCode(prefix, codeSize);
                if (nextCode < MaxTableSize)
                {
                    dict[key] = nextCode++;
                    if (nextCode > (1 << codeSize) && codeSize < 12)
                    {
                        codeSize++;
                    }
                }
                else
                {
                    writer.WriteCode(ClearCode, codeSize);
                    dict.Clear();
                    codeSize = MinCodeSize + 1;
                    nextCode = EndOfInfoCode + 1;
                }
                prefix = k;
            }
        }

        writer.WriteCode(prefix, codeSize);
        writer.WriteCode(EndOfInfoCode, codeSize);
        writer.Flush();
        s.WriteByte(0x00); // Sub-block terminator
    }

    private static void WriteUInt16LE(Stream s, ushort value)
    {
        s.WriteByte((byte)(value & 0xFF));
        s.WriteByte((byte)((value >> 8) & 0xFF));
    }

    private struct GifSubBlockBitWriter
    {
        private readonly Stream _stream;
        private readonly byte[] _block;
        private int _blockLen;
        private uint _bitBuffer;
        private int _bitCount;

        public GifSubBlockBitWriter(Stream stream)
        {
            _stream = stream;
            _block = new byte[255];
            _blockLen = 0;
            _bitBuffer = 0;
            _bitCount = 0;
        }

        public void WriteCode(int code, int bitWidth)
        {
            _bitBuffer |= (uint)code << _bitCount;
            _bitCount += bitWidth;
            while (_bitCount >= 8)
            {
                EmitByte((byte)(_bitBuffer & 0xFF));
                _bitBuffer >>= 8;
                _bitCount -= 8;
            }
        }

        public void Flush()
        {
            if (_bitCount > 0)
            {
                EmitByte((byte)(_bitBuffer & 0xFF));
                _bitBuffer = 0;
                _bitCount = 0;
            }
            if (_blockLen > 0)
            {
                _stream.WriteByte((byte)_blockLen);
                _stream.Write(_block, 0, _blockLen);
                _blockLen = 0;
            }
        }

        private void EmitByte(byte b)
        {
            _block[_blockLen++] = b;
            if (_blockLen == 255)
            {
                _stream.WriteByte(255);
                _stream.Write(_block, 0, 255);
                _blockLen = 0;
            }
        }
    }
}
