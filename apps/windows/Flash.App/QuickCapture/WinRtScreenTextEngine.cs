using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;

namespace Flash.App.QuickCapture;

/// <summary>
/// Screen OCR's recognizer: the system's offline OCR engine for the user's profile languages
/// (Windows.Media.Ocr), so no text or pixels leave the machine and nothing extra ships with Flash.
/// </summary>
internal sealed class WinRtScreenTextEngine : IScreenTextEngine
{
    /// <inheritdoc />
    public async Task<ScreenTextResult> RecognizeAsync(CaptureImage image)
    {
        try
        {
            // Null when none of the user's languages has a recognizer installed (the OcrEngine page).
            if (OcrEngine.TryCreateFromUserProfileLanguages() is not { } engine)
            {
                return ScreenTextResult.Of(ScreenTextOutcome.NoEngine);
            }
            var scale = ScreenOcr.FitScale(image.Width, image.Height, (int)OcrEngine.MaxImageDimension);
            var fitted = image;
            if (scale != 1)
            {
                var (width, height) = ScreenOcr.Scaled(image.Width, image.Height, scale);
                fitted = QuickCapturePixels.ResizeNearest(image, width, height);
            }
            using var bitmap = SoftwareBitmap.CreateCopyFromBuffer(fitted.Pixels.AsBuffer(), BitmapPixelFormat.Bgra8, fitted.Width, fitted.Height);
            var result = await engine.RecognizeAsync(bitmap);
            var lines = result.Lines.Select(line => line.Text).Where(text => text.Length > 0).ToArray();
            return new ScreenTextResult(lines.Length > 0 ? ScreenTextOutcome.Text : ScreenTextOutcome.NoText, lines);
        }
        catch (COMException e)
        {
            AppLog.Warn($"screen_ocr action=engine_failed hr=0x{e.HResult:X8}");
            return ScreenTextResult.Of(ScreenTextOutcome.Failed);
        }
    }
}
