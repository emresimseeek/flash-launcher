using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Flash.Kit.Paste;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Microsoft.Windows.Storage.Pickers;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;
using Windows.Storage.Streams;
using Windows.Win32;

namespace Flash.App.QuickCapture;

/// <summary>What the capture needs from the app: the launcher, the clipboard thread, the pins and the status line.</summary>
/// <param name="HideLauncher">Hides the launcher so it is not in the frozen frame.</param>
/// <param name="CopyFormats">Writes formats on the clipboard thread; the result is null on success or the failure line.</param>
/// <param name="PngFormat">The registered PNG clipboard format, or 0 before it is registered.</param>
/// <param name="PinFile">Pins an image file on screen at a size in view pixels.</param>
/// <param name="PinFolder">Where pinned captures are written for the pin window to load.</param>
/// <param name="ShowStatus">Shows what an action did, and how it went.</param>
internal sealed record QuickCaptureServices(
    Action HideLauncher,
    Action<IReadOnlyList<SavedFormat>, Action<string?>> CopyFormats,
    Func<uint> PngFormat,
    Action<string, CaptureSize> PinFile,
    string PinFolder,
    Action<string, QuickCaptureStatusKind> ShowStatus);

/// <summary>The Windows side of a capture: the GDI freeze, the overlay window, PNG, clipboard, picker, pin and OCR.</summary>
internal sealed class QuickCaptureDriver(QuickCaptureServices services) : IQuickCaptureDriver
{
    private const string PngExtension = ".png";
    private const string PngChoice = "PNG image";
    private static readonly TimeSpan _menuPoll = TimeSpan.FromMilliseconds(15);
    private static readonly TimeSpan _menuWaitLimit = TimeSpan.FromMilliseconds(500);

    private QuickCaptureSession? _session;
    private QuickCaptureWindow? _window;
    private bool _isPinFolderCleared;

    /// <summary>Connects the session the overlay forwards its input to.</summary>
    public void Bind(QuickCaptureSession session) => _session = session;

    /// <inheritdoc />
    public async Task<QuickCaptureFrame?> FreezeAsync()
    {
        try
        {
            var screen = Win32ScreenFreezer.CursorScreen();
            services.HideLauncher();
            await MenusGoneAsync();
            // Twice: a flush can return for a frame composed before the hide, the next one cannot.
            _ = PInvoke.DwmFlush();
            _ = PInvoke.DwmFlush();
            return await Task.Run(() => Win32ScreenFreezer.Freeze(screen));
        }
        catch (Exception e) when (e is COMException or InvalidOperationException or OutOfMemoryException)
        {
            AppLog.Warn($"quick_capture action=freeze_failed hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <inheritdoc />
    public void Show(QuickCaptureFrame frame, QuickCaptureSnapshot snapshot)
    {
        if (_session is not { } session)
        {
            return;
        }
        _window?.Dismiss();
        _window = new QuickCaptureWindow(frame, session);
        _window.Present(snapshot);
    }

    /// <inheritdoc />
    public void Update(QuickCaptureSnapshot snapshot, CaptureImage? preview) => _window?.Render(snapshot, preview);

    /// <inheritdoc />
    public async Task<CaptureImage?> RenderShapesAsync() => _window is { } window ? await window.RenderShapesAsync() : null;

    /// <inheritdoc />
    public void Close()
    {
        var window = _window;
        _window = null;
        window?.Dismiss();
    }

    /// <inheritdoc />
    public async Task<bool> CopyImageAsync(CaptureImage image)
    {
        var formats = new List<SavedFormat>();
        var png = services.PngFormat();
        if (png != 0 && await EncodePngAsync(image, QuickCaptureScreen.DefaultDpi) is { } bytes)
        {
            formats.Add(new SavedFormat(png, bytes));
        }
        // A DIB as well: most Win32 apps paste a DIB and never look at the registered PNG format.
        formats.Add(new SavedFormat(StandardFormats.Dib, QuickCapturePixels.Dib(image)));
        return await CopyAsync(formats);
    }

    /// <inheritdoc />
    public async Task<bool?> SaveImageAsync(CaptureImage image, string suggestedFileName)
    {
        if (_window is not { } window)
        {
            return false;
        }
        PickFileResult? picked;
        try
        {
            var picker = new FileSavePicker(window.AppWindow.Id)
            {
                SuggestedFileName = Path.GetFileNameWithoutExtension(suggestedFileName),
                DefaultFileExtension = PngExtension,
                SuggestedStartLocation = PickerLocationId.PicturesLibrary,
            };
            picker.FileTypeChoices.Add(PngChoice, new List<string> { PngExtension });
            picked = await picker.PickSaveFileAsync();
        }
        catch (COMException e)
        {
            AppLog.Warn($"quick_capture action=save_picker_failed hr=0x{e.HResult:X8}");
            return false;
        }
        if (picked is null || string.IsNullOrEmpty(picked.Path))
        {
            return null;
        }
        if (await EncodePngAsync(image, QuickCaptureScreen.DefaultDpi) is not { } bytes)
        {
            return false;
        }
        try
        {
            await File.WriteAllBytesAsync(picked.Path, bytes);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"quick_capture action=save_write_failed kind={e.GetType().Name}");
            return false;
        }
    }

    /// <inheritdoc />
    public async Task<bool> PinImageAsync(CaptureImage image, double scale)
    {
        if (await EncodePngAsync(image, QuickCaptureScreen.DefaultDpi) is not { } bytes)
        {
            return false;
        }
        // The pin opens as large as the area was on screen, as on the Mac: the pin window sizes itself in view
        // pixels, so the capture's pixels are divided by the monitor's scale.
        var size = new CaptureSize(image.Width / scale, image.Height / scale);
        try
        {
            ClearOldPins();
            Directory.CreateDirectory(services.PinFolder);
            var path = Path.Combine(services.PinFolder, $"{Guid.NewGuid():N}{PngExtension}");
            await File.WriteAllBytesAsync(path, bytes);
            services.PinFile(path, size);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"quick_capture action=pin_write_failed kind={e.GetType().Name}");
            return false;
        }
    }

    /// <inheritdoc />
    public async Task<IReadOnlyList<string>?> ReadTextAsync(CaptureImage image)
    {
        try
        {
            if (OcrEngine.TryCreateFromUserProfileLanguages() is not { } engine)
            {
                return null;
            }
            var fitted = FitForOcr(image);
            using var bitmap = SoftwareBitmap.CreateCopyFromBuffer(fitted.Pixels.AsBuffer(), BitmapPixelFormat.Bgra8, fitted.Width, fitted.Height);
            var result = await engine.RecognizeAsync(bitmap);
            return result.Lines.Select(line => line.Text).Where(text => text.Length > 0).ToArray();
        }
        catch (COMException e)
        {
            AppLog.Warn($"quick_capture action=ocr_failed hr=0x{e.HResult:X8}");
            return Array.Empty<string>();
        }
    }

    /// <inheritdoc />
    public Task<bool> CopyTextAsync(string text) => CopyAsync(new[] { ClipData.UnicodeText(text) });

    /// <inheritdoc />
    public void ShowStatus(string line, QuickCaptureStatusKind kind) => services.ShowStatus(line, kind);

    // A command from the tray menu arrives while the menu is still fading out; the freeze waits for it to go,
    // but never long: a menu another app keeps open is frozen with the screen.
    private static async Task MenusGoneAsync()
    {
        var waited = System.Diagnostics.Stopwatch.StartNew();
        while (Win32ScreenFreezer.IsMenuOnScreen())
        {
            if (waited.Elapsed >= _menuWaitLimit)
            {
                AppLog.Info("quick_capture action=menu_still_shown");
                return;
            }
            await Task.Delay(_menuPoll);
        }
    }

    private Task<bool> CopyAsync(IReadOnlyList<SavedFormat> formats)
    {
        var done = new TaskCompletionSource<bool>();
        services.CopyFormats(formats, line => done.TrySetResult(line is null));
        return done.Task;
    }

    // The recognizer refuses an image past its size limit; a smaller copy keeps the text readable.
    private static CaptureImage FitForOcr(CaptureImage image)
    {
        var limit = (double)OcrEngine.MaxImageDimension;
        var factor = Math.Min(1, Math.Min(limit / image.Width, limit / image.Height));
        return factor >= 1
            ? image
            : QuickCapturePixels.ResizeNearest(image, Math.Max(1, (int)(image.Width * factor)), Math.Max(1, (int)(image.Height * factor)));
    }

    private static async Task<byte[]?> EncodePngAsync(CaptureImage image, double dpi)
    {
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
            encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, (uint)image.Width, (uint)image.Height, dpi, dpi, image.Pixels);
            await encoder.FlushAsync();
            var bytes = new byte[stream.Size];
            using var reader = new DataReader(stream.GetInputStreamAt(0));
            _ = await reader.LoadAsync((uint)stream.Size);
            reader.ReadBytes(bytes);
            return bytes;
        }
        catch (COMException e)
        {
            AppLog.Warn($"quick_capture action=png_failed hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <summary>Deletes a pin's file once its window is gone; files outside the pin folder are not ours and stay.</summary>
    public void ReleasePin(string path)
    {
        if (string.Equals(Path.GetDirectoryName(Path.GetFullPath(path)), Path.GetFullPath(services.PinFolder), StringComparison.OrdinalIgnoreCase))
        {
            DeletePinFile(path);
        }
    }

    /// <summary>Deletes every pin file, for when Flash quits and its pins go with it.</summary>
    public void DeletePins()
    {
        if (!Directory.Exists(services.PinFolder))
        {
            return;
        }
        string[] files;
        try
        {
            files = Directory.GetFiles(services.PinFolder, $"*{PngExtension}");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"quick_capture action=pin_folder_unread kind={e.GetType().Name}");
            return;
        }
        foreach (var file in files)
        {
            DeletePinFile(file);
        }
    }

    private static void DeletePinFile(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"quick_capture action=pin_file_kept kind={e.GetType().Name}");
        }
    }

    // Pins live only while Flash runs, so the files a previous run left are removed once per run.
    private void ClearOldPins()
    {
        if (_isPinFolderCleared)
        {
            return;
        }
        _isPinFolderCleared = true;
        DeletePins();
    }
}
