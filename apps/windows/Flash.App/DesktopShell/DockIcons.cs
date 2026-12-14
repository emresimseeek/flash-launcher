using System.Collections.Concurrent;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.Graphics.Imaging;
using Windows.Win32.System.Com;
using Windows.Win32.UI.Shell;

namespace Flash.App.DesktopShell;

/// <summary>
/// The dock's icons as premultiplied pixels at the size a fully magnified icon is drawn, so it stays sharp: an app
/// the launcher knows uses the PNG the launcher already drew (decoded and scaled with WIC), any other program,
/// shortcut or folder gets the shell's own image of its file (IShellItemImageFactory::GetImage, whose page says it
/// must not run on a UI thread). Loading runs on one short-lived STA worker; results come back on the UI thread and
/// are kept per key and size for the dock's life. A file that has none leaves the slot's drawn glyph showing.
/// </summary>
internal sealed unsafe class DockIcons(Func<DockItem, string?> iconFile, DispatcherQueue queue)
{
    private readonly Dictionary<string, DockIconPixels?> _cache = [];
    private readonly Dictionary<string, List<Action<DockIconPixels?>>> _waiting = [];
    private readonly ConcurrentQueue<(string Key, string? File, string? Shell, bool Folder, int Pixels)> _work = new();
    private int _workerRunning;

    /// <summary>The pixels of <paramref name="item"/> at <paramref name="pixels"/> when they were loaded before.</summary>
    public bool TryGetCached(DockItem item, int pixels, out DockIconPixels? cached) => _cache.TryGetValue($"{item.Key}|{pixels}", out cached);

    /// <summary>Calls <paramref name="done"/> with <paramref name="item"/>'s pixels now, or once they are loaded.</summary>
    public void Get(DockItem item, int pixels, Action<DockIconPixels?> done)
    {
        var key = $"{item.Key}|{pixels}";
        if (_cache.TryGetValue(key, out var cached))
        {
            done(cached);
            return;
        }
        if (_waiting.TryGetValue(key, out var waiting))
        {
            waiting.Add(done);
            return;
        }
        _waiting[key] = [done];
        var file = iconFile(item);
        _work.Enqueue((key, file is not null && File.Exists(file) ? file : null, PathOf(item), item.Kind == DockItemKind.Stack, pixels));
        if (Interlocked.Exchange(ref _workerRunning, 1) == 0)
        {
            var worker = new Thread(Work) { IsBackground = true, Name = "Flash dock icons" };
            worker.SetApartmentState(ApartmentState.STA);
            worker.Start();
        }
    }

    private void Work()
    {
        IWICImagingFactory* wic = null;
        try
        {
            if (PInvoke.CoCreateInstance(PInvoke.CLSID_WICImagingFactory, null, CLSCTX.CLSCTX_INPROC_SERVER, out IWICImagingFactory* created).Failed)
            {
                AppLog.Warn("dock icon worker has no imaging factory");
            }
            else
            {
                wic = created;
            }
            while (true)
            {
                while (_work.TryDequeue(out var job))
                {
                    DockIconPixels? pixels = null;
                    if (wic is not null)
                    {
                        try
                        {
                            // The launcher's picture when it is big enough; else the shell's at full size; else the
                            // launcher's scaled up rather than nothing.
                            pixels = (job.File is { } file ? FromFile(wic, file, job.Pixels, exact: true) : null)
                                ?? (job.Shell is { } shell ? FromShell(wic, shell, job.Pixels, iconOnly: !job.Folder) : null)
                                ?? (job.File is { } small ? FromFile(wic, small, job.Pixels, exact: false) : null);
                        }
                        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or IOException or UnauthorizedAccessException or ArgumentException)
                        {
                            AppLog.Info($"dock icon not loaded kind={e.GetType().Name}");
                        }
                    }
                    var key = job.Key;
                    _ = queue.TryEnqueue(() => Deliver(key, pixels));
                }
                _ = Interlocked.Exchange(ref _workerRunning, 0);
                // A job queued between the last dequeue and the flag going down is picked up here.
                if (_work.IsEmpty || Interlocked.Exchange(ref _workerRunning, 1) == 1)
                {
                    return;
                }
            }
        }
        finally
        {
            DockGpu.Release(wic);
        }
    }

    private void Deliver(string key, DockIconPixels? pixels)
    {
        _cache[key] = pixels;
        if (_waiting.Remove(key, out var callbacks))
        {
            foreach (var done in callbacks)
            {
                // This runs straight off the UI queue, where an escaping exception ends the app.
                try
                {
                    done(pixels);
                }
                catch (Exception e)
                {
                    AppLog.Warn($"dock icon delivery failed type={e.GetType().Name}");
                }
            }
        }
    }

    // What the shell can draw: the slot's own target (a program, or an app in the Apps folder by its parsing name),
    // or the app or program behind a running app's first window.
    private static string? PathOf(DockItem item)
    {
        if (item.Kind == DockItemKind.Stack)
        {
            return item.Target;
        }
        if (item.Kind != DockItemKind.App)
        {
            return null;
        }
        if (DockKeys.AppIdOf(item.Target) is not null || Path.IsPathFullyQualified(item.Target))
        {
            return item.Target;
        }
        if (item.Windows.Count == 0)
        {
            return null;
        }
        return item.Windows[0].AppId is { Length: > 0 } id ? AppsFolder + id : item.Windows[0].ExePath;
    }

    private const string AppsFolder = @"shell:AppsFolder\";

    // WIC: decode the first frame, convert to premultiplied BGRA, scale to the square. With exact, a picture smaller
    // than asked is refused, so a sharper source can be tried first.
    private static DockIconPixels? FromFile(IWICImagingFactory* wic, string path, int pixels, bool exact)
    {
        IWICBitmapDecoder* decoder = null;
        IWICBitmapFrameDecode* frame = null;
        try
        {
            fixed (char* name = path)
            {
                if (wic->CreateDecoderFromFilename(name, null, GENERIC_ACCESS_RIGHTS.GENERIC_READ, WICDecodeOptions.WICDecodeMetadataCacheOnDemand, &decoder).Failed)
                {
                    return null;
                }
            }
            if (decoder->GetFrame(0, &frame).Failed)
            {
                return null;
            }
            uint w, h;
            if (exact && (frame->GetSize(&w, &h).Failed || w < pixels || h < pixels))
            {
                return null;
            }
            return Scaled(wic, (IWICBitmapSource*)frame, pixels);
        }
        finally
        {
            DockGpu.Release(frame);
            DockGpu.Release(decoder);
        }
    }

    // The shell's image of a file or folder, as large as asked or larger; its alpha form is not documented, so the
    // pixels are inspected and premultiplied when they turn out straight.
    private static DockIconPixels? FromShell(IWICImagingFactory* wic, string path, int pixels, bool iconOnly)
    {
        IShellItemImageFactory* factory = null;
        HBITMAP bitmap = default;
        IWICBitmap* raw = null;
        IWICBitmap* premultiplied = null;
        try
        {
            var iid = IShellItemImageFactory.IID_Guid;
            fixed (char* name = path)
            {
                if (PInvoke.SHCreateItemFromParsingName(name, null, &iid, (void**)&factory).Failed)
                {
                    return null;
                }
            }
            if (factory->GetImage(new SIZE { cx = pixels, cy = pixels }, SIIGBF.SIIGBF_BIGGERSIZEOK | (iconOnly ? SIIGBF.SIIGBF_ICONONLY : 0), &bitmap).Failed)
            {
                return null;
            }
            if (wic->CreateBitmapFromHBITMAP(bitmap, HPALETTE.Null, WICBitmapAlphaChannelOption.WICBitmapUseAlpha, &raw).Failed)
            {
                return null;
            }
            uint w, h;
            raw->GetSize(&w, &h).ThrowOnFailure();
            var bytes = new byte[w * h * 4];
            fixed (byte* p = bytes)
            {
                raw->CopyPixels(null, w * 4, (uint)bytes.Length, p).ThrowOnFailure();
            }
            _ = DockIconTone.Premultiply(bytes);
            if (w == pixels && h == pixels)
            {
                return new DockIconPixels(bytes, (int)w, (int)h);
            }
            var format = PInvoke.GUID_WICPixelFormat32bppPBGRA;
            fixed (byte* p = bytes)
            {
                wic->CreateBitmapFromMemory(w, h, &format, w * 4, (uint)bytes.Length, p, &premultiplied).ThrowOnFailure();
            }
            return Scaled(wic, (IWICBitmapSource*)premultiplied, pixels);
        }
        finally
        {
            DockGpu.Release(premultiplied);
            DockGpu.Release(raw);
            if (!bitmap.IsNull)
            {
                _ = PInvoke.DeleteObject(bitmap);
            }
            DockGpu.Release(factory);
        }
    }

    private static DockIconPixels? Scaled(IWICImagingFactory* wic, IWICBitmapSource* source, int pixels)
    {
        IWICFormatConverter* converter = null;
        IWICBitmapScaler* scaler = null;
        try
        {
            wic->CreateFormatConverter(&converter).ThrowOnFailure();
            var format = PInvoke.GUID_WICPixelFormat32bppPBGRA;
            converter->Initialize(source, &format, WICBitmapDitherType.WICBitmapDitherTypeNone, null, 0, WICBitmapPaletteType.WICBitmapPaletteTypeCustom).ThrowOnFailure();
            wic->CreateBitmapScaler(&scaler).ThrowOnFailure();
            var size = (uint)Math.Max(1, pixels);
            scaler->Initialize((IWICBitmapSource*)converter, size, size, WICBitmapInterpolationMode.WICBitmapInterpolationModeHighQualityCubic).ThrowOnFailure();
            var bytes = new byte[size * size * 4];
            fixed (byte* p = bytes)
            {
                scaler->CopyPixels(null, size * 4, (uint)bytes.Length, p).ThrowOnFailure();
            }
            return new DockIconPixels(bytes, (int)size, (int)size);
        }
        finally
        {
            DockGpu.Release(scaler);
            DockGpu.Release(converter);
        }
    }
}
