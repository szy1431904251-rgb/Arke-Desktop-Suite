use crate::TextStyle;
use arke_core::Color;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteInlineObject, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIDevice3, IDXGIFactory2, IDXGISurface,
    IDXGISwapChain1,
};
use windows::core::{HSTRING, Interface, Result};

pub struct FluentRenderer {
    hwnd: HWND,
    pub width_px: u32,
    pub height_px: u32,
    pub dpi: f32,
    _d3d_device: ID3D11Device,
    dxgi_device: IDXGIDevice,
    pub d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    pub d2d_ctx: ID2D1DeviceContext,
    pub dwrite_factory: IDWriteFactory,
    swap_chain: IDXGISwapChain1,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    target_bitmap: Option<ID2D1Bitmap1>,
    pub brush: ID2D1SolidColorBrush,

    pub fmt_title: IDWriteTextFormat,
    pub fmt_heading: IDWriteTextFormat,
    pub fmt_body: IDWriteTextFormat,
    pub fmt_body_medium: IDWriteTextFormat,
    pub fmt_caption: IDWriteTextFormat,
    pub fmt_mono: IDWriteTextFormat,
    pub fmt_mono_small: IDWriteTextFormat,
    pub fmt_hero: IDWriteTextFormat,
    pub ellipsis_trim: IDWriteInlineObject,
}

impl FluentRenderer {
    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> Result<Self> {
        let width_px = width_px.max(1);
        let height_px = height_px.max(1);
        let dpi = dpi.max(96.0);

        let d3d_device = create_d3d_device()?;
        let dxgi_device: IDXGIDevice = d3d_device.cast()?;
        let dxgi_adapter = unsafe { dxgi_device.GetAdapter()? };
        let dxgi_factory: IDXGIFactory2 = unsafe { dxgi_adapter.GetParent()? };

        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        let d2d_ctx =
            unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        // Grayscale AA avoids ClearType color fringing over premultiplied Mica alpha!
        unsafe {
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            d2d_ctx.SetDpi(dpi, dpi);
        }

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width_px,
            Height: height_px,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap_chain = unsafe {
            dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &sc_desc, None)?
        };

        let dcomp_device: IDCompositionDevice =
            unsafe { DCompositionCreateDevice(&dxgi_device)? };
        let dcomp_target = unsafe { dcomp_device.CreateTargetForHwnd(hwnd, true)? };
        let dcomp_visual = unsafe { dcomp_device.CreateVisual()? };
        unsafe {
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;
        }

        let brush = unsafe {
            d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?
        };

        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let fmt_title = make_format(&dwrite_factory, "Microsoft YaHei UI", 16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let fmt_heading = make_format(&dwrite_factory, "Microsoft YaHei UI", 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let fmt_body = make_format(&dwrite_factory, "Microsoft YaHei UI", 12.5, DWRITE_FONT_WEIGHT_NORMAL)?;
        let fmt_body_medium = make_format(&dwrite_factory, "Microsoft YaHei UI", 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let fmt_caption = make_format(&dwrite_factory, "Microsoft YaHei UI", 11.0, DWRITE_FONT_WEIGHT_NORMAL)?;
        let fmt_mono = make_format(&dwrite_factory, "Cascadia Mono", 12.0, DWRITE_FONT_WEIGHT_NORMAL)
            .or_else(|_| make_format(&dwrite_factory, "Consolas", 12.0, DWRITE_FONT_WEIGHT_NORMAL))?;
        let fmt_mono_small = make_format(&dwrite_factory, "Cascadia Mono", 11.0, DWRITE_FONT_WEIGHT_NORMAL)
            .or_else(|_| make_format(&dwrite_factory, "Consolas", 11.0, DWRITE_FONT_WEIGHT_NORMAL))?;
        let fmt_hero = make_format(&dwrite_factory, "Microsoft YaHei UI", 28.0, DWRITE_FONT_WEIGHT_BOLD)?;

        let ellipsis_trim = unsafe { dwrite_factory.CreateEllipsisTrimmingSign(&fmt_body)? };

        let mut this = Self {
            hwnd,
            width_px,
            height_px,
            dpi,
            _d3d_device: d3d_device,
            dxgi_device,
            d2d_factory,
            _d2d_device: d2d_device,
            d2d_ctx,
            dwrite_factory,
            swap_chain,
            dcomp_device,
            _dcomp_target: dcomp_target,
            _dcomp_visual: dcomp_visual,
            target_bitmap: None,
            brush,
            fmt_title,
            fmt_heading,
            fmt_body,
            fmt_body_medium,
            fmt_caption,
            fmt_mono,
            fmt_mono_small,
            fmt_hero,
            ellipsis_trim,
        };
        this.bind_backbuffer()?;
        Ok(this)
    }

    pub fn logical_size(&self) -> (f32, f32) {
        let scale = self.dpi / 96.0;
        (
            self.width_px as f32 / scale,
            self.height_px as f32 / scale,
        )
    }

    pub fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    pub fn format_for(&self, style: TextStyle) -> &IDWriteTextFormat {
        match style {
            TextStyle::Title => &self.fmt_title,
            TextStyle::Heading => &self.fmt_heading,
            TextStyle::Body => &self.fmt_body,
            TextStyle::BodyMedium => &self.fmt_body_medium,
            TextStyle::Caption => &self.fmt_caption,
            TextStyle::Mono => &self.fmt_mono,
            TextStyle::MonoSmall => &self.fmt_mono_small,
            TextStyle::HeroNumber => &self.fmt_hero,
        }
    }

    pub fn set_brush(&self, c: Color) {
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            });
        }
    }

    fn bind_backbuffer(&mut self) -> Result<()> {
        let surface: IDXGISurface = unsafe { self.swap_chain.GetBuffer(0)? };
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: self.dpi,
            dpiY: self.dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let bitmap = unsafe { self.d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))? };
        unsafe {
            self.d2d_ctx.SetDpi(self.dpi, self.dpi);
            self.d2d_ctx.SetTarget(&bitmap);
        }
        self.target_bitmap = Some(bitmap);
        Ok(())
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) -> Result<()> {
        let width_px = width_px.max(1);
        let height_px = height_px.max(1);
        let dpi = dpi.max(96.0);
        if width_px == self.width_px && height_px == self.height_px && (dpi - self.dpi).abs() < 0.1
        {
            return Ok(());
        }
        self.width_px = width_px;
        self.height_px = height_px;
        self.dpi = dpi;
        unsafe {
            self.d2d_ctx.SetTarget(None);
        }
        self.target_bitmap = None;
        unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                width_px,
                height_px,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                Default::default(),
            )?;
        }
        self.bind_backbuffer()?;
        unsafe {
            self.dcomp_device.Commit()?;
        }
        Ok(())
    }

    pub fn begin_draw(&self) {
        unsafe {
            self.d2d_ctx.BeginDraw();
        }
    }

    /// Ends the frame and presents it. Returns `Ok(true)` if device lost and caller should recreate.
    pub fn end_draw(&self) -> Result<bool> {
        let end = unsafe { self.d2d_ctx.EndDraw(None, None) };
        if let Err(err) = end {
            if is_device_lost(err.code().0) {
                return Ok(true);
            }
            return Err(err);
        }
        let hr = unsafe { self.swap_chain.Present(0, Default::default()) };
        if hr.is_err() {
            if is_device_lost(hr.0) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn recreate(&mut self) -> Result<()> {
        let new_r = Self::new(self.hwnd, self.width_px, self.height_px, self.dpi)?;
        *self = new_r;
        Ok(())
    }

    /// Trims GPU staging memory when hidden to tray.
    pub fn trim(&self) {
        if let Ok(dxgi3) = self.dxgi_device.cast::<IDXGIDevice3>() {
            unsafe {
                dxgi3.Trim();
            }
        }
    }
}

fn is_device_lost(hr: i32) -> bool {
    // DXGI_ERROR_DEVICE_REMOVED (0x887A0005), DXGI_ERROR_DEVICE_RESET (0x887A0007), D2DERR_RECREATE_TARGET (0x8899000C)
    matches!(hr as u32, 0x887A0005 | 0x887A0007 | 0x8899000C)
}

fn create_d3d_device() -> Result<ID3D11Device> {
    let levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let mut device = None;
    let hw = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    if hw.is_ok() {
        if let Some(d) = device {
            return Ok(d);
        }
    }
    let mut warp_device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut warp_device),
            None,
            None,
        )?;
    }
    warp_device.ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))
}

fn make_format(
    factory: &IDWriteFactory,
    family: &str,
    size_dip: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat> {
    let fam = HSTRING::from(family);
    let loc = HSTRING::from("zh-CN");
    let fmt = unsafe {
        factory.CreateTextFormat(
            &fam,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_dip,
            &loc,
        )?
    };
    unsafe {
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    Ok(fmt)
}
