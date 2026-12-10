using Flash.Kit.Support;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Data.Pdf;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Flash.App.Launcher;

/// <summary>
/// One PDF loaded with the system's PDF renderer from bytes in memory, so the file on disk is never held open
/// and the studio can overwrite its working copy after every edit.
/// </summary>
internal sealed partial class PdfPageRenderer : IDisposable
{
    private readonly PdfDocument _document;
    private readonly InMemoryRandomAccessStream _source;

    private PdfPageRenderer(PdfDocument document, InMemoryRandomAccessStream source)
    {
        _document = document;
        _source = source;
    }

    /// <summary>The number of pages.</summary>
    public int PageCount => (int)_document.PageCount;

    /// <summary>Loads <paramref name="bytes"/>; null when the renderer cannot read them (damaged or locked).</summary>
    public static async Task<PdfPageRenderer?> LoadAsync(byte[] bytes)
    {
        var stream = new InMemoryRandomAccessStream();
        try
        {
            using (var writer = new DataWriter(stream))
            {
                writer.WriteBytes(bytes);
                _ = await writer.StoreAsync();
                _ = writer.DetachStream();
            }
            stream.Seek(0);
            var document = await PdfDocument.LoadFromStreamAsync(stream);
            return new PdfPageRenderer(document, stream);
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            // A password-protected or damaged file is refused here; the studio says so instead of showing it.
            AppLog.Info($"pdf studio load failed kind={e.GetType().Name}");
            stream.Dispose();
            return null;
        }
    }

    /// <summary>The page's size in device-independent pixels, as the renderer lays it out (after its rotation).</summary>
    public Windows.Foundation.Size PageSize(int page)
    {
        using var pdfPage = _document.GetPage((uint)Index(page));
        return pdfPage.Size;
    }

    /// <summary>1-based <paramref name="page"/> drawn <paramref name="widthPixels"/> wide, ready for an image.</summary>
    public async Task<BitmapImage?> RenderAsync(int page, double widthPixels)
    {
        try
        {
            using var stream = await RenderStreamAsync(page, widthPixels, isPng: false);
            var image = new BitmapImage();
            await image.SetSourceAsync(stream);
            return image;
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"pdf studio render failed kind={e.GetType().Name}");
            return null;
        }
    }

    /// <summary>1-based <paramref name="page"/> as PNG bytes, <paramref name="widthPixels"/> wide.</summary>
    public async Task<byte[]?> RenderPngAsync(int page, double widthPixels)
    {
        try
        {
            using var stream = await RenderStreamAsync(page, widthPixels, isPng: true);
            var bytes = new byte[stream.Size];
            using var reader = new DataReader(stream.GetInputStreamAt(0));
            _ = await reader.LoadAsync((uint)stream.Size);
            reader.ReadBytes(bytes);
            return bytes;
        }
        catch (Exception e) when (e is ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"pdf studio png failed kind={e.GetType().Name}");
            return null;
        }
    }

    private async Task<InMemoryRandomAccessStream> RenderStreamAsync(int page, double widthPixels, bool isPng)
    {
        var stream = new InMemoryRandomAccessStream();
        using var pdfPage = _document.GetPage((uint)Index(page));
        var options = new PdfPageRenderOptions { DestinationWidth = (uint)Math.Max(1, Math.Round(widthPixels)) };
        if (isPng)
        {
            options.BitmapEncoderId = BitmapEncoder.PngEncoderId;
        }
        try
        {
            await pdfPage.RenderToStreamAsync(stream, options);
        }
        catch
        {
            // The caller only owns the stream once it is returned; a failed render releases it here.
            stream.Dispose();
            throw;
        }
        stream.Seek(0);
        return stream;
    }

    private int Index(int page) => Math.Clamp(page, 1, Math.Max(PageCount, 1)) - 1;

    public void Dispose() => _source.Dispose();
}
