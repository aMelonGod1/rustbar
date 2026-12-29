use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, RegisterClassExW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HMENU,
    HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_DESTROY,
    WM_ERASEBKGND, WM_PAINT, WM_SIZE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::{AppConfig, HudCorner};
use crate::render::{apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, TextAlign};
use crate::telemetry::SystemStats;
use crate::theme::theme_for_config;

struct HudInner {
    surface: Option<D2dSurface>,
    config: AppConfig,
    stats: SystemStats,
    visible: bool,
}

thread_local! {
    static HUD_STATE: RefCell<Option<HudInner>> = const { RefCell::new(None) };
}

pub struct GamingHud {
    hwnd: HWND,
}

impl GamingHud {
    pub fn create(factories: D2dFactories, config: &AppConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarGamingHudClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(hud_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_hud_rect(config.hud_corner, 1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED,
                class_name,
                w!("rustbar hud"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                HMENU::default(),
                hinstance,
                None,
            )?;

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 232, LWA_ALPHA);

            let s = get_window_dpi_scale(hwnd);
            let (rx, ry, rw, rh) = compute_hud_rect(config.hud_corner, s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, SWP_NOACTIVATE);

            apply_window_style(hwnd, true, false);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            HUD_STATE.with(|cell| {
                *cell.borrow_mut() = Some(HudInner {
                    surface,
                    config: config.clone(),
                    stats: SystemStats::default(),
                    visible: false,
                });
            });

            Ok(Self { hwnd })
        }
    }

    pub fn update(&self, config: &AppConfig, stats: &SystemStats) {
        let mut need_reposition = false;
        let mut is_visible = false;
        HUD_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if inner.config.hud_corner != config.hud_corner {
                        need_reposition = true;
                    }
                    inner.config = config.clone();
                    inner.stats = stats.clone();
                    is_visible = inner.visible;
                }
            }
        });

        if need_reposition {
            self.reposition(config.hud_corner);
        }

        if is_visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn reposition(&self, corner: HudCorner) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_hud_rect(corner, s);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn show(&self) {
        HUD_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.visible = true;
                }
            }
        });
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&self) {
        HUD_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.visible = false;
                }
            }
        });
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn destroy(&self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        HUD_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn compute_hud_rect(corner: HudCorner, scale: f32) -> (i32, i32, i32, i32) {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mon = unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        }
    };

    let w = (410.0 * scale).round() as i32;
    let h = (32.0 * scale).round() as i32;
    let margin = (14.0 * scale).round() as i32;
    let (x, y) = match corner {
        HudCorner::TopLeft => (mon.left + margin, mon.top + margin),
        HudCorner::TopRight => (mon.right - w - margin, mon.top + margin),
        HudCorner::BottomLeft => (mon.left + margin, mon.bottom - h - margin),
        HudCorner::BottomRight => (mon.right - w - margin, mon.bottom - h - margin),
    };
    (x, y, w, h)
}

fn paint_hud(inner: &mut HudInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config(&inner.config);
    let radius = (theme.corner_radius * 0.65 * s).clamp(4.0, h * 0.5);

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.2 * s, theme.accent_alt);

    surface.fill_rounded_rect(
        8.0 * s,
        (h - 14.0 * s) * 0.5,
        4.0 * s,
        14.0 * s,
        2.0 * s,
        theme.accent_alt,
    );

    let mut parts: Vec<String> = Vec::with_capacity(4);
    if inner.config.hud_show_fps {
        parts.push(match inner.stats.fps {
            Some(f) => format!("FPS {:>3}", f),
            None => "FPS  --".to_string(),
        });
    }
    if inner.config.hud_show_gpu {
        parts.push(match (inner.stats.gpu_percent, inner.stats.gpu_temp_c) {
            (Some(pct), Some(temp)) => format!("GPU {:>2}% ({}°C)", pct, temp),
            (Some(pct), None) => format!("GPU {:>2}%", pct),
            (None, Some(temp)) => format!("GPU {}°C", temp),
            (None, None) => "GPU --%".to_string(),
        });
    }
    if inner.config.hud_show_cpu {
        parts.push(format!("CPU {:>2.0}%", inner.stats.cpu_percent));
    }
    if inner.config.hud_show_ram {
        parts.push(format!("RAM {:.1} GB", inner.stats.ram_used_gb));
    }

    let line = if parts.is_empty() {
        "GAME MODE ACTIVE".to_string()
    } else {
        parts.join("  |  ")
    };

    surface.draw_text(
        &line,
        18.0 * s,
        0.0,
        (w - 26.0 * s).max(10.0),
        h,
        "Consolas",
        12.0 * s,
        true,
        theme.text,
        TextAlign::Left,
    );

    let _ = surface.end_draw();
}

unsafe extern "system" fn hud_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                HUD_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            if let Some(ref mut surf) = inner.surface {
                                let _ = surf.resize(w, h);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            HUD_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            paint_hud(inner);
                        }
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
