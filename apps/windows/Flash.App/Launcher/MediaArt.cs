using Flash.Kit.NowPlaying;
using Flash.Kit.Support;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Flash.App.Launcher;

/// <summary>
/// A player's cover as the Media Controller shows it: the image itself, and a small blurred, saturated copy
/// for the backdrop. The blur runs on the CPU over a thumbnail, since Windows App SDK has no blur effect
/// without Win2D; at thumbnail size it costs a few milliseconds and runs once per track.
/// </summary>
internal static class MediaArt
{
    /// <summary>
    /// The cover decoded with its shorter side <paramref name="pixelSide"/> physical pixels, so a large cover
    /// costs no more memory than the square well shows: the well is filled edge to edge, so the shorter
    /// side is the one drawn at its size. UI thread. Null when the bytes are no image.
    /// </summary>
    public static async Task<BitmapImage?> ImageAsync(byte[] encoded, int pixelSide)
    {
        using var stream = await StreamOfAsync(encoded);
        bool wide;
        try
        {
            // The decoder reads the header only; the pixels are decoded once, by the image.
            var decoder = await BitmapDecoder.CreateAsync(stream);
            wide = decoder.PixelWidth > decoder.PixelHeight;
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"media art not decoded kind={e.GetType().Name} hr=0x{e.HResult:X8}");
            return null;
        }
        return await SourceAsync(stream, pixelSide, wide);
    }

    /// <summary>
    /// The blurred backdrop, encoded; any thread. The cover is scaled so its longer side is
    /// <paramref name="side"/> pixels, then toned and blurred with <paramref name="radius"/>. Null when the
    /// bytes are no image.
    /// </summary>
    public static async Task<InMemoryRandomAccessStream?> BackdropAsync(byte[] encoded, uint side, int radius)
    {
        try
        {
            using var source = await StreamOfAsync(encoded);
            var decoder = await BitmapDecoder.CreateAsync(source);
            var longer = Math.Max(decoder.PixelWidth, decoder.PixelHeight);
            if (longer == 0)
            {
                return null;
            }
            var scale = Math.Min(1.0, (double)side / longer);
            var width = Math.Max(1u, (uint)(decoder.PixelWidth * scale));
            var height = Math.Max(1u, (uint)(decoder.PixelHeight * scale));
            var transform = new BitmapTransform
            {
                ScaledWidth = width,
                ScaledHeight = height,
                InterpolationMode = BitmapInterpolationMode.Fant,
            };
            var pixels = await decoder.GetPixelDataAsync(
                BitmapPixelFormat.Bgra8,
                BitmapAlphaMode.Straight,
                transform,
                ExifOrientationMode.IgnoreExifOrientation,
                ColorManagementMode.DoNotColorManage);
            var blurred = AmbientBlur.Apply(new BgraImage((int)width, (int)height, pixels.DetachPixelData()), radius);

            var output = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
            encoder.SetPixelData(
                BitmapPixelFormat.Bgra8,
                BitmapAlphaMode.Straight,
                (uint)blurred.Width,
                (uint)blurred.Height,
                decoder.DpiX,
                decoder.DpiY,
                blurred.Pixels);
            await encoder.FlushAsync();
            output.Seek(0);
            return output;
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"media backdrop not drawn kind={e.GetType().Name} hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <summary>An image of an encoded stream; UI thread. With <paramref name="pixelSide"/> above 0 it is
    /// decoded that many physical pixels wide, or high when <paramref name="byHeight"/>, keeping its shape.
    /// Null when the stream is no image.</summary>
    public static async Task<BitmapImage?> SourceAsync(IRandomAccessStream stream, int pixelSide = 0, bool byHeight = false)
    {
        // Set before the source: the decode size is read when the source is.
        var image = new BitmapImage();
        if (pixelSide > 0 && byHeight)
        {
            image.DecodePixelHeight = pixelSide;
        }
        else if (pixelSide > 0)
        {
            image.DecodePixelWidth = pixelSide;
        }
        try
        {
            stream.Seek(0);
            await image.SetSourceAsync(stream);
            return image;
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"media art not decoded kind={e.GetType().Name} hr=0x{e.HResult:X8}");
            return null;
        }
    }

    private static async Task<InMemoryRandomAccessStream> StreamOfAsync(byte[] encoded)
    {
        var stream = new InMemoryRandomAccessStream();
        using (var writer = new DataWriter(stream))
        {
            writer.WriteBytes(encoded);
            _ = await writer.StoreAsync();
            // Detached, the writer leaves the stream open when it is disposed.
            _ = writer.DetachStream();
        }
        stream.Seek(0);
        return stream;
    }
}
