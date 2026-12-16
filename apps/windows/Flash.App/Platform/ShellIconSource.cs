using Flash.Kit.Icons;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.Graphics.Imaging;
using Windows.Win32.UI.Shell;

namespace Flash.App.Platform;

/// <summary>
/// Draws an app's icon the way the Start menu shows it: the app list item's image factory, then WIC to
/// a PNG file. Runs only on the icon worker (an STA): the image factory must not be called from a UI
/// thread. The bitmap's alpha form is not documented, so each one is inspected before it is encoded.
/// </summary>
internal sealed unsafe partial class ShellIconSource : IIconRenderer, IDisposable
{
    // E_FAIL: the PNG encoder offered another pixel format than 32-bit BGRA.
    private const int WinCodecFormatRefused = unchecked((int)0x80004005);

    private IWICImagingFactory* _wic;

    /// <summary>Bitmaps seen per alpha form: a channel above its alpha (straight), none (premultiplied
    /// or opaque), and the pixel depth seen last.</summary>
    public (int Straight, int Premultiplied, int Bits) Seen;

    public int Render(string id, int pixels, string path)
    {
        if (_wic is null)
        {
            var hr = PInvoke.CoCreateInstance(PInvoke.CLSID_WICImagingFactory, null, Windows.Win32.System.Com.CLSCTX.CLSCTX_INPROC_SERVER, out IWICImagingFactory* wic);
            if (hr.Failed)
            {
                return hr.Value;
            }
            _wic = wic;
        }
        IShellItemImageFactory* factory = null;
        HBITMAP bitmap = default;
        var temp = path + ".tmp";
        try
        {
            var folder = PInvoke.FOLDERID_AppsFolder;
            var iid = IShellItemImageFactory.IID_Guid;
            fixed (char* item = id)
            {
                var hr = PInvoke.SHCreateItemInKnownFolder(&folder, 0, item, &iid, (void**)&factory);
                if (hr.Failed)
                {
                    return hr.Value;
                }
            }
            var size = new SIZE { cx = pixels, cy = pixels };
            var got = factory->GetImage(size, SIIGBF.SIIGBF_ICONONLY | SIIGBF.SIIGBF_BIGGERSIZEOK, &bitmap);
            if (got.Failed)
            {
                return got.Value;
            }
            var written = Encode(bitmap, temp);
            if (written != 0)
            {
                return written;
            }
            File.Move(temp, path, overwrite: true);
            return 0;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return e.HResult;
        }
        finally
        {
            if (!bitmap.IsNull)
            {
                _ = PInvoke.DeleteObject(bitmap);
            }
            if (factory is not null)
            {
                factory->Release();
            }
            try
            {
                File.Delete(temp);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                // A leftover temporary file is never indexed: only .png names are listed.
            }
        }
    }

    /// <summary>Renders a real Windows shell icon for a file or folder path into a PNG at <paramref name="path"/>.</summary>
    public int RenderFilePath(string fullPath, int pixels, string path)
    {
        if (_wic is null)
        {
            var hr = PInvoke.CoCreateInstance(PInvoke.CLSID_WICImagingFactory, null, Windows.Win32.System.Com.CLSCTX.CLSCTX_INPROC_SERVER, out IWICImagingFactory* wic);
            if (hr.Failed)
            {
                return hr.Value;
            }
            _wic = wic;
        }
        IShellItemImageFactory* factory = null;
        HBITMAP bitmap = default;
        var temp = path + ".tmp";
        try
        {
            var iid = IShellItemImageFactory.IID_Guid;
            fixed (char* item = fullPath)
            {
                var hr = PInvoke.SHCreateItemFromParsingName(item, null, &iid, (void**)&factory);
                if (hr.Failed)
                {
                    return hr.Value;
                }
            }
            var size = new SIZE { cx = pixels, cy = pixels };
            var got = factory->GetImage(size, SIIGBF.SIIGBF_ICONONLY | SIIGBF.SIIGBF_BIGGERSIZEOK, &bitmap);
            if (got.Failed)
            {
                return got.Value;
            }
            var written = Encode(bitmap, temp);
            if (written != 0)
            {
                return written;
            }
            File.Move(temp, path, overwrite: true);
            return 0;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return e.HResult;
        }
        finally
        {
            if (!bitmap.IsNull)
            {
                _ = PInvoke.DeleteObject(bitmap);
            }
            if (factory is not null)
            {
                factory->Release();
            }
            try
            {
                File.Delete(temp);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                // Ignore leftover temp file cleanup failure.
            }
        }
    }

    // Straight alpha is encoded as it is; premultiplied (no channel above its alpha) is converted first.
    private int Encode(HBITMAP bitmap, string path)
    {
        IWICBitmap* raw = null;
        IWICBitmap* source = null;
        IWICFormatConverter* converter = null;
        IWICStream* stream = null;
        IWICBitmapEncoder* encoder = null;
        IWICBitmapFrameEncode* frame = null;
        try
        {
            var hr = _wic->CreateBitmapFromHBITMAP(bitmap, HPALETTE.Null, WICBitmapAlphaChannelOption.WICBitmapUseAlpha, &raw);
            if (hr.Failed)
            {
                return hr.Value;
            }
            uint width, height;
            hr = raw->GetSize(&width, &height);
            if (hr.Failed)
            {
                return hr.Value;
            }
            var bytes = new byte[width * height * 4];
            fixed (byte* p = bytes)
            {
                hr = raw->CopyPixels(null, width * 4, (uint)bytes.Length, p);
            }
            if (hr.Failed)
            {
                return hr.Value;
            }
            var straight = false;
            for (var i = 0; i < bytes.Length && !straight; i += 4)
            {
                var a = bytes[i + 3];
                straight = bytes[i] > a || bytes[i + 1] > a || bytes[i + 2] > a;
            }
            Seen = straight ? (Seen.Straight + 1, Seen.Premultiplied, 32) : (Seen.Straight, Seen.Premultiplied + 1, 32);
            IWICBitmapSource* toWrite;
            if (straight)
            {
                toWrite = (IWICBitmapSource*)raw;
            }
            else
            {
                hr = _wic->CreateBitmapFromHBITMAP(bitmap, HPALETTE.Null, WICBitmapAlphaChannelOption.WICBitmapUsePremultipliedAlpha, &source);
                if (hr.Failed)
                {
                    return hr.Value;
                }
                hr = _wic->CreateFormatConverter(&converter);
                if (hr.Failed)
                {
                    return hr.Value;
                }
                var bgra = PInvoke.GUID_WICPixelFormat32bppBGRA;
                hr = converter->Initialize((IWICBitmapSource*)source, &bgra, WICBitmapDitherType.WICBitmapDitherTypeNone, null, 0, WICBitmapPaletteType.WICBitmapPaletteTypeCustom);
                if (hr.Failed)
                {
                    return hr.Value;
                }
                toWrite = (IWICBitmapSource*)converter;
            }

            hr = _wic->CreateStream(&stream);
            if (hr.Failed)
            {
                return hr.Value;
            }
            fixed (char* file = path)
            {
                hr = stream->InitializeFromFilename(file, (uint)GENERIC_ACCESS_RIGHTS.GENERIC_WRITE);
            }
            if (hr.Failed)
            {
                return hr.Value;
            }
            var png = PInvoke.GUID_ContainerFormatPng;
            hr = _wic->CreateEncoder(&png, null, &encoder);
            if (hr.Failed)
            {
                return hr.Value;
            }
            hr = encoder->Initialize((Windows.Win32.System.Com.IStream*)stream, WICBitmapEncoderCacheOption.WICBitmapEncoderNoCache);
            if (hr.Failed)
            {
                return hr.Value;
            }
            hr = encoder->CreateNewFrame(&frame, null);
            if (hr.Failed)
            {
                return hr.Value;
            }
            hr = frame->Initialize(null);
            if (hr.Failed)
            {
                return hr.Value;
            }
            hr = frame->SetSize(width, height);
            if (hr.Failed)
            {
                return hr.Value;
            }
            var format = PInvoke.GUID_WICPixelFormat32bppBGRA;
            hr = frame->SetPixelFormat(&format);
            if (hr.Failed || format != PInvoke.GUID_WICPixelFormat32bppBGRA)
            {
                return hr.Failed ? hr.Value : WinCodecFormatRefused;
            }
            hr = frame->WriteSource(toWrite, null);
            if (hr.Failed)
            {
                return hr.Value;
            }
            hr = frame->Commit();
            if (hr.Failed)
            {
                return hr.Value;
            }
            return encoder->Commit().Value;
        }
        finally
        {
            Release(frame);
            Release(encoder);
            Release(stream);
            Release(converter);
            Release(source);
            Release(raw);
        }
    }

    private static void Release<T>(T* p) where T : unmanaged
    {
        if (p is not null)
        {
            ((Windows.Win32.System.Com.IUnknown*)p)->Release();
        }
    }

    public void Dispose()
    {
        if (_wic is not null)
        {
            _wic->Release();
            _wic = null;
        }
    }
}
