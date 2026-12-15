//! The GPU devices every surface shares on the UI thread: Direct3D 11 (hardware, WARP when no GPU
//! answers), Direct2D on top of it, `DirectComposition` for the foreground, DirectWrite for text and
//! WIC for decoding icon files. Created once; a lost device is rebuilt by the caller.

use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionSurface,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, Result};

use crate::units;

/// The shared devices.
pub struct Gfx {
    /// Direct3D 11 (BGRA capable).
    pub d3d: ID3D11Device,
    /// The Direct2D factory.
    pub d2d_factory: ID2D1Factory1,
    /// Direct2D over `d3d`.
    pub d2d: ID2D1Device,
    /// `DirectComposition` over `d2d`.
    pub dcomp: IDCompositionDesktopDevice,
    /// DirectWrite.
    pub dwrite: IDWriteFactory,
    /// WIC, for icon files.
    pub wic: IWICImagingFactory,
}

impl Gfx {
    /// Creates every device; `Err` when even WARP fails.
    pub fn new() -> Result<Self> {
        let d3d =
            create_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create_d3d(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        // SAFETY: plain factory and device creation; every out value is owned by the result.
        unsafe {
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?;
            let dcomp: IDCompositionDesktopDevice = DCompositionCreateDevice2(&d2d)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok(Self {
                d3d,
                d2d_factory,
                d2d,
                dcomp,
                dwrite,
                wic,
            })
        }
    }

    /// Whether the GPU device was removed (driver update, TDR): the caller rebuilds everything.
    #[must_use]
    pub fn lost(&self) -> bool {
        // SAFETY: a read-only query on a live device.
        unsafe { self.d3d.GetDeviceRemovedReason() }.is_err()
    }

    /// A premultiplied BGRA composition surface of `w` x `h` pixels (at least 1 x 1).
    pub fn surface(&self, w: u32, h: u32) -> Result<IDCompositionSurface> {
        // SAFETY: valid size and format; the surface is owned by the result.
        unsafe {
            self.dcomp.CreateSurface(
                w.max(1),
                h.max(1),
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }
    }

    /// A device context for one-off bitmap uploads.
    pub fn context(&self) -> Result<ID2D1DeviceContext> {
        // SAFETY: plain creation on a live device.
        unsafe {
            self.d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }
    }
}

fn create_d3d(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    // SAFETY: the out pointer outlives the call; the other outs are not asked for.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

/// Draws into the whole of `surface` (`w` x `h`) with `paint`, cleared to transparent first.
pub fn draw<F>(surface: &IDCompositionSurface, w: u32, h: u32, paint: F) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    let rect = RECT {
        left: 0,
        top: 0,
        right: i32::try_from(w).unwrap_or(i32::MAX),
        bottom: i32::try_from(h).unwrap_or(i32::MAX),
    };
    let mut offset = windows::Win32::Foundation::POINT::default();
    // SAFETY: BeginDraw hands out a context valid until EndDraw, which always runs below; the
    // offset is where the update rectangle sits inside the shared atlas.
    unsafe {
        let dc: ID2D1DeviceContext = surface.BeginDraw(Some(&raw const rect), &raw mut offset)?;
        dc.SetTransform(&windows_numerics::Matrix3x2::translation(
            units::f(offset.x),
            units::f(offset.y),
        ));
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        let painted = paint(&dc);
        let ended = surface.EndDraw();
        painted.and(ended)
    }
}

/// Uploads premultiplied BGRA pixels (`stride` bytes per row) as a Direct2D bitmap for `dc`.
pub fn bitmap(
    dc: &ID2D1DeviceContext,
    w: u32,
    h: u32,
    pixels: &[u8],
    stride: u32,
) -> Result<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    // SAFETY: `pixels` holds `stride * h` bytes (checked by the caller) and outlives the call.
    unsafe {
        dc.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(pixels.as_ptr().cast()),
            stride,
            &raw const props,
        )
    }
}

/// An sRGB colour with alpha, 0..1.
#[must_use]
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a,
    }
}

/// A palette colour (see [`crate::theme`]) at alpha `a`, 0..1.
#[must_use]
pub fn of(rgb: crate::theme::Rgb, a: f32) -> D2D1_COLOR_F {
    rgba(rgb[0], rgb[1], rgb[2], a)
}

thread_local! {
    static SHARED: std::cell::RefCell<Option<(std::rc::Weak<Gfx>, std::rc::Weak<crate::glass::engine::Host>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The UI thread's one set of devices, shared by the dock, the island and the top bar: each
/// Direct3D device brings its own driver threads and memory, and one device lets every surface
/// land in the same commit. A lost device is replaced on the next ask.
pub fn shared() -> Result<(std::rc::Rc<Gfx>, std::rc::Rc<crate::glass::engine::Host>)> {
    let alive = SHARED.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|(g, h)| Some((g.upgrade()?, h.upgrade()?)))
    });
    if let Some((gfx, host)) = alive.filter(|(g, _)| !g.lost()) {
        return Ok((gfx, host));
    }
    let gfx = std::rc::Rc::new(Gfx::new()?);
    let host = std::rc::Rc::new(crate::glass::engine::Host::new(&gfx)?);
    SHARED.with(|s| {
        *s.borrow_mut() = Some((std::rc::Rc::downgrade(&gfx), std::rc::Rc::downgrade(&host)));
    });
    Ok((gfx, host))
}
