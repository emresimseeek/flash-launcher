using System.Runtime.InteropServices;
using Flash.Kit.Icons;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Flash.App.Platform;

/// <summary>Turns a fetched favicon (ICO, PNG, GIF, JPEG, BMP) into a PNG with the system's imaging codecs; anything
/// they cannot decode is no image.</summary>
internal sealed class WinRtFaviconTranscoder : IFaviconTranscoder
{
    // The largest side kept: a launcher row draws a favicon at a few dozen pixels.
    private const uint MaxSide = 64;

    public async Task<byte[]?> ToPngAsync(byte[] data)
    {
        try
        {
            using var input = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(input))
            {
                writer.WriteBytes(data);
                _ = await writer.StoreAsync();
                _ = writer.DetachStream();
            }
            input.Seek(0);
            var decoder = await BitmapDecoder.CreateAsync(input);
            if (decoder.PixelWidth == 0 || decoder.PixelHeight == 0)
            {
                return null;
            }
            var scale = Math.Min(1.0, MaxSide / (double)Math.Max(decoder.PixelWidth, decoder.PixelHeight));
            var transform = new BitmapTransform
            {
                ScaledWidth = Math.Max(1, (uint)Math.Round(decoder.PixelWidth * scale)),
                ScaledHeight = Math.Max(1, (uint)Math.Round(decoder.PixelHeight * scale)),
                InterpolationMode = BitmapInterpolationMode.Fant,
            };
            using var bitmap = await decoder.GetSoftwareBitmapAsync(
                BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, transform, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            using var output = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
            encoder.SetSoftwareBitmap(bitmap);
            await encoder.FlushAsync();
            var bytes = new byte[output.Size];
            using var reader = new DataReader(output.GetInputStreamAt(0));
            _ = await reader.LoadAsync((uint)output.Size);
            reader.ReadBytes(bytes);
            return bytes;
        }
        catch (Exception e) when (e is COMException or ArgumentException or InvalidOperationException)
        {
            return null;
        }
    }
}
