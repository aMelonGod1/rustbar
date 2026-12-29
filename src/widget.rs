use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, RegisterClassExW,
    SendMessageW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HMENU, HTCAPTION, HWND_BOTTOM,
    IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCLBUTTONDOWN, WM_PAINT,
    WM_SIZE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::config::AppConfig;
use crate::render::{apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, TextAlign};
use crate::telemetry::SystemStats;
use crate::theme::theme_for_config;

struct WidgetInner {
    surface: Option<D2dSurface>,
    config: AppConfig,
    stats: SystemStats,
    visible: bool,
}

thread_local! {
    static WIDGET_STATE: RefCell<Option<WidgetInner>> = const { RefCell::new(None) };
}

pub struct DesktopWidget {
    hwnd: HWND,
}

impl DesktopWidget {
    pub fn create(
        factories: D2dFactories,
        config: &AppConfig,
        initially_visible: bool,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarDesktopWidgetClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(widget_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_widget_rect(1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("rustbar widget"),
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

            let s = get_window_dpi_scale(hwnd);
            let (rx, ry, rw, rh) = compute_widget_rect(s);
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                rx,
                ry,
                rw,
                rh,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );

            let colors = theme_for_config(config);
            apply_window_style(hwnd, true, colors.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            WIDGET_STATE.with(|cell| {
                *cell.borrow_mut() = Some(WidgetInner {
                    surface,
                    config: config.clone(),
                    stats: SystemStats::default(),
                    visible: initially_visible,
                });
            });

            if initially_visible {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(hwnd, None, false);
            }

            Ok(Self { hwnd })
        }
    }

    pub fn update(&self, config: &AppConfig, stats: &SystemStats) {
        let mut need_style = false;
        let mut is_visible = false;
        WIDGET_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if inner.config.theme != config.theme
                        || inner.config.use_acrylic != config.use_acrylic
                    {
                        need_style = true;
                    }
                    inner.config = config.clone();
                    inner.stats = stats.clone();
                    is_visible = inner.visible;
                }
            }
        });

        if need_style {
            let colors = theme_for_config(config);
            apply_window_style(self.hwnd, true, colors.use_acrylic);
        }

        if is_visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn show(&self) {
        WIDGET_STATE.with(|cell| {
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
        WIDGET_STATE.with(|cell| {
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
        WIDGET_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn compute_widget_rect(scale: f32) -> (i32, i32, i32, i32) {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work = unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    };

    let w = (264.0 * scale).round() as i32;
    let h = (196.0 * scale).round() as i32;
    let margin_x = (24.0 * scale).round() as i32;
    let margin_y = (68.0 * scale).round() as i32;
    let x = work.right - w - margin_x;
    let y = work.top + margin_y;
    (x, y, w, h)
}

fn format_widget_time(clock_24h: bool) -> (String, String) {
    let st = unsafe { GetLocalTime() };
    let weekday = match st.wDayOfWeek {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    };
    let month = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    let clock = if clock_24h {
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    } else {
        let (h12, ampm) = match st.wHour {
            0 => (12, "AM"),
            1..=11 => (st.wHour, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        format!("{}:{:02} {}", h12, st.wMinute, ampm)
    };
    (clock, format!("{}, {} {:02}", weekday, month, st.wDay))
}

fn paint_widget(inner: &mut WidgetInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config(&inner.config);
    let radius = theme.corner_radius * s;

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.2 * s, theme.border);

    let pad = 16.0 * s;
    let content_w = (w - pad * 2.0).max(10.0);

    // Top accent bar
    surface.fill_rounded_rect(pad, 12.0 * s, 36.0 * s, 4.0 * s, 2.0 * s, theme.accent);
    surface.draw_text(
        inner.config.theme.label(),
        pad + 44.0 * s,
        6.0 * s,
        content_w - 44.0 * s,
        16.0 * s,
        theme.font_family,
        10.5 * s,
        false,
        theme.text_muted,
        TextAlign::Right,
    );

    // Large clock
    let (clock, date) = format_widget_time(inner.config.clock_24h);
    let clock_font = if inner.config.clock_24h { 38.0 * s } else { 32.0 * s };
    surface.draw_text(
        &clock,
        pad,
        24.0 * s,
        content_w,
        52.0 * s,
        theme.font_family,
        clock_font,
        true,
        theme.text,
        TextAlign::Left,
    );

    // Date line
    surface.draw_text(
        &date,
        pad,
        74.0 * s,
        content_w,
        22.0 * s,
        theme.font_family,
        13.0 * s,
        false,
        theme.text_muted,
        TextAlign::Left,
    );

    // Divider
    let div_y = 104.0 * s;
    surface.draw_line(pad, div_y, w - pad, div_y, 1.0, theme.border);

    // CPU progress bar
    let cpu_pct = inner.stats.cpu_percent.clamp(0.0, 100.0);
    let cpu_y = 114.0 * s;
    surface.draw_text(
        "CPU",
        pad,
        cpu_y,
        60.0 * s,
        18.0 * s,
        theme.font_family,
        11.5 * s,
        true,
        theme.text_muted,
        TextAlign::Left,
    );
    surface.draw_text(
        &format!("{:.0}%", cpu_pct),
        pad,
        cpu_y,
        content_w,
        18.0 * s,
        theme.font_family,
        11.5 * s,
        true,
        theme.text,
        TextAlign::Right,
    );

    let bar_h = 7.0 * s;
    let bar_r = bar_h * 0.5;
    let cpu_bar_y = cpu_y + 20.0 * s;
    surface.fill_rounded_rect(pad, cpu_bar_y, content_w, bar_h, bar_r, theme.surface);
    let cpu_fill_w = (content_w * (cpu_pct / 100.0)).max(bar_h).min(content_w);
    let cpu_color = if cpu_pct >= 85.0 {
        theme.danger
    } else if cpu_pct >= 60.0 {
        theme.warn
    } else {
        theme.accent
    };
    if cpu_pct > 0.5 {
        surface.fill_rounded_rect(pad, cpu_bar_y, cpu_fill_w, bar_h, bar_r, cpu_color);
    }

    // RAM progress bar
    let ram_pct = (inner.stats.ram_percent as f32).clamp(0.0, 100.0);
    let ram_y = 152.0 * s;
    surface.draw_text(
        "RAM",
        pad,
        ram_y,
        60.0 * s,
        18.0 * s,
        theme.font_family,
        11.5 * s,
        true,
        theme.text_muted,
        TextAlign::Left,
    );
    let ram_txt = if inner.stats.ram_total_gb > 0.0 {
        format!(
            "{:.1}/{:.0} GB ({:.0}%)",
            inner.stats.ram_used_gb, inner.stats.ram_total_gb, ram_pct
        )
    } else {
        format!("{:.0}%", ram_pct)
    };
    surface.draw_text(
        &ram_txt,
        pad,
        ram_y,
        content_w,
        18.0 * s,
        theme.font_family,
        11.5 * s,
        false,
        theme.text,
        TextAlign::Right,
    );

    let ram_bar_y = ram_y + 20.0 * s;
    surface.fill_rounded_rect(pad, ram_bar_y, content_w, bar_h, bar_r, theme.surface);
    let ram_fill_w = (content_w * (ram_pct / 100.0)).max(bar_h).min(content_w);
    let ram_color = if ram_pct >= 85.0 {
        theme.danger
    } else if ram_pct >= 70.0 {
        theme.warn
    } else {
        theme.accent_alt
    };
    if ram_pct > 0.5 {
        surface.fill_rounded_rect(pad, ram_bar_y, ram_fill_w, bar_h, bar_r, ram_color);
    }

    let _ = surface.end_draw();
}

unsafe extern "system" fn widget_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let _ = ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            LRESULT(0)
        }
        WM_SIZE => {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                WIDGET_STATE.with(|cell| {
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
            WIDGET_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            paint_widget(inner);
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
