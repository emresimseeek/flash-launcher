using Flash.Kit.Display;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT <see cref="BitmapDecoder"/> / <see cref="BitmapEncoder"/> and <see cref="Clipboard"/>
/// driver for the Scrolling Capture Stitcher HUD. Respects concealed clipboard formats, uses zero
/// hand-written P/Invoke, and zero reflection.
/// </summary>
internal sealed partial class WinRtScrollStitcherDriver : IScrollStitcherDriver
{
    private const string ConcealedFormatExclude = "ExcludeClipboardContentFromMonitorProcessing";

    /// <inheritdoc />
    public Task<ScrollFrameBuffer?> LoadImageFileAsync(string path, CancellationToken ct = default) =>
        Task.Run(() => DecodeFileInternalAsync(path, ct), ct);

    /// <inheritdoc />
    public async Task<ScrollFrameBuffer?> ReadClipboardImageAsync(CancellationToken ct = default)
    {
        try
        {
            var view = Clipboard.GetContent();
            if (view is null || view.Contains(ConcealedFormatExclude) || !view.Contains(StandardDataFormats.Bitmap))
            {
                return null;
            }

            var streamRef = await view.GetBitmapAsync().AsTask(ct).ConfigureAwait(false);
            if (streamRef is null)
            {
                return null;
            }

            using var stream = await streamRef.OpenReadAsync().AsTask(ct).ConfigureAwait(false);
            return await DecodeStreamAsync(stream, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return null;
        }
    }

    /// <inheritdoc />
    public async Task<bool> CopyPngToClipboardAsync(ScrollFrameBuffer buffer, CancellationToken ct = default)
    {
        if (!buffer.IsValid)
        {
            return false;
        }
        try
        {
            var memStream = new InMemoryRandomAccessStream();
            await EncodePngToStreamAsync(buffer, memStream, ct).ConfigureAwait(false);
            memStream.Seek(0);

            var package = new DataPackage();
            package.SetBitmap(RandomAccessStreamReference.CreateFromStream(memStream));
            Clipboard.SetContent(package);
            Clipboard.Flush();
            return true;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public Task<bool> SavePngFileAsync(ScrollFrameBuffer buffer, string outputPath, CancellationToken ct = default) =>
        Task.Run(() => SavePngInternalAsync(buffer, outputPath, ct), ct);

    private static async Task<ScrollFrameBuffer?> DecodeFileInternalAsync(string path, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
        {
            return null;
        }
        try
        {
            var file = await StorageFile.GetFileFromPathAsync(path).AsTask(ct).ConfigureAwait(false);
            using var stream = await file.OpenReadAsync().AsTask(ct).ConfigureAwait(false);
            return await DecodeStreamAsync(stream, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return null;
        }
    }

    private static async Task<ScrollFrameBuffer?> DecodeStreamAsync(IRandomAccessStream stream, CancellationToken ct)
    {
        var decoder = await BitmapDecoder.CreateAsync(stream).AsTask(ct).ConfigureAwait(false);
        var width = (int)decoder.PixelWidth;
        var height = (int)decoder.PixelHeight;
        if (width <= 0 || height <= 0 || height > ScrollStitcherEngine.MaxOutputHeight)
        {
            return null;
        }

        var provider = await decoder.GetPixelDataAsync(
            BitmapPixelFormat.Bgra8,
            BitmapAlphaMode.Straight,
            new BitmapTransform(),
            ExifOrientationMode.RespectExifOrientation,
            ColorManagementMode.DoNotColorManage).AsTask(ct).ConfigureAwait(false);

        var bytes = provider.DetachPixelData();
        var buffer = new ScrollFrameBuffer(width, height, bytes);
        return buffer.IsValid ? buffer : null;
    }

    private static async Task<bool> SavePngInternalAsync(ScrollFrameBuffer buffer, string outputPath, CancellationToken ct)
    {
        if (!buffer.IsValid)
        {
            return false;
        }
        var dir = Path.GetDirectoryName(outputPath);
        var name = Path.GetFileName(outputPath);
        if (string.IsNullOrWhiteSpace(dir) || string.IsNullOrWhiteSpace(name))
        {
            return false;
        }

        try
        {
            Directory.CreateDirectory(dir);
            var folder = await StorageFolder.GetFolderFromPathAsync(dir).AsTask(ct).ConfigureAwait(false);
            var dest = await folder
                .CreateFileAsync(name, CreationCollisionOption.FailIfExists)
                .AsTask(ct)
                .ConfigureAwait(false);
            using var stream = await dest.OpenAsync(FileAccessMode.ReadWrite).AsTask(ct).ConfigureAwait(false);
            await EncodePngToStreamAsync(buffer, stream, ct).ConfigureAwait(false);
            return true;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return false;
        }
    }

    private static async Task EncodePngToStreamAsync(
        ScrollFrameBuffer buffer,
        IRandomAccessStream stream,
        CancellationToken ct)
    {
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream).AsTask(ct).ConfigureAwait(false);
        encoder.SetPixelData(
            BitmapPixelFormat.Bgra8,
            BitmapAlphaMode.Straight,
            (uint)buffer.Width,
            (uint)buffer.Height,
            96.0,
            96.0,
            buffer.Pixels);
        await encoder.FlushAsync().AsTask(ct).ConfigureAwait(false);
    }
}
