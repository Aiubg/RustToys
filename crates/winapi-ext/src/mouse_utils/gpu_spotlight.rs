use super::overlay::{Layer, Mask};
use rusttoys_core::RgbColor;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FILL_MODE_ALTERNATE,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_UNIT_MODE_PIXELS, D2D1CreateFactory,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry, ID2D1RectangleGeometry, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{ITaskbarList2, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Interface, w};

/// Hardware-accelerated Direct2D + DirectComposition spotlight surface with
/// transparent software GDI fallback if GPU initialization fails.
#[derive(Default)]
pub(super) struct SpotlightSurface {
    gpu: Option<GpuSpotlight>,
    gpu_unavailable: bool,
    fallback: Layer,
}

impl SpotlightSurface {
    pub(super) fn draw(&mut self, mask: Mask, bounds: RECT, pt: POINT, fade: f32) {
        if !self.gpu_unavailable {
            let needs_create = self.gpu.as_ref().is_none_or(|g| g.bounds != bounds);
            if needs_create {
                self.gpu = None;
                match GpuSpotlight::new(bounds) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => {
                        crate::trace_error("gpu spotlight init", error);
                        self.gpu_unavailable = true;
                    }
                }
            }
            if let Some(gpu) = &mut self.gpu {
                match gpu.draw(&mask, pt, fade) {
                    Ok(()) => return,
                    Err(error) => {
                        crate::trace_error("gpu spotlight draw", error);
                        self.gpu = None;
                    }
                }
            }
        }
        self.fallback.spotlight(mask, bounds, pt, fade);
    }

    pub(super) fn hide(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.hide();
        }
        self.fallback.hide();
    }

    pub(super) fn release(&mut self) {
        self.gpu = None;
        self.fallback.hide();
    }
}

struct GpuSpotlight {
    hwnd: HWND,
    bounds: RECT,
    d2d_factory: ID2D1Factory1,
    dc: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    rect_geo: ID2D1RectangleGeometry,
    bg_brush: ID2D1SolidColorBrush,
    tint_brush: ID2D1SolidColorBrush,
    shown: bool,
}

impl Drop for GpuSpotlight {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn color_f(c: RgbColor, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Tells the Windows shell explicitly that this overlay is NOT a fullscreen app,
/// preventing `explorer.exe` from demoting the taskbar (`Shell_TrayWnd`) behind other windows.
pub(super) fn mark_not_fullscreen(hwnd: HWND) {
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(taskbar) =
            CoCreateInstance::<_, ITaskbarList2>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        {
            let _ = taskbar.HrInit();
            let _ = taskbar.MarkFullscreenWindow(hwnd, false);
        }
        if initialized {
            CoUninitialize();
        }
    }
}

fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut device: Option<ID3D11Device> = None;
        let res = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        if res.is_ok()
            && let Some(device) = device
        {
            return Ok(device);
        }
    }
    Err(windows::core::Error::from_hresult(
        windows::Win32::Foundation::E_FAIL,
    ))
}

impl GpuSpotlight {
    fn new(bounds: RECT) -> windows::core::Result<Self> {
        let width = (bounds.right - bounds.left).max(1);
        let height = (bounds.bottom - bounds.top).max(1);

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                None,
                WS_POPUP,
                bounds.left,
                bounds.top,
                width,
                height,
                None,
                None,
                None,
                None,
            )?
        };
        mark_not_fullscreen(hwnd);

        let init = (|| -> windows::core::Result<Self> {
            let d3d_device = create_d3d_device()?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = unsafe { dxgi_device.GetAdapter()? };
            let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };

            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width as u32,
                Height: height as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap_chain = unsafe {
                dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &swap_desc, None)?
            };

            let d2d_factory: ID2D1Factory1 =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
            let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
            let dc = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
            unsafe {
                dc.SetDpi(96.0, 96.0);
                dc.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }

            let surface: IDXGISurface = unsafe { swap_chain.GetBuffer(0)? };
            let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bitmap =
                unsafe { dc.CreateBitmapFromDxgiSurface(&surface, Some(&bitmap_props))? };
            unsafe { dc.SetTarget(&target_bitmap) };

            let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
            let target = unsafe { dcomp.CreateTargetForHwnd(hwnd, true)? };
            let visual = unsafe { dcomp.CreateVisual()? };
            unsafe {
                visual.SetContent(&swap_chain)?;
                target.SetRoot(&visual)?;
            }

            let full_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: width as f32,
                bottom: height as f32,
            };
            let rect_geo = unsafe { d2d_factory.CreateRectangleGeometry(&full_rect)? };
            let clear = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };
            let bg_brush = unsafe { dc.CreateSolidColorBrush(&clear, None)? };
            let tint_brush = unsafe { dc.CreateSolidColorBrush(&clear, None)? };

            Ok(Self {
                hwnd,
                bounds,
                d2d_factory,
                dc,
                swap_chain,
                dcomp,
                _target: target,
                _visual: visual,
                rect_geo,
                bg_brush,
                tint_brush,
                shown: false,
            })
        })();

        if init.is_err() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        init
    }

    fn hide(&mut self) {
        if self.shown {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            mark_not_fullscreen(self.hwnd);
            self.shown = false;
        }
    }

    fn draw(&mut self, mask: &Mask, pt: POINT, fade: f32) -> windows::core::Result<()> {
        let cx = (pt.x - self.bounds.left) as f32;
        let cy = (pt.y - self.bounds.top) as f32;
        let radius = mask.radius.clamp(1.0, 16384.0);
        let bg_alpha = (f32::from(mask.opacity) / 100.0) * fade.clamp(0.0, 1.0);

        let mut ellipse = D2D1_ELLIPSE {
            radiusX: radius,
            radiusY: radius,
            ..Default::default()
        };
        ellipse.point.x = cx;
        ellipse.point.y = cy;
        let ellipse_geo = unsafe { self.d2d_factory.CreateEllipseGeometry(&ellipse)? };
        let geometries: [Option<ID2D1Geometry>; 2] =
            [Some(self.rect_geo.cast()?), Some(ellipse_geo.cast()?)];
        let group = unsafe {
            self.d2d_factory
                .CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &geometries)?
        };

        let clear = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
        unsafe {
            self.bg_brush.SetColor(&color_f(mask.background, bg_alpha));
            self.dc.BeginDraw();
            self.dc.Clear(Some(&clear));
            if bg_alpha > 0.001 {
                self.dc.FillGeometry(&group, &self.bg_brush, None);
                if mask.tint != mask.background {
                    self.tint_brush
                        .SetColor(&color_f(mask.tint, bg_alpha * 0.22));
                    self.dc.DrawEllipse(&ellipse, &self.tint_brush, 1.5, None);
                }
            }
            self.dc.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
            if !self.shown {
                self.dcomp.Commit()?;
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
                mark_not_fullscreen(self.hwnd);
                self.shown = true;
            }
        }
        Ok(())
    }
}
