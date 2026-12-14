using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Graphics.Direct2D;
using Windows.Win32.Graphics.Direct2D.Common;
using Windows.Win32.Graphics.DirectComposition;
using Windows.Win32.Graphics.Dxgi.Common;

namespace Flash.App.DesktopShell;

/// <summary>Paints one surface: the context is already in the surface's update rectangle, cleared, at 96 DPI so a
/// unit is a physical pixel.</summary>
internal unsafe delegate void SurfacePainter(DockCanvas canvas);

/// <summary>One surface being painted: its context, the offset DirectComposition handed out and its size.</summary>
internal readonly unsafe struct DockCanvas(ID2D1DeviceContext* dc, float offsetX, float offsetY, float width, float height)
{
    /// <summary>The context.</summary>
    public ID2D1DeviceContext* Dc { get; } = dc;

    /// <summary>The surface's width in pixels.</summary>
    public float Width { get; } = width;

    /// <summary>The surface's height in pixels.</summary>
    public float Height { get; } = height;

    /// <summary>Draws in <paramref name="local"/> coordinates from here on (the surface offset applied after it).</summary>
    public void Transform(D2D_MATRIX_3X2_F local)
    {
        var m = local;
        m.dx += offsetX;
        m.dy += offsetY;
        Dc->SetTransform(&m);
    }

    /// <summary>Back to surface coordinates.</summary>
    public void Reset() => Transform(DockPaint.Identity);
}

/// <summary>
/// The paint helpers every dock surface uses: premultiplied BGRA composition surfaces drawn once through
/// <c>IDCompositionSurface::BeginDraw</c> (which hands back a context and an offset inside a shared atlas that must
/// be honoured), token colours as Direct2D colours, brushes, gradients, path figures and the Direct2D shadow effect.
/// Pages: IDCompositionDevice::CreateSurface, IDCompositionSurface::BeginDraw/EndDraw, ID2D1DeviceContext::CreateEffect,
/// Drop shadow effect (CLSID_D2D1Shadow, D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION / _COLOR).
/// </summary>
internal static unsafe class DockPaint
{
    /// <summary>The identity transform.</summary>
    public static D2D_MATRIX_3X2_F Identity => Matrix(1, 0, 0, 1, 0, 0);

    /// <summary>A transform from its six numbers.</summary>
    public static D2D_MATRIX_3X2_F Matrix(float m11, float m12, float m21, float m22, float dx, float dy)
    {
        var m = default(D2D_MATRIX_3X2_F);
        m.m11 = m11;
        m.m12 = m12;
        m.m21 = m21;
        m.m22 = m22;
        m.dx = dx;
        m.dy = dy;
        return m;
    }

    /// <summary>A token's 0xRRGGBB value at <paramref name="alpha"/> (straight alpha, as brushes take it).</summary>
    public static D2D1_COLOR_F Color(uint rgb, double alpha) => new()
    {
        r = ((rgb >> 16) & 0xFF) / 255f,
        g = ((rgb >> 8) & 0xFF) / 255f,
        b = (rgb & 0xFF) / 255f,
        a = (float)Math.Clamp(alpha, 0, 1),
    };

    /// <summary>Two token values blended: <paramref name="t"/> of the way from <paramref name="from"/> to <paramref name="to"/>.</summary>
    public static D2D1_COLOR_F Mix(uint from, uint to, double t, double alpha)
    {
        var a = Color(from, alpha);
        var b = Color(to, alpha);
        var k = (float)Math.Clamp(t, 0, 1);
        return new D2D1_COLOR_F { r = a.r + ((b.r - a.r) * k), g = a.g + ((b.g - a.g) * k), b = a.b + ((b.b - a.b) * k), a = a.a };
    }

    /// <summary>The colour at another opacity.</summary>
    public static D2D1_COLOR_F WithAlpha(D2D1_COLOR_F color, double alpha) => color with { a = (float)Math.Clamp(alpha, 0, 1) };

    /// <summary>A rectangle from its edges.</summary>
    public static D2D_RECT_F Rect(float left, float top, float right, float bottom) => new() { left = left, top = top, right = right, bottom = bottom };

    /// <summary>A rounded rectangle from its edges and radius.</summary>
    public static D2D1_ROUNDED_RECT Round(float left, float top, float right, float bottom, float radius) =>
        new() { rect = Rect(left, top, right, bottom), radiusX = radius, radiusY = radius };

    /// <summary>A point.</summary>
    public static D2D_POINT_2F Point(float x, float y) => new() { x = x, y = y };

    /// <summary>Creates a premultiplied BGRA surface of at least one pixel and paints it once.</summary>
    public static IDCompositionSurface* Surface(DockGpu gpu, int width, int height, SurfacePainter paint)
    {
        var w = (uint)Math.Max(1, width);
        var h = (uint)Math.Max(1, height);
        IDCompositionSurface* surface;
        gpu.Composition->CreateSurface(w, h, DXGI_FORMAT.DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE.DXGI_ALPHA_MODE_PREMULTIPLIED, &surface).ThrowOnFailure();
        try
        {
            ID2D1DeviceContext* dc;
            var iid = ID2D1DeviceContext.IID_Guid;
            System.Drawing.Point offset;
            surface->BeginDraw(null, &iid, (void**)&dc, &offset).ThrowOnFailure();
            try
            {
                dc->SetDpi(DefaultDpi, DefaultDpi);
                dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE.D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                dc->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE.D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                var canvas = new DockCanvas(dc, offset.X, offset.Y, w, h);
                canvas.Reset();
                var clear = default(D2D1_COLOR_F);
                // The update rectangle is this surface's own slot; only it is cleared.
                var slot = Rect(0, 0, w, h);
                dc->PushAxisAlignedClip(&slot, D2D1_ANTIALIAS_MODE.D2D1_ANTIALIAS_MODE_ALIASED);
                dc->Clear(&clear);
                paint(canvas);
                dc->PopAxisAlignedClip();
            }
            finally
            {
                DockGpu.Release(dc);
                surface->EndDraw().ThrowOnFailure();
            }
            return surface;
        }
        catch
        {
            DockGpu.Release(surface);
            throw;
        }
    }

    /// <summary>A solid brush (release it).</summary>
    public static ID2D1SolidColorBrush* Solid(ID2D1DeviceContext* dc, D2D1_COLOR_F color)
    {
        ID2D1SolidColorBrush* brush;
        dc->CreateSolidColorBrush(&color, null, &brush).ThrowOnFailure();
        return brush;
    }

    /// <summary>A linear gradient brush between two points through the given stops (release it).</summary>
    public static ID2D1LinearGradientBrush* Linear(ID2D1DeviceContext* dc, D2D_POINT_2F from, D2D_POINT_2F to, ReadOnlySpan<D2D1_GRADIENT_STOP> stops)
    {
        ID2D1GradientStopCollection* collection;
        fixed (D2D1_GRADIENT_STOP* s = stops)
        {
            dc->CreateGradientStopCollection(s, (uint)stops.Length, D2D1_GAMMA.D2D1_GAMMA_2_2, D2D1_EXTEND_MODE.D2D1_EXTEND_MODE_CLAMP, &collection).ThrowOnFailure();
        }
        try
        {
            var props = new D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint = from, endPoint = to };
            ID2D1LinearGradientBrush* brush;
            dc->CreateLinearGradientBrush(&props, null, collection, &brush).ThrowOnFailure();
            return brush;
        }
        finally
        {
            DockGpu.Release(collection);
        }
    }

    /// <summary>A gradient stop.</summary>
    public static D2D1_GRADIENT_STOP Stop(float position, D2D1_COLOR_F color) => new() { position = position, color = color };

    /// <summary>A closed filled figure through <paramref name="points"/> (release it).</summary>
    public static ID2D1PathGeometry* Polygon(DockGpu gpu, ReadOnlySpan<D2D_POINT_2F> points)
    {
        ID2D1PathGeometry* path;
        gpu.Factory->CreatePathGeometry(&path).ThrowOnFailure();
        ID2D1GeometrySink* sink;
        path->Open(&sink).ThrowOnFailure();
        try
        {
            sink->BeginFigure(points[0], D2D1_FIGURE_BEGIN.D2D1_FIGURE_BEGIN_FILLED);
            for (var i = 1; i < points.Length; i++)
            {
                sink->AddLine(points[i]);
            }
            sink->EndFigure(D2D1_FIGURE_END.D2D1_FIGURE_END_CLOSED);
            sink->Close().ThrowOnFailure();
        }
        finally
        {
            DockGpu.Release(sink);
        }
        return path;
    }

    /// <summary>A command list holding whatever <paramref name="record"/> draws, in the current local units (release it).</summary>
    public static ID2D1CommandList* Record(DockCanvas canvas, Action record)
    {
        var dc = canvas.Dc;
        ID2D1Image* target;
        dc->GetTarget(&target);
        D2D_MATRIX_3X2_F transform;
        dc->GetTransform(&transform);
        ID2D1CommandList* list;
        dc->CreateCommandList(&list).ThrowOnFailure();
        try
        {
            // Recorded in local units: the list is drawn back through the current transform.
            var identity = Identity;
            dc->SetTransform(&identity);
            dc->SetTarget((ID2D1Image*)list);
            record();
        }
        finally
        {
            dc->SetTarget(target);
            dc->SetTransform(&transform);
            DockGpu.Release(target);
        }
        list->Close().ThrowOnFailure();
        return list;
    }

    /// <summary>Draws a soft shadow of <paramref name="shape"/> (a command list or bitmap): its alpha blurred by
    /// <paramref name="blur"/> pixels in <paramref name="color"/>, moved by the offset.</summary>
    public static void Shadow(DockCanvas canvas, ID2D1Image* shape, float blur, D2D1_COLOR_F color, float dx, float dy)
    {
        var dc = canvas.Dc;
        ID2D1Effect* effect;
        var clsid = PInvoke.CLSID_D2D1Shadow;
        dc->CreateEffect(&clsid, &effect).ThrowOnFailure();
        try
        {
            effect->SetInput(0, shape, true);
            // The effect takes a standard deviation; a blur "radius" is about three of them.
            var deviation = Math.Max(0.01f, blur / ShadowRadiusPerDeviation);
            effect->SetValue((uint)D2D1_SHADOW_PROP.D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_PROPERTY_TYPE.D2D1_PROPERTY_TYPE_FLOAT, (byte*)&deviation, sizeof(float)).ThrowOnFailure();
            var rgba = stackalloc float[] { color.r, color.g, color.b, color.a };
            effect->SetValue((uint)D2D1_SHADOW_PROP.D2D1_SHADOW_PROP_COLOR, D2D1_PROPERTY_TYPE.D2D1_PROPERTY_TYPE_VECTOR4, (byte*)rgba, 4 * sizeof(float)).ThrowOnFailure();
            ID2D1Image* output;
            effect->GetOutput(&output);
            try
            {
                var at = Point(dx, dy);
                dc->DrawImage(output, &at, null, D2D1_INTERPOLATION_MODE.D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE.D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            finally
            {
                DockGpu.Release(output);
            }
        }
        finally
        {
            DockGpu.Release(effect);
        }
    }

    /// <summary>A Direct2D bitmap of premultiplied BGRA pixels (release it).</summary>
    public static ID2D1Bitmap1* Bitmap(ID2D1DeviceContext* dc, DockIconPixels pixels)
    {
        var props = new D2D1_BITMAP_PROPERTIES1
        {
            pixelFormat = new D2D1_PIXEL_FORMAT { format = DXGI_FORMAT.DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode = D2D1_ALPHA_MODE.D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX = DefaultDpi,
            dpiY = DefaultDpi,
        };
        ID2D1Bitmap1* bitmap;
        fixed (byte* data = pixels.Bgra)
        {
            dc->CreateBitmap(new D2D_SIZE_U { width = (uint)pixels.Width, height = (uint)pixels.Height }, data, (uint)(pixels.Width * 4), &props, &bitmap).ThrowOnFailure();
        }
        return bitmap;
    }

    /// <summary>Draws premultiplied pixels into a square of <paramref name="size"/> at the origin.</summary>
    public static void DrawPixels(DockCanvas canvas, DockIconPixels pixels, float x, float y, float size, float opacity = 1f)
    {
        var bitmap = Bitmap(canvas.Dc, pixels);
        try
        {
            var dest = Rect(x, y, x + size, y + size);
            canvas.Dc->DrawBitmap((ID2D1Bitmap*)bitmap, &dest, opacity, D2D1_INTERPOLATION_MODE.D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, null, null);
        }
        finally
        {
            DockGpu.Release(bitmap);
        }
    }

    /// <summary>Whether Windows is in high contrast (SPI_GETHIGHCONTRAST, HCF_HIGHCONTRASTON).</summary>
    public static bool HighContrast()
    {
        var hc = new Windows.Win32.UI.Accessibility.HIGHCONTRASTW { cbSize = (uint)sizeof(Windows.Win32.UI.Accessibility.HIGHCONTRASTW) };
        return PInvoke.SystemParametersInfo(Windows.Win32.UI.WindowsAndMessaging.SYSTEM_PARAMETERS_INFO_ACTION.SPI_GETHIGHCONTRAST, hc.cbSize, &hc, 0)
            && (hc.dwFlags & Windows.Win32.UI.Accessibility.HIGHCONTRASTW_FLAGS.HCF_HIGHCONTRASTON) != 0;
    }

    /// <summary>A system colour (high contrast) as 0xRRGGBB.</summary>
    public static uint SystemRgb(Windows.Win32.Graphics.Gdi.SYS_COLOR_INDEX index)
    {
        var bgr = PInvoke.GetSysColor(index);
        return ((bgr & 0xFF) << 16) | (bgr & 0xFF00) | ((bgr >> 16) & 0xFF);
    }

    /// <summary>Whether <paramref name="e"/> is how a failed HRESULT surfaces (<c>ThrowOnFailure</c> maps
    /// E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL and E_ACCESSDENIED to their own exception types).</summary>
    public static bool IsGpuFailure(Exception e) =>
        e is System.Runtime.InteropServices.COMException or ArgumentException or InvalidCastException or NotImplementedException or UnauthorizedAccessException;

    /// <summary>Logs a paint that failed, by its HRESULT only.</summary>
    public static void LogFailure(string what, Exception e) => AppLog.Warn($"dock {what} not painted hr=0x{e.HResult:X8}");

    private const float DefaultDpi = 96f;

    // A Gaussian with standard deviation s is visually gone about three s from its centre.
    private const float ShadowRadiusPerDeviation = 3f;
}

/// <summary>An icon's pixels: premultiplied BGRA rows, top-down.</summary>
internal sealed record DockIconPixels(byte[] Bgra, int Width, int Height);
