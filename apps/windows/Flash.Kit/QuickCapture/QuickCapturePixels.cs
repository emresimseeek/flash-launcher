using System.Numerics;
using System.Runtime.InteropServices;
using Flash.Design;
using Flash.Kit.Launcher;

namespace Flash.Kit.QuickCapture;

/// <summary>A BGRA image, 4 bytes a pixel, rows top-down with no padding.</summary>
public sealed class CaptureImage
{
    /// <summary>Bytes per pixel: blue, green, red, alpha.</summary>
    public const int BytesPerPixel = 4;

    /// <summary>Wraps <paramref name="pixels"/>; it must hold exactly <paramref name="width"/> × <paramref name="height"/> pixels.</summary>
    public CaptureImage(int width, int height, byte[] pixels)
    {
        if (width <= 0 || height <= 0 || pixels.Length != width * height * BytesPerPixel)
        {
            throw new ArgumentException("pixel buffer does not match the size", nameof(pixels));
        }
        Width = width;
        Height = height;
        Pixels = pixels;
    }

    /// <summary>The width in pixels.</summary>
    public int Width { get; }

    /// <summary>The height in pixels.</summary>
    public int Height { get; }

    /// <summary>The BGRA bytes.</summary>
    public byte[] Pixels { get; }

    /// <summary>The whole image as a rectangle.</summary>
    public PixelRect Bounds => new(0, 0, Width, Height);

    /// <summary>A deep copy.</summary>
    public CaptureImage Clone() => new(Width, Height, (byte[])Pixels.Clone());
}

/// <summary>
/// Pixel work on <see cref="CaptureImage"/> buffers: the crop, the pixelated redaction, the highlighter and
/// the composite of the drawn layer. All of it runs on plain bytes, so the image an export writes is the one
/// the tests check.
/// </summary>
public static class QuickCapturePixels
{
    /// <summary>The redaction block edge at scale 2, the Mac's Retina number.</summary>
    public const int BlurBlockSizeAtScale2 = 14;

    /// <summary>The smallest redaction block, so text never stays readable on a low-DPI screen.</summary>
    public const int BlurMinBlockSize = 6;

    /// <summary>
    /// The highlighter's stroke width over the pen's at the same thickness, the Mac's number, so a
    /// highlight covers a line of text where a pen stroke underlines it.
    /// </summary>
    public const double MarkerWidthPerThickness = 4.2;

    private const int MaxChannel = 255;

    /// <summary>The redaction block edge in image pixels at <paramref name="scale"/>.</summary>
    public static int BlurBlockSize(double scale) => Math.Max(BlurMinBlockSize, (int)Math.Round(BlurBlockSizeAtScale2 * scale / 2));

    /// <summary>
    /// Sets every alpha byte to opaque. A screen DC copy leaves alpha undefined (often 0), and an image
    /// shown or encoded with alpha 0 would be invisible.
    /// </summary>
    public static void MakeOpaque(CaptureImage image)
    {
        // One OR per pixel as a whole word, a vector at a time: the screen copy is millions of pixels and this runs
        // before the frozen frame can show. BGRA little-endian puts alpha in the top byte.
        var words = MemoryMarshal.Cast<byte, uint>(image.Pixels.AsSpan());
        var alpha = new Vector<uint>(OpaqueAlpha);
        var vectors = MemoryMarshal.Cast<uint, Vector<uint>>(words);
        for (var i = 0; i < vectors.Length; i++)
        {
            vectors[i] |= alpha;
        }
        for (var i = vectors.Length * Vector<uint>.Count; i < words.Length; i++)
        {
            words[i] |= OpaqueAlpha;
        }
    }

    private const uint OpaqueAlpha = 0xFF000000;

    /// <summary>A copy of the pixels inside <paramref name="area"/>, which must lie inside the image.</summary>
    public static CaptureImage Crop(CaptureImage source, PixelRect area)
    {
        if (area.IsEmpty || area.X < 0 || area.Y < 0 || area.Right > source.Width || area.Bottom > source.Height)
        {
            throw new ArgumentOutOfRangeException(nameof(area), "the crop is not inside the image");
        }
        var rowBytes = area.Width * CaptureImage.BytesPerPixel;
        var pixels = new byte[rowBytes * area.Height];
        for (var row = 0; row < area.Height; row++)
        {
            var from = (((area.Y + row) * source.Width) + area.X) * CaptureImage.BytesPerPixel;
            Buffer.BlockCopy(source.Pixels, from, pixels, row * rowBytes, rowBytes);
        }
        return new CaptureImage(area.Width, area.Height, pixels);
    }

    /// <summary>
    /// Replaces each <paramref name="block"/>-square cell of <paramref name="area"/> with its average colour.
    /// Averaging throws the detail away, so unlike a blur the redaction cannot be sharpened back.
    /// </summary>
    public static void Pixelate(CaptureImage image, PixelRect area, int block)
    {
        var clipped = Clip(area, image.Bounds);
        if (clipped.IsEmpty)
        {
            return;
        }
        var cell = Math.Max(1, block);
        for (var top = clipped.Y; top < clipped.Bottom; top += cell)
        {
            var bottom = Math.Min(top + cell, clipped.Bottom);
            for (var left = clipped.X; left < clipped.Right; left += cell)
            {
                var right = Math.Min(left + cell, clipped.Right);
                FillAverage(image, new PixelRect(left, top, right - left, bottom - top));
            }
        }
    }

    /// <summary>
    /// Draws a highlighter stroke: <paramref name="rgb"/> at <see cref="FlashTokens.QuickCapture.MarkerOpacity"/>
    /// over the image (source-over, the Mac's highlighter) under a round-capped band <paramref name="width"/>
    /// pixels wide along <paramref name="points"/> (image pixels). A translucent ink shows on dark and light
    /// content alike, and each pixel is tinted once however often the stroke crosses it, as one stroked path is.
    /// </summary>
    public static void Highlight(CaptureImage image, IReadOnlyList<(double X, double Y)> points, double width, uint rgb)
    {
        if (points.Count == 0)
        {
            return;
        }
        var radius = Math.Max(width, 1) / 2;
        var reach = Clip(Reach(points, radius), image.Bounds);
        if (reach.IsEmpty)
        {
            return;
        }
        // The mask covers only the stroke's reach, so a short stroke on a 4K frame stays cheap.
        var mask = new bool[reach.Width * reach.Height];
        var previous = points[0];
        for (var i = 0; i < points.Count; i++)
        {
            MarkCapsule(mask, reach, (previous, points[i]), radius);
            previous = points[i];
        }
        var alpha = (int)Math.Round(FlashTokens.QuickCapture.MarkerOpacity * MaxChannel);
        var keep = MaxChannel - alpha;
        Span<int> ink = [(int)(rgb & 0xFF) * alpha, (int)((rgb >> 8) & 0xFF) * alpha, (int)((rgb >> 16) & 0xFF) * alpha];
        var pixels = image.Pixels;
        for (var m = 0; m < mask.Length; m++)
        {
            if (!mask[m])
            {
                continue;
            }
            var at = ((((reach.Y + (m / reach.Width)) * image.Width) + reach.X + (m % reach.Width)) * CaptureImage.BytesPerPixel);
            for (var c = 0; c < 3; c++)
            {
                pixels[at + c] = (byte)(((pixels[at + c] * keep) + ink[c] + (MaxChannel / 2)) / MaxChannel);
            }
        }
    }

    /// <summary>
    /// Draws <paramref name="layer"/>, premultiplied BGRA the same size as <paramref name="image"/>, over the
    /// image (source-over). The vector shapes are rendered into such a layer, and the screenshot's own
    /// pixels are kept exactly where the layer is transparent.
    /// </summary>
    public static void CompositeOver(CaptureImage image, CaptureImage layer)
    {
        if (layer.Width != image.Width || layer.Height != image.Height)
        {
            throw new ArgumentException("the layer is not the image's size", nameof(layer));
        }
        var dst = image.Pixels;
        var src = layer.Pixels;
        for (var i = 0; i < dst.Length; i += CaptureImage.BytesPerPixel)
        {
            var alpha = src[i + 3];
            if (alpha == 0)
            {
                continue;
            }
            var keep = MaxChannel - alpha;
            for (var c = 0; c < 3; c++)
            {
                dst[i + c] = (byte)Math.Min(MaxChannel, src[i + c] + ((dst[i + c] * keep) + (MaxChannel / 2)) / MaxChannel);
            }
            dst[i + 3] = (byte)Math.Min(MaxChannel, alpha + ((dst[i + 3] * keep) + (MaxChannel / 2)) / MaxChannel);
        }
    }

    /// <summary>
    /// <paramref name="source"/> stretched to <paramref name="width"/> × <paramref name="height"/> by nearest
    /// pixel. The renderer may hand back a smaller layer than asked for (it caps a render at the GPU's
    /// texture limit); stretching it back keeps every shape where it was drawn.
    /// </summary>
    public static CaptureImage ResizeNearest(CaptureImage source, int width, int height)
    {
        if (source.Width == width && source.Height == height)
        {
            return source;
        }
        var pixels = new byte[width * height * CaptureImage.BytesPerPixel];
        for (var y = 0; y < height; y++)
        {
            var sy = Math.Min(source.Height - 1, (int)((long)y * source.Height / height));
            for (var x = 0; x < width; x++)
            {
                var sx = Math.Min(source.Width - 1, (int)((long)x * source.Width / width));
                Buffer.BlockCopy(source.Pixels, ((sy * source.Width) + sx) * CaptureImage.BytesPerPixel, pixels, ((y * width) + x) * CaptureImage.BytesPerPixel, CaptureImage.BytesPerPixel);
            }
        }
        return new CaptureImage(width, height, pixels);
    }

    /// <summary>
    /// The image as CF_DIB bytes: a 40-byte BITMAPINFOHEADER (32-bit BI_RGB, bottom-up rows) and the
    /// pixels. Paint, Office and most Win32 apps paste a DIB, not the registered PNG format.
    /// </summary>
    public static byte[] Dib(CaptureImage image)
    {
        const int headerSize = 40;
        const short planes = 1;
        const short bitsPerPixel = 32;
        var rowBytes = image.Width * CaptureImage.BytesPerPixel;
        var dib = new byte[headerSize + (rowBytes * image.Height)];
        BitConverter.GetBytes(headerSize).CopyTo(dib, 0);
        BitConverter.GetBytes(image.Width).CopyTo(dib, 4);
        BitConverter.GetBytes(image.Height).CopyTo(dib, 8);
        BitConverter.GetBytes(planes).CopyTo(dib, 12);
        BitConverter.GetBytes(bitsPerPixel).CopyTo(dib, 14);
        BitConverter.GetBytes(rowBytes * image.Height).CopyTo(dib, 20);
        for (var row = 0; row < image.Height; row++)
        {
            Buffer.BlockCopy(image.Pixels, row * rowBytes, dib, headerSize + ((image.Height - 1 - row) * rowBytes), rowBytes);
        }
        return dib;
    }

    private static PixelRect Clip(PixelRect area, PixelRect bounds)
    {
        var left = Math.Max(area.X, bounds.X);
        var top = Math.Max(area.Y, bounds.Y);
        var right = Math.Min(area.Right, bounds.Right);
        var bottom = Math.Min(area.Bottom, bounds.Bottom);
        return new PixelRect(left, top, Math.Max(0, right - left), Math.Max(0, bottom - top));
    }

    private static void FillAverage(CaptureImage image, PixelRect cell)
    {
        var pixels = image.Pixels;
        Span<long> sums = stackalloc long[CaptureImage.BytesPerPixel];
        for (var y = cell.Y; y < cell.Bottom; y++)
        {
            var at = ((y * image.Width) + cell.X) * CaptureImage.BytesPerPixel;
            for (var x = 0; x < cell.Width; x++, at += CaptureImage.BytesPerPixel)
            {
                for (var c = 0; c < CaptureImage.BytesPerPixel; c++)
                {
                    sums[c] += pixels[at + c];
                }
            }
        }
        var count = (long)cell.Width * cell.Height;
        Span<byte> average = stackalloc byte[CaptureImage.BytesPerPixel];
        for (var c = 0; c < CaptureImage.BytesPerPixel; c++)
        {
            average[c] = (byte)(sums[c] / count);
        }
        for (var y = cell.Y; y < cell.Bottom; y++)
        {
            var at = ((y * image.Width) + cell.X) * CaptureImage.BytesPerPixel;
            for (var x = 0; x < cell.Width; x++, at += CaptureImage.BytesPerPixel)
            {
                average.CopyTo(pixels.AsSpan(at, CaptureImage.BytesPerPixel));
            }
        }
    }

    private static PixelRect Reach(IReadOnlyList<(double X, double Y)> points, double radius)
    {
        var left = points.Min(p => p.X) - radius;
        var top = points.Min(p => p.Y) - radius;
        var right = points.Max(p => p.X) + radius;
        var bottom = points.Max(p => p.Y) + radius;
        var x = (int)Math.Floor(left);
        var y = (int)Math.Floor(top);
        return new PixelRect(x, y, (int)Math.Ceiling(right) - x + 1, (int)Math.Ceiling(bottom) - y + 1);
    }

    private static void MarkCapsule(bool[] mask, PixelRect reach, ((double X, double Y) A, (double X, double Y) B) segment, double radius)
    {
        var (a, b) = segment;
        var left = Math.Max(reach.X, (int)Math.Floor(Math.Min(a.X, b.X) - radius));
        var top = Math.Max(reach.Y, (int)Math.Floor(Math.Min(a.Y, b.Y) - radius));
        var right = Math.Min(reach.Right - 1, (int)Math.Ceiling(Math.Max(a.X, b.X) + radius));
        var bottom = Math.Min(reach.Bottom - 1, (int)Math.Ceiling(Math.Max(a.Y, b.Y) + radius));
        var dx = b.X - a.X;
        var dy = b.Y - a.Y;
        var lengthSquared = (dx * dx) + (dy * dy);
        var radiusSquared = radius * radius;
        for (var y = top; y <= bottom; y++)
        {
            for (var x = left; x <= right; x++)
            {
                // The pixel's centre against the segment: the nearest point on it, clamped to its ends.
                var px = x + 0.5 - a.X;
                var py = y + 0.5 - a.Y;
                var t = lengthSquared == 0 ? 0 : Math.Clamp(((px * dx) + (py * dy)) / lengthSquared, 0, 1);
                var ex = px - (t * dx);
                var ey = py - (t * dy);
                if ((ex * ex) + (ey * ey) <= radiusSquared)
                {
                    mask[((y - reach.Y) * reach.Width) + (x - reach.X)] = true;
                }
            }
        }
    }
}
