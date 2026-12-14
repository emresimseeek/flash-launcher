using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Direct2D;
using Windows.Win32.Graphics.Direct3D;
using Windows.Win32.Graphics.Direct3D11;
using Windows.Win32.Graphics.DirectComposition;
using Windows.Win32.Graphics.DirectWrite;
using Windows.Win32.Graphics.Dxgi;
using Windows.Win32.Graphics.Imaging;
using Windows.Win32.System.Com;

namespace Flash.App.DesktopShell;

/// <summary>
/// The GPU objects one dock window draws with, created on the UI thread that owns the window: a BGRA-capable
/// Direct3D 11 device (hardware, else WARP), its DXGI device, a Direct2D device and context on it, a DirectComposition
/// device made from that Direct2D device (so surfaces are Direct2D-drawable), the shared DirectWrite factory and a WIC
/// factory. The device pages: D3D11CreateDevice (BGRA support for Direct2D interop), D2D1CreateFactory,
/// ID2D1Factory1::CreateDevice, DCompositionCreateDevice2 and IDCompositionSurface::BeginDraw (a Direct2D context comes back
/// only from a composition device made with the Direct2D device).
/// </summary>
internal sealed unsafe partial class DockGpu : IDisposable
{
    private ID3D11Device* _d3d;
    private IDXGIDevice* _dxgi;
    private ID2D1Factory1* _factory;
    private ID2D1Device* _d2d;

    private DockGpu()
    {
    }

    /// <summary>The Direct2D factory (path geometries).</summary>
    public ID2D1Factory1* Factory => _factory;

    /// <summary>The composition device.</summary>
    public IDCompositionDevice* Composition { get; private set; }

    /// <summary>A Direct2D context for drawing outside a surface (command lists, effects).</summary>
    public ID2D1DeviceContext* Context { get; private set; }

    /// <summary>The DirectWrite factory.</summary>
    public IDWriteFactory* Text { get; private set; }

    /// <summary>The WIC factory.</summary>
    public IWICImagingFactory* Imaging { get; private set; }

    /// <summary>Creates the device set, or null (logged) when this machine cannot draw it.</summary>
    public static DockGpu? Create()
    {
        var gpu = new DockGpu();
        try
        {
            gpu.Init();
            return gpu;
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e) || e is InvalidOperationException)
        {
            AppLog.Warn($"dock gpu not created hr=0x{e.HResult:X8}");
            gpu.Dispose();
            return null;
        }
    }

    private void Init()
    {
        ID3D11Device* d3d = null;
        var flags = D3D11_CREATE_DEVICE_FLAG.D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        var hr = PInvoke.D3D11CreateDevice(null, D3D_DRIVER_TYPE.D3D_DRIVER_TYPE_HARDWARE, HMODULE.Null, flags, null, 0, PInvoke.D3D11_SDK_VERSION, &d3d, null, null);
        if (hr.Failed)
        {
            // A machine without a usable GPU driver still composes with the software rasterizer.
            hr = PInvoke.D3D11CreateDevice(null, D3D_DRIVER_TYPE.D3D_DRIVER_TYPE_WARP, HMODULE.Null, flags, null, 0, PInvoke.D3D11_SDK_VERSION, &d3d, null, null);
        }
        hr.ThrowOnFailure();
        _d3d = d3d;

        IDXGIDevice* dxgi;
        var dxgiId = IDXGIDevice.IID_Guid;
        ((IUnknown*)_d3d)->QueryInterface(&dxgiId, (void**)&dxgi).ThrowOnFailure();
        _dxgi = dxgi;

        ID2D1Factory1* factory;
        var factoryId = ID2D1Factory1.IID_Guid;
        PInvoke.D2D1CreateFactory(D2D1_FACTORY_TYPE.D2D1_FACTORY_TYPE_SINGLE_THREADED, &factoryId, null, (void**)&factory).ThrowOnFailure();
        _factory = factory;

        ID2D1Device* d2d;
        _factory->CreateDevice(_dxgi, &d2d).ThrowOnFailure();
        _d2d = d2d;

        ID2D1DeviceContext* context;
        _d2d->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS.D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &context).ThrowOnFailure();
        Context = context;

        IDCompositionDevice* composition;
        var compositionId = IDCompositionDevice.IID_Guid;
        // Created from the Direct2D device: only then may a surface's BeginDraw hand out a Direct2D context.
        PInvoke.DCompositionCreateDevice2((IUnknown*)_d2d, &compositionId, (void**)&composition).ThrowOnFailure();
        Composition = composition;

        IDWriteFactory* text;
        var textId = IDWriteFactory.IID_Guid;
        PInvoke.DWriteCreateFactory(DWRITE_FACTORY_TYPE.DWRITE_FACTORY_TYPE_SHARED, &textId, (void**)&text).ThrowOnFailure();
        Text = text;

        PInvoke.CoCreateInstance(PInvoke.CLSID_WICImagingFactory, null, CLSCTX.CLSCTX_INPROC_SERVER, out IWICImagingFactory* wic).ThrowOnFailure();
        Imaging = wic;
    }

    /// <inheritdoc />
    public void Dispose()
    {
        Release(Imaging);
        Imaging = null;
        Release(Text);
        Text = null;
        Release(Composition);
        Composition = null;
        Release(Context);
        Context = null;
        Release(_d2d);
        _d2d = null;
        Release(_factory);
        _factory = null;
        Release(_dxgi);
        _dxgi = null;
        Release(_d3d);
        _d3d = null;
    }

    /// <summary>Releases a COM pointer if it is set.</summary>
    public static void Release<T>(T* pointer)
        where T : unmanaged
    {
        if (pointer is not null)
        {
            _ = ((IUnknown*)pointer)->Release();
        }
    }
}
