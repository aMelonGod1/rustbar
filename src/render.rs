use crate::theme::ThemeColors;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{PCWSTR, Result};
use windows::Win32::Foundation::{BOOL, D2DERR_RECREATE_TARGET, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetClassLongPtrW, SendMessageTimeoutW, DI_NORMAL, GCLP_HICON, GCLP_HICONSM, HICON,
    ICON_BIG, ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
};

/// Horizontal alignment for DirectWrite text rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Clickable region tracked during a frame for mouse hit-testing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRect {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitRect {
    pub const fn new(id: u32, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { id, x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Shared Direct2D1 + DirectWrite factories.
#[derive(Clone)]
pub struct D2dFactories {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
}

/// Creates a pair of Direct2D1 and DirectWrite factories.
pub fn create_factory() -> Result<D2dFactories> {
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        Ok(D2dFactories { d2d, dwrite })
    }
}

/// Returns the DPI scale factor for `hwnd` (e.g. `1.25` at 125% scaling).
pub fn get_window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        (dpi as f32) / 96.0
    }
}

/// Applies Windows 11 DWM visual attributes to `hwnd`:
/// - `DWMWA_USE_IMMERSIVE_DARK_MODE`
/// - `DWMWA_WINDOW_CORNER_PREFERENCE` (`DWMWCP_ROUND` or `DWMWCP_DONOTROUND`)
/// - `DWMWA_SYSTEMBACKDROP_TYPE` (`DWMSBT_TRANSIENTWINDOW` Acrylic or `DWMSBT_NONE`)
pub fn apply_window_style(hwnd: HWND, rounded: bool, acrylic: bool) {
    unsafe {
        let dark: BOOL = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        );

        let corner = if rounded {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );

        let backdrop = if acrylic {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
    }
}

fn with_alpha(mut color: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    color.a = a.clamp(0.0, 1.0);
    color
}

fn blend_color(base: D2D1_COLOR_F, overlay: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    D2D1_COLOR_F {
        r: base.r * inv + overlay.r * t,
        g: base.g * inv + overlay.g * t,
        b: base.b * inv + overlay.b * t,
        a: base.a * inv + overlay.a * t,
    }
}

/// Bounded LRU Direct2D1 window icon cache (max 64 entries, zero GDI/HICON leaks).
pub struct IconCache {
    max_entries: usize,
    entries: VecDeque<(isize, Option<ID2D1Bitmap>)>,
}

impl IconCache {
    pub const DEFAULT_CAPACITY: usize = 64;

    pub fn new(max_entries: usize) -> Self {
        let cap = max_entries.max(1);
        Self {
            max_entries: cap,
            entries: VecDeque::with_capacity(cap),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns a cached bitmap for `hwnd`, or extracts and caches it on miss.
    pub fn get_or_extract(
        &mut self,
        target: &ID2D1HwndRenderTarget,
        hwnd: HWND,
    ) -> Option<ID2D1Bitmap> {
        let key = hwnd.0 as isize;
        if key == 0 {
            return None;
        }

        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            if let Some(entry) = self.entries.remove(pos) {
                let bmp = entry.1.clone();
                self.entries.push_back(entry);
                return bmp;
            }
        }

        let extracted = extract_window_icon_bitmap(target, hwnd, 32);
        if self.entries.len() >= self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back((key, extracted.clone()));
        extracted
    }
}

fn query_window_hicon(hwnd: HWND) -> Option<HICON> {
    unsafe {
        for icon_type in [ICON_SMALL2, ICON_SMALL, ICON_BIG] {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(icon_type as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                50,
                Some(&mut result),
            );
            if ok.0 != 0 && result != 0 {
                return Some(HICON(result as *mut c_void));
            }
        }

        for index in [GCLP_HICONSM, GCLP_HICON] {
            let raw = GetClassLongPtrW(hwnd, index);
            if raw != 0 {
                return Some(HICON(raw as *mut c_void));
            }
        }
    }
    None
}

/// Converts a window's shared `HICON` into a premultiplied BGRA `ID2D1Bitmap`,
/// releasing all temporary GDI objects immediately before returning.
fn extract_window_icon_bitmap(
    target: &ID2D1HwndRenderTarget,
    hwnd: HWND,
    icon_px: u32,
) -> Option<ID2D1Bitmap> {
    let hicon = query_window_hicon(hwnd)?;
    let size = icon_px.clamp(16, 64);

    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return None;
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !b.0.is_null() && !bits.is_null() => b,
            _ => {
                let _ = DeleteDC(mem_dc);
                return None;
            }
        };

        let byte_len = (size * size * 4) as usize;
        std::ptr::write_bytes(bits as *mut u8, 0, byte_len);

        let old_obj = SelectObject(mem_dc, hbmp);
        let draw_ok = DrawIconEx(
            mem_dc,
            0,
            0,
            hicon,
            size as i32,
            size as i32,
            0,
            None,
            DI_NORMAL,
        )
        .is_ok();

        let mut pixels = if draw_ok {
            std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec()
        } else {
            Vec::new()
        };

        // Immediately release temporary GDI resources (never destroy shared window HICON).
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);

        if pixels.is_empty() {
            return None;
        }

        let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
        if has_alpha {
            // Premultiply RGB by alpha for Direct2D1 D2D1_ALPHA_MODE_PREMULTIPLIED.
            for px in pixels.chunks_exact_mut(4) {
                let a = px[3] as u16;
                px[0] = ((px[0] as u16 * a) / 255) as u8;
                px[1] = ((px[1] as u16 * a) / 255) as u8;
                px[2] = ((px[2] as u16 * a) / 255) as u8;
            }
        } else {
            // Legacy non-alpha icon fallback: mark visible non-black pixels opaque.
            for px in pixels.chunks_exact_mut(4) {
                if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                    px[3] = 255;
                }
            }
        }

        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };

        target
            .CreateBitmap(
                D2D_SIZE_U {
                    width: size,
                    height: size,
                },
                Some(pixels.as_ptr() as *const c_void),
                size * 4,
                &props,
            )
            .ok()
    }
}

/// Hardware-accelerated Direct2D1 + DirectWrite drawing surface bound to a Win32 `HWND`.
///
/// The render target DPI is pinned to `96.0` so drawing coordinates match physical client
/// pixels from `GetClientRect` and `WM_LBUTTONUP` 1:1. Use `dpi_scale()` to scale sizes
/// cleanly on HiDPI displays.
pub struct D2dSurface {
    hwnd: HWND,
    factories: D2dFactories,
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    icon_cache: IconCache,
    width: u32,
    height: u32,
}

impl D2dSurface {
    /// Creates a new `D2dSurface` for `hwnd` with initial pixel dimensions `(width, height)`.
    #[allow(dead_code)]
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let factories = create_factory()?;
        Self::with_factories(hwnd, width, height, factories)
    }

    /// Creates a new `D2dSurface` reusing existing `D2dFactories`.
    pub fn with_factories(
        hwnd: HWND,
        width: u32,
        height: u32,
        factories: D2dFactories,
    ) -> Result<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let (target, brush) = Self::create_target(&factories.d2d, hwnd, w, h)?;
        Ok(Self {
            hwnd,
            factories,
            target,
            brush,
            icon_cache: IconCache::new(IconCache::DEFAULT_CAPACITY),
            width: w,
            height: h,
        })
    }

    fn create_target(
        d2d: &ID2D1Factory,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)> {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };

        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };

        unsafe {
            let target = d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
            target.SetDpi(96.0, 96.0);
            let white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            let brush = target.CreateSolidColorBrush(&white, None)?;
            Ok((target, brush))
        }
    }

    /// Resizes the render target backing store in physical pixels.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        self.width = w;
        self.height = h;
        let size = D2D_SIZE_U {
            width: w,
            height: h,
        };
        unsafe { self.target.Resize(&size) }
    }

    pub fn width(&self) -> f32 {
        self.width as f32
    }

    pub fn height(&self) -> f32 {
        self.height as f32
    }

    pub fn dpi_scale(&self) -> f32 {
        get_window_dpi_scale(self.hwnd)
    }

    pub fn begin_draw(&self) {
        unsafe {
            self.target.BeginDraw();
        }
    }

    /// Finishes the frame. Automatically recreates the render target on `D2DERR_RECREATE_TARGET`.
    pub fn end_draw(&mut self) -> Result<()> {
        let res = unsafe { self.target.EndDraw(None, None) };
        if let Err(ref e) = res {
            if e.code() == D2DERR_RECREATE_TARGET {
                self.icon_cache.clear();
                let (target, brush) =
                    Self::create_target(&self.factories.d2d, self.hwnd, self.width, self.height)?;
                self.target = target;
                self.brush = brush;
                return Ok(());
            }
        }
        res
    }

    /// Draws the cached Direct2D1 icon for `hwnd` at `(x, y)` scaled to `size x size`.
    /// Returns `true` if an icon was drawn, or `false` if unavailable.
    pub fn draw_window_icon(&mut self, hwnd: HWND, x: f32, y: f32, size: f32) -> bool {
        if size <= 0.0 {
            return false;
        }
        let Some(bitmap) = self.icon_cache.get_or_extract(&self.target, hwnd) else {
            return false;
        };
        let dest = D2D_RECT_F {
            left: x.round(),
            top: y.round(),
            right: (x + size).round(),
            bottom: (y + size).round(),
        };
        unsafe {
            self.target.DrawBitmap(
                &bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        true
    }

    /// Clears all cached window icon bitmaps.
    pub fn clear_icon_cache(&mut self) {
        self.icon_cache.clear();
    }

    pub fn clear(&self, color: D2D1_COLOR_F) {
        unsafe {
            self.target.Clear(Some(&color));
        }
    }

    #[allow(dead_code)]
    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F) {
        let rect = D2D_RECT_F {
            left: x.round(),
            top: y.round(),
            right: (x + w).round(),
            bottom: (y + h).round(),
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRectangle(&rect, &self.brush);
        }
    }

    pub fn fill_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: D2D1_COLOR_F,
    ) {
        let left = x.round();
        let top = y.round();
        let right = (x + w).round();
        let bottom = (y + h).round();
        let max_r = ((right - left).min(bottom - top) * 0.5).max(0.0);
        let r = radius.clamp(0.0, max_r);
        let rrect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRoundedRectangle(&rrect, &self.brush);
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        stroke_width: f32,
        color: D2D1_COLOR_F,
    ) {
        // Half-pixel inset keeps 1px borders razor-sharp at 100%/125% DPI without edge clipping.
        let inset = (stroke_width * 0.5).max(0.5);
        let left = x.round() + inset;
        let top = y.round() + inset;
        let right = (x + w).round() - inset;
        let bottom = (y + h).round() - inset;
        if right <= left || bottom <= top {
            return;
        }
        let max_r = ((right - left).min(bottom - top) * 0.5).max(0.0);
        let r = radius.clamp(0.0, max_r);
        let rrect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target
                .DrawRoundedRectangle(&rrect, &self.brush, stroke_width, None);
        }
    }

    pub fn draw_line(
        &self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_width: f32,
        color: D2D1_COLOR_F,
    ) {
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &self.brush,
                stroke_width,
                None,
            );
        }
    }

    /// Draws a sleek pill toggle switch with a crisp thumb indicator.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_toggle(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        on: bool,
        hovered: bool,
        theme: &ThemeColors,
    ) {
        let radius = h * 0.5;
        let track_color = if on {
            if hovered {
                blend_color(theme.accent, theme.text, 0.16)
            } else {
                theme.accent
            }
        } else if hovered {
            blend_color(theme.surface, theme.text, 0.12)
        } else {
            theme.surface
        };

        self.fill_rounded_rect(x, y, w, h, radius, track_color);

        let border_color = if on {
            with_alpha(theme.accent, 0.9)
        } else if hovered {
            with_alpha(theme.text_muted, 0.7)
        } else {
            theme.border
        };
        self.stroke_rounded_rect(x, y, w, h, radius, 1.0, border_color);

        let pad = (h * 0.15).clamp(2.5, 4.0);
        let thumb_size = (h - pad * 2.0).max(4.0);
        let thumb_x = if on { x + w - pad - thumb_size } else { x + pad };
        let thumb_y = y + pad;
        let thumb_color = if on {
            D2D1_COLOR_F {
                r: 0.08,
                g: 0.10,
                b: 0.14,
                a: 1.0,
            }
        } else {
            theme.text
        };
        self.fill_rounded_rect(
            thumb_x,
            thumb_y,
            thumb_size,
            thumb_size,
            thumb_size * 0.5,
            thumb_color,
        );
    }

    /// Draws a crisp rounded pill button with active and hover styling.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_pill_button(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        active: bool,
        hovered: bool,
        theme: &ThemeColors,
        font_size: f32,
    ) {
        let radius = (theme.corner_radius * 0.65).clamp(4.0, h * 0.5);
        let bg_color = if active {
            let tint = if hovered { 0.34 } else { 0.24 };
            blend_color(theme.surface, theme.accent, tint)
        } else if hovered {
            blend_color(theme.surface, theme.text, 0.10)
        } else {
            theme.surface
        };
        let border_color = if active {
            with_alpha(theme.accent, 0.85)
        } else if hovered {
            with_alpha(theme.accent, 0.55)
        } else {
            theme.border
        };
        let text_color = if active { theme.accent } else { theme.text };

        self.fill_rounded_rect(x, y, w, h, radius, bg_color);
        self.stroke_rounded_rect(x, y, w, h, radius, 1.0, border_color);
        self.draw_text(
            label,
            x + 6.0,
            y,
            (w - 12.0).max(1.0),
            h,
            theme.font_family,
            font_size,
            active,
            text_color,
            TextAlign::Center,
        );
    }

    /// Draws a circular/rounded color swatch with selection and hover rings.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_color_swatch(
        &self,
        x: f32,
        y: f32,
        size: f32,
        color: D2D1_COLOR_F,
        selected: bool,
        hovered: bool,
        theme: &ThemeColors,
    ) {
        let outer_r = size * 0.5;
        if selected {
            self.stroke_rounded_rect(x, y, size, size, outer_r, 2.0, theme.text);
        } else if hovered {
            self.stroke_rounded_rect(
                x,
                y,
                size,
                size,
                outer_r,
                1.5,
                with_alpha(theme.text_muted, 0.85),
            );
        }

        let inset = if selected || hovered { 3.5 } else { 2.0 };
        let inner = (size - inset * 2.0).max(4.0);
        self.fill_rounded_rect(x + inset, y + inset, inner, inner, inner * 0.5, color);
        self.stroke_rounded_rect(
            x + inset,
            y + inset,
            inner,
            inner,
            inner * 0.5,
            1.0,
            with_alpha(theme.border, 0.65),
        );
    }

    /// Draws a rounded horizontal progress bar (`fraction` clamped to `0.0..=1.0`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_progress_bar(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fraction: f32,
        fill_color: D2D1_COLOR_F,
        theme: &ThemeColors,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let radius = h * 0.5;
        let track = with_alpha(theme.surface, 0.9);
        self.fill_rounded_rect(x, y, w, h, radius, track);
        self.stroke_rounded_rect(x, y, w, h, radius, 1.0, with_alpha(theme.border, 0.6));

        let frac = fraction.clamp(0.0, 1.0);
        let fill_w = (w * frac).round();
        if fill_w >= 2.0 {
            self.fill_rounded_rect(x, y, fill_w, h, radius, fill_color);
        }
    }

    /// Draws a bold section header label with a subtle divider underline.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_section_header(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        theme: &ThemeColors,
        font_size: f32,
    ) {
        self.draw_text(
            text,
            x,
            y,
            w,
            (h - 4.0).max(1.0),
            theme.font_family,
            font_size,
            true,
            theme.accent,
            TextAlign::Left,
        );
        let line_y = (y + h - 1.5).round() + 0.5;
        self.draw_line(x, line_y, x + w, line_y, 1.0, with_alpha(theme.border, 0.55));
    }

    /// Draws a compact tinted status/category badge pill.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_badge(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        badge_color: D2D1_COLOR_F,
        theme: &ThemeColors,
        font_size: f32,
    ) {
        let radius = h * 0.5;
        let fill = blend_color(theme.surface, badge_color, 0.22);
        self.fill_rounded_rect(x, y, w, h, radius, fill);
        self.stroke_rounded_rect(x, y, w, h, radius, 1.0, with_alpha(badge_color, 0.75));
        self.draw_text(
            label,
            x + 4.0,
            y,
            (w - 8.0).max(1.0),
            h,
            theme.font_family,
            font_size,
            true,
            badge_color,
            TextAlign::Center,
        );
    }

    fn create_text_format(
        &self,
        font_family: &str,
        font_size: f32,
        bold: bool,
        align: TextAlign,
    ) -> Result<IDWriteTextFormat> {
        let family_w: Vec<u16> = font_family.encode_utf16().chain(Some(0)).collect();
        let locale_w: Vec<u16> = "en-us".encode_utf16().chain(Some(0)).collect();
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };

        unsafe {
            let format = self.factories.dwrite.CreateTextFormat(
                PCWSTR(family_w.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font_size.max(1.0),
                PCWSTR(locale_w.as_ptr()),
            )?;

            let text_align = match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            format.SetTextAlignment(text_align)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            if let Ok(ellipsis) = self.factories.dwrite.CreateEllipsisTrimmingSign(&format) {
                let _ = format.SetTrimming(&trimming, &ellipsis);
            }

            Ok(format)
        }
    }

    /// Draws single-line clipped text vertically centered inside `(x, y, w, h)` with ellipsis trimming.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        font_family: &str,
        font_size: f32,
        bold: bool,
        color: D2D1_COLOR_F,
        align: TextAlign,
    ) {
        if text.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let Ok(format) = self.create_text_format(font_family, font_size, bold, align) else {
            return;
        };
        let text_w: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawText(
                &text_w,
                &format,
                &rect,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Measures the rendered `(width, height)` of `text` in pixels.
    pub fn measure_text(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        bold: bool,
    ) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, font_size);
        }
        let Ok(format) = self.create_text_format(font_family, font_size, bold, TextAlign::Left)
        else {
            return (0.0, font_size);
        };
        let text_w: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self
                .factories
                .dwrite
                .CreateTextLayout(&text_w, &format, 10_000.0, 10_000.0)
            else {
                return (0.0, font_size);
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                (metrics.widthIncludingTrailingWhitespace, metrics.height)
            } else {
                (0.0, font_size)
            }
        }
    }
}
