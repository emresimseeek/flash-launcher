using Flash.Design;

namespace Flash.Kit.NowPlaying;

/// <summary>A BGRA image held as bytes, four per pixel, rows top to bottom with no padding.</summary>
public sealed record BgraImage(int Width, int Height, byte[] Pixels)
{
    /// <summary>Whether the size and the byte count agree.</summary>
    public bool IsValid => Width > 0 && Height > 0 && Pixels is not null && Pixels.Length == Width * Height * 4;
}

/// <summary>
/// The Media Controller's ambient backdrop: the cover, small, with its colours lifted and blurred until only
/// its mood is left. WinUI has no blur for an arbitrary image without Win2D (its composition effects are
/// described through Win2D's types), so the blur runs here on a thumbnail the size the Mac app blurs, once
/// per cover; three box passes each way come within a few percent of a Gaussian.
/// </summary>
public static class AmbientBlur
{
    /// <summary>How far the colours are pushed from grey.</summary>
    public const double Saturation = FlashTokens.Media.BackdropSaturation;

    /// <summary>The lift added to every channel, as a share of full scale.</summary>
    public const double Brightness = FlashTokens.Media.BackdropBrightness;

    private const int Passes = 3;

    // Rec. 709 luma weights, the grey the saturation moves away from.
    private const double LumaRed = 0.2126;
    private const double LumaGreen = 0.7152;
    private const double LumaBlue = 0.0722;

    /// <summary>
    /// A new image: <paramref name="source"/> saturated, lifted and blurred with a Gaussian-like spread of
    /// <paramref name="radius"/> pixels. Edges repeat their last pixel, so the borders do not darken. The
    /// source is left as it was.
    /// </summary>
    public static BgraImage Apply(BgraImage source, int radius)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (!source.IsValid)
        {
            throw new ArgumentException("the pixel count does not match the size", nameof(source));
        }
        var pixels = (byte[])source.Pixels.Clone();
        Tone(pixels);
        var box = BoxRadius(radius);
        if (box > 0)
        {
            var scratch = new byte[pixels.Length];
            for (var pass = 0; pass < Passes; pass++)
            {
                BlurRows(pixels, scratch, source.Width, source.Height, box);
                BlurColumns(scratch, pixels, source.Width, source.Height, box);
            }
        }
        return source with { Pixels = pixels };
    }

    /// <summary>The box radius whose <see cref="Passes"/> passes spread as far as a Gaussian of
    /// <paramref name="sigma"/>: three boxes of width w have variance 3(w² - 1)/12.</summary>
    public static int BoxRadius(int sigma)
    {
        if (sigma <= 0)
        {
            return 0;
        }
        var width = Math.Sqrt((12.0 * sigma * sigma / Passes) + 1);
        return Math.Max(1, (int)Math.Round((width - 1) / 2));
    }

    // Alpha is left alone: a cover is opaque, and a lifted alpha would show the panel through it.
    private static void Tone(byte[] pixels)
    {
        var lift = Brightness * byte.MaxValue;
        for (var i = 0; i < pixels.Length; i += 4)
        {
            double b = pixels[i], g = pixels[i + 1], r = pixels[i + 2];
            var luma = (LumaRed * r) + (LumaGreen * g) + (LumaBlue * b);
            pixels[i] = Channel(luma + ((b - luma) * Saturation) + lift);
            pixels[i + 1] = Channel(luma + ((g - luma) * Saturation) + lift);
            pixels[i + 2] = Channel(luma + ((r - luma) * Saturation) + lift);
        }
    }

    private static byte Channel(double value) => (byte)Math.Clamp(Math.Round(value), 0, byte.MaxValue);

    private static void BlurRows(byte[] from, byte[] to, int width, int height, int radius)
    {
        for (var y = 0; y < height; y++)
        {
            Line(from, to, new Run(y * width * 4, 4, width), radius);
        }
    }

    private static void BlurColumns(byte[] from, byte[] to, int width, int height, int radius)
    {
        for (var x = 0; x < width; x++)
        {
            Line(from, to, new Run(x * 4, width * 4, height), radius);
        }
    }

    // A running sum along one row or column, each of the four channels on its own.
    private static void Line(byte[] from, byte[] to, Run run, int radius)
    {
        var (start, stride, count) = run;
        var span = (2 * radius) + 1;
        for (var channel = 0; channel < 4; channel++)
        {
            var sum = 0;
            for (var k = -radius; k <= radius; k++)
            {
                sum += from[start + (Math.Clamp(k, 0, count - 1) * stride) + channel];
            }
            for (var i = 0; i < count; i++)
            {
                to[start + (i * stride) + channel] = (byte)((sum + radius) / span);
                var leaving = Math.Clamp(i - radius, 0, count - 1);
                var entering = Math.Clamp(i + radius + 1, 0, count - 1);
                sum += from[start + (entering * stride) + channel] - from[start + (leaving * stride) + channel];
            }
        }
    }

    // One row or column of the image: its first byte, the bytes between its pixels, and its pixel count.
    private readonly record struct Run(int Start, int Stride, int Count);
}
