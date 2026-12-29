use crate::theme::ThemeColors;
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{PCWSTR, Result};
use windows::Win32::Foundation::{BOOL, D2DERR_RECREATE_TARGET, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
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
use windows::Win32::UI::HiDpi::GetDpiForWindow;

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
                let (target, brush) =
                    Self::create_target(&self.factories.d2d, self.hwnd, self.width, self.height)?;
                self.target = target;
                self.brush = brush;
                return Ok(());
            }
        }
        res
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

    /// Draws a sleek pill toggle switch with an animated-style thumb indicator.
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
