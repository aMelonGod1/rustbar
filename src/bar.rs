use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongW, LoadCursorW,
    PostMessageW, RegisterClassExW, SetCursor, SetWindowLongW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_NOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::config::{AppConfig, BarPosition};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, LayeredD2dSurface,
    TextAlign,
};
use crate::taskbar::OpenApp;
use crate::telemetry::{enumerate_monitors, format_net_rate, time_of_day_greeting, SystemStats};
use crate::theme::{theme_for_config_dynamic, ThemeColors};

pub const WM_APP_CMD: u32 = WM_APP + 10;
const WM_MOUSELEAVE: u32 = 0x02A3;

// Core commands shared across all modules
pub const CMD_TOGGLE_LAUNCHER: usize = 1;
pub const CMD_CYCLE_THEME: usize = 2;
pub const CMD_CYCLE_POSITION: usize = 3;
pub const CMD_TOGGLE_WIDGET: usize = 4;
pub const CMD_TOGGLE_GAME_MODE: usize = 5;
pub const CMD_TOGGLE_BORDERS: usize = 6;
pub const CMD_QUIT: usize = 7;
pub const CMD_OPEN_SETTINGS: usize = 8;
pub const CMD_ACTIVATE_APP: usize = 9;
pub const CMD_TOGGLE_FOLDERS: usize = 10;
pub const CMD_TOGGLE_MUTE: usize = 11;
pub const CMD_ADJUST_VOLUME: usize = 12;
pub const CMD_START_COLOR_PICKER: usize = 13;
pub const CMD_COLOR_PICKED: usize = 14;
pub const CMD_TOGGLE_ALWAYS_ON_TOP: usize = 15;
pub const CMD_OPEN_CLIPBOARD: usize = 16;
pub const CMD_SNAP_ZONE: usize = 17;
pub const CMD_TOAST_MESSAGE: usize = 18;

// Settings commands
pub const CMD_SET_THEME: usize = 20;
pub const CMD_SET_POSITION: usize = 21;
pub const CMD_SET_ACCENT: usize = 22;
pub const CMD_TOGGLE_ACRYLIC: usize = 23;
pub const CMD_STEP_RADIUS: usize = 24;
pub const CMD_STEP_OPACITY: usize = 25;
pub const CMD_STEP_HEIGHT: usize = 26;
pub const CMD_STEP_MARGIN: usize = 27;
pub const CMD_TOGGLE_HIDE_TASKBAR: usize = 28;
pub const CMD_TOGGLE_SHOW_APPS: usize = 29;
pub const CMD_TOGGLE_RUN_AT_STARTUP: usize = 30;
pub const CMD_TOGGLE_CLOCK_24H: usize = 31;
pub const CMD_TOGGLE_CLOCK_SECONDS: usize = 32;
pub const CMD_TOGGLE_SHOW_DATE: usize = 33;
pub const CMD_TOGGLE_SHOW_CPU: usize = 34;
pub const CMD_TOGGLE_SHOW_RAM: usize = 35;
pub const CMD_TOGGLE_SHOW_BATTERY: usize = 36;
pub const CMD_TOGGLE_SHOW_ACTIVE_TITLE: usize = 37;
pub const CMD_SET_HUD_CORNER: usize = 38;
pub const CMD_TOGGLE_GAME_HIDE_BAR: usize = 39;
pub const CMD_TOGGLE_GAME_POWER_BOOST: usize = 40;
pub const CMD_TOGGLE_HUD_ENABLED: usize = 41;
pub const CMD_TOGGLE_HUD_FPS: usize = 42;
pub const CMD_TOGGLE_HUD_GPU: usize = 43;
pub const CMD_TOGGLE_HUD_CPU: usize = 44;
pub const CMD_TOGGLE_HUD_RAM: usize = 45;

// v3.0 & v3.1 settings commands
pub const CMD_TOGGLE_DYNAMIC_BAR: usize = 46;
pub const CMD_CYCLE_MONITOR: usize = 47;
pub const CMD_TOGGLE_SHOW_NETWORK: usize = 48;
pub const CMD_TOGGLE_SHOW_VOLUME: usize = 49;
pub const CMD_TOGGLE_SHOW_FOLDERS: usize = 50;
pub const CMD_TOGGLE_FOLDER_SORT: usize = 51;
pub const CMD_TOGGLE_WIDGET_NET: usize = 52;
pub const CMD_TOGGLE_AUTO_GAME: usize = 53;
pub const CMD_STEP_SNAP_GAP: usize = 54;
pub const CMD_TOGGLE_ENABLE_CLIPBOARD: usize = 55;
pub const CMD_TOGGLE_ENABLE_PICKER: usize = 56;
pub const CMD_TOGGLE_ENABLE_TOP: usize = 57;
pub const CMD_TOGGLE_ENABLE_SNAP: usize = 58;
pub const CMD_EXPORT_PRESET: usize = 59;
pub const CMD_IMPORT_PRESET: usize = 60;
pub const CMD_RESET_DEFAULTS: usize = 61;
pub const CMD_TOGGLE_SHOW_DISK: usize = 62;
pub const CMD_TOGGLE_SHOW_GREETING: usize = 63;
pub const CMD_TOGGLE_ICON_ONLY_APPS: usize = 64;
pub const CMD_TOGGLE_RESERVE_SPACE: usize = 65;

const BTN_SEARCH: u32 = 1;
const BTN_FOLDERS: u32 = 2;
const BTN_VOLUME: u32 = 3;
const BTN_GAME: u32 = 4;
const BTN_SETTINGS: u32 = 5;
const BTN_APP_BASE: u32 = 100;

enum BarSurface {
    Layered(LayeredD2dSurface),
    Hwnd(D2dSurface),
}

struct BarInner {
    controller_hwnd: HWND,
    factories: D2dFactories,
    surface: Option<BarSurface>,
    screen_x: i32,
    screen_y: i32,
    config: AppConfig,
    stats: SystemStats,
    apps: Vec<OpenApp>,
    any_maximized: bool,
    game_mode: bool,
    hit_rects: Vec<HitRect>,
    app_hwnds: Vec<HWND>,
    hovered_id: Option<u32>,
    tracking_mouse: bool,
    visible: bool,
}

thread_local! {
    static BAR_STATE: RefCell<Option<BarInner>> = const { RefCell::new(None) };
}

pub struct StatusBar {
    hwnd: HWND,
}

impl StatusBar {
    pub fn create(
        controller_hwnd: HWND,
        factories: D2dFactories,
        config: &AppConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarStatusBarClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(bar_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let is_islands = config.position.is_islands();
            let mut ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if is_islands {
                ex_style |= WS_EX_LAYERED;
            }

            let (x, y, w, h) = compute_bar_rect(config, 1.0);
            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                w!("rustbar"),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                w,
                h,
                None,
                HMENU::default(),
                hinstance,
                None,
            )?;

            let dpi_scale = get_window_dpi_scale(hwnd);
            let (rx, ry, rw, rh) = compute_bar_rect(config, dpi_scale);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, SWP_NOACTIVATE);

            let surface = build_bar_surface(hwnd, rw, rh, config, false, &factories);

            BAR_STATE.with(|cell| {
                *cell.borrow_mut() = Some(BarInner {
                    controller_hwnd,
                    factories,
                    surface,
                    screen_x: rx,
                    screen_y: ry,
                    config: config.clone(),
                    stats: SystemStats::default(),
                    apps: Vec::new(),
                    any_maximized: false,
                    game_mode: false,
                    hit_rects: Vec::with_capacity(28),
                    app_hwnds: Vec::with_capacity(12),
                    hovered_id: None,
                    tracking_mouse: false,
                    visible: true,
                });
            });

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            trigger_bar_paint(hwnd);

            Ok(Self { hwnd })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn reserved_height_px(&self, config: &AppConfig) -> i32 {
        let scale = get_window_dpi_scale(self.hwnd);
        let h = ((config.bar_height.clamp(32, 56) as f32) * scale).round() as i32;
        let margin = if is_edge_pinned(config.position) {
            0
        } else {
            ((config.bar_margin.clamp(0, 24) as f32) * scale).round() as i32
        };
        h + margin
    }

    pub fn update(
        &self,
        config: &AppConfig,
        stats: &SystemStats,
        apps: &[OpenApp],
        any_maximized: bool,
        game_mode: bool,
    ) {
        let mut need_reposition = false;
        let mut need_mode_switch = false;
        let mut need_style = false;

        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if inner.config.position.is_islands() != config.position.is_islands() {
                        need_mode_switch = true;
                        need_reposition = true;
                    }
                    if inner.config.position != config.position
                        || inner.config.bar_height != config.bar_height
                        || inner.config.bar_margin != config.bar_margin
                        || inner.config.hide_windows_taskbar != config.hide_windows_taskbar
                        || inner.config.target_monitor != config.target_monitor
                    {
                        need_reposition = true;
                        need_style = true;
                    }
                    if inner.config.theme != config.theme
                        || inner.config.use_acrylic != config.use_acrylic
                        || inner.config.custom_accent != config.custom_accent
                        || inner.config.dynamic_bar_mode != config.dynamic_bar_mode
                        || inner.any_maximized != any_maximized
                    {
                        need_style = true;
                    }
                    inner.config = config.clone();
                    inner.stats = stats.clone();
                    inner.apps = apps.to_vec();
                    inner.any_maximized = any_maximized;
                    inner.game_mode = game_mode;
                }
            }
        });

        if need_mode_switch {
            self.switch_surface_mode(config, any_maximized);
        } else if need_reposition {
            self.reposition(config);
        } else if need_style && !config.position.is_islands() {
            let theme = theme_for_config_dynamic(config, any_maximized);
            let rounded = is_floating_classic(config.position);
            apply_window_style(self.hwnd, rounded, theme.use_acrylic);
        }

        trigger_bar_paint(self.hwnd);
    }

    fn switch_surface_mode(&self, config: &AppConfig, any_maximized: bool) {
        let scale = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_bar_rect(config, scale);
        let is_islands = config.position.is_islands();

        unsafe {
            let cur_ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let new_ex = if is_islands {
                cur_ex | WS_EX_LAYERED.0
            } else {
                cur_ex & !WS_EX_LAYERED.0
            };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, new_ex as i32);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.screen_x = x;
                    inner.screen_y = y;
                    // Drop old surface before creating new one
                    inner.surface = None;
                    inner.surface =
                        build_bar_surface(self.hwnd, w, h, config, any_maximized, &inner.factories);
                }
            }
        });
    }

    pub fn reposition(&self, config: &AppConfig) {
        let scale = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_bar_rect(config, scale);
        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.screen_x = x;
                    inner.screen_y = y;
                    if let Some(ref mut surf) = inner.surface {
                        match surf {
                            BarSurface::Layered(ls) => {
                                let _ = ls.resize(w.max(1) as u32, h.max(1) as u32);
                            }
                            BarSurface::Hwnd(hs) => {
                                let _ = hs.resize(w.max(1) as u32, h.max(1) as u32);
                            }
                        }
                    }
                }
            }
        });
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
        trigger_bar_paint(self.hwnd);
    }

    pub fn show(&self) {
        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.visible = true;
                }
            }
        });
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        trigger_bar_paint(self.hwnd);
    }

    pub fn hide(&self) {
        BAR_STATE.with(|cell| {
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
        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if let Some(ref mut surf) = inner.surface {
                        match surf {
                            BarSurface::Layered(ls) => ls.clear_icon_cache(),
                            BarSurface::Hwnd(hs) => hs.clear_icon_cache(),
                        }
                    }
                }
            }
        });
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        BAR_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn build_bar_surface(
    hwnd: HWND,
    w: i32,
    h: i32,
    config: &AppConfig,
    any_maximized: bool,
    factories: &D2dFactories,
) -> Option<BarSurface> {
    if config.position.is_islands() {
        // No DWM backdrop behind transparent gaps between floating islands
        apply_window_style(hwnd, false, false);
        LayeredD2dSurface::with_factories(hwnd, w.max(1) as u32, h.max(1) as u32, factories.clone())
            .ok()
            .map(BarSurface::Layered)
    } else {
        let theme = theme_for_config_dynamic(config, any_maximized);
        let rounded = is_floating_classic(config.position);
        apply_window_style(hwnd, rounded, theme.use_acrylic);
        D2dSurface::with_factories(hwnd, w.max(1) as u32, h.max(1) as u32, factories.clone())
            .ok()
            .map(BarSurface::Hwnd)
    }
}

fn trigger_bar_paint(hwnd: HWND) {
    let is_layered = BAR_STATE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(inner) = guard.as_mut() {
                if inner.visible {
                    if matches!(inner.surface, Some(BarSurface::Layered(_))) {
                        paint_bar_layered(inner);
                        return true;
                    }
                }
            }
        }
        false
    });
    if !is_layered {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

#[inline]
const fn is_floating_classic(pos: BarPosition) -> bool {
    matches!(pos, BarPosition::TopPill | BarPosition::BottomDock)
}

#[inline]
const fn is_edge_pinned(pos: BarPosition) -> bool {
    matches!(pos, BarPosition::TopSlim | BarPosition::BottomSlim)
}

fn compute_bar_rect(config: &AppConfig, scale: f32) -> (i32, i32, i32, i32) {
    let monitors = enumerate_monitors();
    let mon = monitors
        .get(config.target_monitor)
        .or_else(|| monitors.first())
        .cloned();
    let (left, top, right, bottom, work_bottom) = match mon {
        Some(m) => (m.left, m.top, m.right, m.bottom, m.work_bottom),
        None => (0, 0, 1920, 1080, 1040),
    };

    let mon_w = right - left;
    let h = ((config.bar_height.clamp(32, 56) as f32) * scale).round() as i32;
    let margin = ((config.bar_margin.clamp(0, 24) as f32) * scale).round() as i32;
    let bottom_anchor = if config.hide_windows_taskbar {
        bottom
    } else {
        work_bottom
    };

    match config.position {
        BarPosition::TopIslands => {
            let mx = (margin.max(8) as f32 * 1.4).round() as i32;
            let w = (mon_w - mx * 2).max(640);
            (left + mx, top + margin, w, h)
        }
        BarPosition::BottomIslands => {
            let mx = (margin.max(8) as f32 * 1.4).round() as i32;
            let w = (mon_w - mx * 2).max(640);
            (left + mx, bottom_anchor - h - margin, w, h)
        }
        BarPosition::TopPill => {
            let margin_x = (margin.max(8) * 2).min(mon_w / 6);
            let w = (mon_w - margin_x * 2).max(640);
            let x = left + (mon_w - w) / 2;
            let y = top + margin;
            (x, y, w, h)
        }
        BarPosition::TopSlim => (left, top, mon_w, h),
        BarPosition::BottomDock => {
            let margin_x = (margin.max(10) * 2).min(mon_w / 6);
            let w = (mon_w - margin_x * 2).max(640);
            let x = left + (mon_w - w) / 2;
            let y = bottom_anchor - h - margin;
            (x, y, w, h)
        }
        BarPosition::BottomSlim => (left, bottom_anchor - h, mon_w, h),
    }
}

fn format_clock(cfg: &AppConfig) -> String {
    let st = unsafe { GetLocalTime() };
    let time_part = if cfg.clock_24h {
        if cfg.show_clock_seconds {
            format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
        } else {
            format!("{:02}:{:02}", st.wHour, st.wMinute)
        }
    } else {
        let (h12, ampm) = match st.wHour {
            0 => (12, "AM"),
            1..=11 => (st.wHour, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        if cfg.show_clock_seconds {
            format!("{}:{:02}:{:02} {}", h12, st.wMinute, st.wSecond, ampm)
        } else {
            format!("{}:{:02} {}", h12, st.wMinute, ampm)
        }
    };

    if !cfg.show_date {
        return time_part;
    }

    let weekday = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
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
    format!("{}  •  {}, {} {:02}", time_part, weekday, month, st.wDay)
}

fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a.clamp(0.0, 1.0);
    c
}

fn draw_muted_vol_pill_layered(
    surface: &LayeredD2dSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    muted: bool,
    hovered: bool,
    theme: &ThemeColors,
    font_size: f32,
) {
    if muted {
        let r = (theme.corner_radius * 0.55).clamp(5.0, h * 0.5);
        let bg = if hovered {
            with_alpha(theme.surface, 0.95)
        } else {
            with_alpha(theme.surface, 0.72)
        };
        let border = with_alpha(theme.warn, if hovered { 0.85 } else { 0.50 });
        surface.fill_rounded_rect(x, y, w, h, r, bg);
        surface.stroke_rounded_rect(x, y, w, h, r, 1.0, border);
        surface.draw_text(
            label,
            x + 4.0,
            y,
            (w - 8.0).max(1.0),
            h,
            theme.font_family,
            font_size,
            false,
            theme.warn,
            TextAlign::Center,
        );
    } else {
        surface.draw_pill_button(x, y, w, h, label, false, hovered, theme, font_size);
    }
}

fn draw_muted_vol_pill_hwnd(
    surface: &D2dSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    muted: bool,
    hovered: bool,
    theme: &ThemeColors,
    font_size: f32,
) {
    if muted {
        let r = (theme.corner_radius * 0.55).clamp(5.0, h * 0.5);
        let bg = if hovered {
            with_alpha(theme.surface, 0.95)
        } else {
            with_alpha(theme.surface, 0.72)
        };
        let border = with_alpha(theme.warn, if hovered { 0.85 } else { 0.50 });
        surface.fill_rounded_rect(x, y, w, h, r, bg);
        surface.stroke_rounded_rect(x, y, w, h, r, 1.0, border);
        surface.draw_text(
            label,
            x + 4.0,
            y,
            (w - 8.0).max(1.0),
            h,
            theme.font_family,
            font_size,
            false,
            theme.warn,
            TextAlign::Center,
        );
    } else {
        surface.draw_pill_button(x, y, w, h, label, false, hovered, theme, font_size);
    }
}

fn draw_island_glass(
    surface: &LayeredD2dSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    theme: &ThemeColors,
    any_maximized: bool,
) {
    let mut bg = theme.bg;
    // Keep floating glass islands super crisp & readable over any wallpaper
    bg.a = if any_maximized {
        bg.a.max(0.92)
    } else {
        bg.a.clamp(0.76, 0.92)
    };
    let border = with_alpha(theme.border, if any_maximized { 0.70 } else { 0.55 });
    surface.fill_rounded_rect(x, y, w, h, r, bg);
    surface.stroke_rounded_rect(x, y, w, h, r, 1.0, border);
}

// =============================================================================
// FLOATING GLASS ISLANDS RENDERER (LayeredD2dSurface — True Transparent Gaps!)
// =============================================================================

fn paint_bar_layered(inner: &mut BarInner) {
    let Some(BarSurface::Layered(surface)) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config_dynamic(&inner.config, inner.any_maximized);
    let iy = 1.0;
    let ih = (h - 2.0).max(20.0);
    let ir = (theme.corner_radius * s).clamp(10.0 * s, ih * 0.5);
    let island_gap = 10.0 * s;
    let pill_h = (ih - 10.0 * s).clamp(20.0 * s, 32.0 * s);
    let pill_y = iy + (ih - pill_h) * 0.5;
    let font_size = (ih * 0.29).clamp(11.0 * s, 12.5 * s);
    let small_font = (font_size - 0.6 * s).max(10.5 * s);
    let ip = 12.0 * s; // internal island horizontal padding

    inner.hit_rects.clear();
    inner.app_hwnds.clear();

    surface.begin_draw();
    surface.clear_transparent();

    // -------------------------------------------------------------------------
    // Pre-measure ISLAND 1 (Left Telemetry: CPU Sparkline + RAM Ring + Disk Ring)
    // -------------------------------------------------------------------------
    let cpu_val = inner.stats.cpu_percent.round() as u32;
    let cpu_txt = format!("CPU {}%", cpu_val);
    let ram_txt = format!("{}%", inner.stats.ram_percent);
    let ram_gb_txt = format!("{:.1}G", inner.stats.ram_used_gb);
    let disk_txt = format!("{:.0}G free", inner.stats.disk_free_gb);

    let spark_w = 46.0 * s;
    let ring_r = (8.5 * s).min(ih * 0.25);
    let ring_d = ring_r * 2.0;

    let mut i1_sections: Vec<f32> = Vec::new();
    let cpu_txt_w = if inner.config.show_cpu {
        let (tw, _) = surface.measure_text(&cpu_txt, theme.font_family, small_font, true);
        let sw = tw + 6.0 * s + spark_w;
        i1_sections.push(sw);
        tw
    } else {
        0.0
    };
    let (ram_pct_w, ram_gb_w) = if inner.config.show_ram {
        let (w1, _) = surface.measure_text(&ram_txt, theme.font_family, small_font, true);
        let (w2, _) = surface.measure_text(&ram_gb_txt, theme.font_family, small_font - 0.5 * s, false);
        i1_sections.push(ring_d + 6.0 * s + w1 + 4.0 * s + w2);
        (w1, w2)
    } else {
        (0.0, 0.0)
    };
    let disk_txt_w = if inner.config.show_disk {
        let (tw, _) = surface.measure_text(&disk_txt, theme.font_family, small_font, false);
        i1_sections.push(ring_d + 6.0 * s + tw);
        tw
    } else {
        0.0
    };

    let i1_w = if i1_sections.is_empty() {
        0.0
    } else {
        ip * 2.0
            + i1_sections.iter().sum::<f32>()
            + (i1_sections.len().saturating_sub(1) as f32) * 16.0 * s
    };

    // Draw Island 1
    let i1_right = if i1_w > 0.0 {
        draw_island_glass(surface, 0.0, iy, i1_w, ih, ir, &theme, inner.any_maximized);
        let mut cx = ip;
        let mut drew_prev = false;

        if inner.config.show_cpu {
            let cpu_col = if cpu_val >= 85 {
                theme.danger
            } else if cpu_val >= 60 {
                theme.warn
            } else {
                theme.accent
            };
            surface.draw_text(
                &cpu_txt,
                cx,
                iy,
                cpu_txt_w + 2.0,
                ih,
                theme.font_family,
                small_font,
                true,
                cpu_col,
                TextAlign::Left,
            );
            cx += cpu_txt_w + 6.0 * s;
            let spark_h = (ih - 16.0 * s).clamp(14.0 * s, 20.0 * s);
            let spark_y = iy + (ih - spark_h) * 0.5;
            surface.draw_sparkline(cx, spark_y, spark_w, spark_h, &inner.stats.cpu_history, cpu_col);
            cx += spark_w;
            drew_prev = true;
        }

        if inner.config.show_ram {
            if drew_prev {
                cx += 8.0 * s;
                surface.draw_line(cx, iy + 9.0 * s, cx, iy + ih - 9.0 * s, 1.0, with_alpha(theme.border, 0.5));
                cx += 8.0 * s;
            }
            let ram_col = if inner.stats.ram_percent >= 85 {
                theme.danger
            } else if inner.stats.ram_percent >= 70 {
                theme.warn
            } else {
                theme.accent_alt
            };
            surface.draw_ring_gauge(
                cx + ring_r,
                iy + ih * 0.5,
                ring_r,
                2.4 * s,
                (inner.stats.ram_percent as f32) / 100.0,
                with_alpha(theme.surface, 0.9),
                ram_col,
            );
            cx += ring_d + 6.0 * s;
            surface.draw_text(
                &ram_txt,
                cx,
                iy,
                ram_pct_w + 2.0,
                ih,
                theme.font_family,
                small_font,
                true,
                theme.text,
                TextAlign::Left,
            );
            cx += ram_pct_w + 4.0 * s;
            surface.draw_text(
                &ram_gb_txt,
                cx,
                iy,
                ram_gb_w + 2.0,
                ih,
                theme.font_family,
                small_font - 0.5 * s,
                false,
                theme.text_muted,
                TextAlign::Left,
            );
            cx += ram_gb_w;
            drew_prev = true;
        }

        if inner.config.show_disk {
            if drew_prev {
                cx += 8.0 * s;
                surface.draw_line(cx, iy + 9.0 * s, cx, iy + ih - 9.0 * s, 1.0, with_alpha(theme.border, 0.5));
                cx += 8.0 * s;
            }
            let disk_col = if inner.stats.disk_used_percent >= 90.0 {
                theme.danger
            } else if inner.stats.disk_used_percent >= 80.0 {
                theme.warn
            } else {
                theme.good
            };
            surface.draw_ring_gauge(
                cx + ring_r,
                iy + ih * 0.5,
                ring_r,
                2.4 * s,
                inner.stats.disk_used_percent / 100.0,
                with_alpha(theme.surface, 0.9),
                disk_col,
            );
            cx += ring_d + 6.0 * s;
            surface.draw_text(
                &disk_txt,
                cx,
                iy,
                disk_txt_w + 2.0,
                ih,
                theme.font_family,
                small_font,
                false,
                theme.text_muted,
                TextAlign::Left,
            );
        }

        i1_w
    } else {
        0.0
    };

    // -------------------------------------------------------------------------
    // Pre-measure & draw ISLAND 4 (Right: Net + Vol + Bat + Clock + Game + ⚙)
    // -------------------------------------------------------------------------
    let settings_w = 30.0 * s;
    let game_lbl = if inner.game_mode { "GAME" } else { "Game" };
    let (gw, _) = surface.measure_text(game_lbl, theme.font_family, small_font, inner.game_mode);
    let game_w = (gw + 14.0 * s).max(46.0 * s);

    let clock_str = format_clock(&inner.config);
    let (clock_w, _) = surface.measure_text(&clock_str, theme.font_family, font_size, true);

    let (bat_str, bat_w, bat_col) = if inner.config.show_battery {
        if let Some(bat) = inner.stats.battery_percent {
            let lbl = if inner.stats.battery_charging {
                format!("⚡{}%", bat)
            } else {
                format!("{}%", bat)
            };
            let (bw, _) = surface.measure_text(&lbl, theme.font_family, small_font, true);
            let col = if inner.stats.battery_charging || bat >= 40 {
                theme.good
            } else if bat >= 20 {
                theme.warn
            } else {
                theme.danger
            };
            (Some(lbl), bw + 4.0 * s, col)
        } else {
            (None, 0.0, theme.good)
        }
    } else {
        (None, 0.0, theme.good)
    };

    let (vol_str, vol_w) = if inner.config.show_volume {
        let lbl = if inner.stats.volume_muted {
            "Muted".to_string()
        } else if let Some(v) = inner.stats.volume_percent {
            format!("Vol {}%", v)
        } else {
            "Vol --".to_string()
        };
        let (vw, _) = surface.measure_text(&lbl, theme.font_family, small_font, false);
        (Some(lbl), (vw + 14.0 * s).max(52.0 * s))
    } else {
        (None, 0.0)
    };

    let (net_down_str, net_up_str, net_down_w, net_up_w) = if inner.config.show_network {
        let d = format!("↓{}", format_net_rate(inner.stats.net_down_bps));
        let u = format!("↑{}", format_net_rate(inner.stats.net_up_bps));
        let (dw, _) = surface.measure_text(&d, theme.font_family, small_font, false);
        let (uw, _) = surface.measure_text(&u, theme.font_family, small_font, false);
        (Some(d), Some(u), dw + 2.0, uw + 2.0)
    } else {
        (None, None, 0.0, 0.0)
    };

    let net_gap = 10.0 * s;
    let elem_gap = 8.0 * s;
    let mut i4_w = ip * 2.0 + settings_w + elem_gap + game_w + elem_gap + clock_w + 4.0 * s;
    if bat_str.is_some() {
        i4_w += elem_gap + bat_w;
    }
    if vol_str.is_some() {
        i4_w += elem_gap + vol_w;
    }
    if net_down_str.is_some() {
        i4_w += elem_gap + net_down_w + net_gap + net_up_w + 6.0 * s;
    }

    let i4_x = (w - i4_w).max(0.0);
    draw_island_glass(surface, i4_x, iy, i4_w, ih, ir, &theme, inner.any_maximized);

    let mut rx = w - ip;

    // Settings icon pill
    rx -= settings_w;
    surface.draw_pill_button(
        rx,
        pill_y,
        settings_w,
        pill_h,
        "⚙",
        false,
        inner.hovered_id == Some(BTN_SETTINGS),
        &theme,
        font_size,
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_SETTINGS, rx, pill_y, settings_w, pill_h));
    rx -= elem_gap;

    // Game pill
    rx -= game_w;
    surface.draw_pill_button(
        rx,
        pill_y,
        game_w,
        pill_h,
        game_lbl,
        inner.game_mode,
        inner.hovered_id == Some(BTN_GAME),
        &theme,
        small_font,
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_GAME, rx, pill_y, game_w, pill_h));
    rx -= elem_gap;

    // Clock
    rx -= clock_w + 4.0 * s;
    surface.draw_text(
        &clock_str,
        rx,
        iy,
        clock_w + 4.0 * s,
        ih,
        theme.font_family,
        font_size,
        true,
        theme.text,
        TextAlign::Center,
    );

    // Battery
    if let Some(ref b_lbl) = bat_str {
        rx -= elem_gap + bat_w;
        surface.draw_text(
            b_lbl,
            rx,
            iy,
            bat_w,
            ih,
            theme.font_family,
            small_font,
            true,
            bat_col,
            TextAlign::Center,
        );
    }

    // Volume (subtle muted styling!)
    if let Some(ref v_lbl) = vol_str {
        rx -= elem_gap + vol_w;
        draw_muted_vol_pill_layered(
            surface,
            rx,
            pill_y,
            vol_w,
            pill_h,
            v_lbl,
            inner.stats.volume_muted,
            inner.hovered_id == Some(BTN_VOLUME),
            &theme,
            small_font,
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_VOLUME, rx, pill_y, vol_w, pill_h));
    }

    // Live Net (generous 10px gap between down and up!)
    if let (Some(ref d_lbl), Some(ref u_lbl)) = (net_down_str, net_up_str) {
        rx -= elem_gap;
        surface.draw_line(
            rx + 2.0 * s,
            iy + 9.0 * s,
            rx + 2.0 * s,
            iy + ih - 9.0 * s,
            1.0,
            with_alpha(theme.border, 0.5),
        );
        rx -= 6.0 * s + net_up_w;
        surface.draw_text(
            u_lbl,
            rx,
            iy,
            net_up_w,
            ih,
            theme.font_family,
            small_font,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
        rx -= net_gap + net_down_w;
        surface.draw_text(
            d_lbl,
            rx,
            iy,
            net_down_w,
            ih,
            theme.font_family,
            small_font,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
    }

    // -------------------------------------------------------------------------
    // ISLAND 3 (Center App Dock) & ISLAND 2 (Greeting Pill — smart fit!)
    // -------------------------------------------------------------------------
    let avail_left = if i1_right > 0.0 {
        i1_right + island_gap
    } else {
        0.0
    };
    let avail_right = (i4_x - island_gap).max(avail_left);
    let avail_mid = (avail_right - avail_left).max(0.0);

    let search_w = 32.0 * s;
    let folder_w = if inner.config.show_folders { 32.0 * s } else { 0.0 };
    let app_gap = 5.0 * s;
    let icon_pill_w = 34.0 * s;
    let icon_sz = (pill_h - 8.0 * s).clamp(16.0 * s, 22.0 * s);

    // Determine how many apps fit cleanly in Island 3
    let base_dock_w = ip * 2.0
        + search_w
        + if folder_w > 0.0 { app_gap + folder_w } else { 0.0 };

    let mut dock_apps_w = 0.0f32;
    let mut visible_apps: Vec<(usize, f32)> = Vec::new();
    let max_dock_w = avail_mid.max(base_dock_w);

    if inner.config.show_apps && !inner.apps.is_empty() {
        let div_extra = 12.0 * s;
        for (idx, app) in inner.apps.iter().enumerate() {
            let pw = if inner.config.icon_only_apps {
                icon_pill_w
            } else {
                let (tw, _) =
                    surface.measure_text(&app.title, theme.font_family, small_font, app.is_active);
                (tw + icon_sz + 20.0 * s).clamp(72.0 * s, 132.0 * s)
            };
            let next_w = dock_apps_w
                + if visible_apps.is_empty() { div_extra } else { app_gap }
                + pw;
            if base_dock_w + next_w > max_dock_w {
                break;
            }
            dock_apps_w = next_w;
            visible_apps.push((idx, pw));
        }
    }

    let i3_w = (base_dock_w + dock_apps_w).min(avail_mid);
    let ideal_center_x = (w - i3_w) * 0.5;
    let i3_x = ideal_center_x.clamp(avail_left, (avail_right - i3_w).max(avail_left));

    // Island 2 (Greeting Pill) — only if it fits cleanly between Island 1 and Island 3!
    if inner.config.show_greeting {
        let greeting = time_of_day_greeting();
        let (gr_tw, _) = surface.measure_text(&greeting, theme.font_family, small_font, false);
        let i2_w = ip + 8.0 * s + 8.0 * s + gr_tw + ip;
        if avail_left + i2_w + island_gap <= i3_x {
            draw_island_glass(surface, avail_left, iy, i2_w, ih, ir, &theme, inner.any_maximized);
            surface.draw_circle(avail_left + ip + 4.0 * s, iy + ih * 0.5, 4.0 * s, theme.good);
            surface.draw_text(
                &greeting,
                avail_left + ip + 16.0 * s,
                iy,
                gr_tw + 2.0,
                ih,
                theme.font_family,
                small_font,
                false,
                theme.text,
                TextAlign::Left,
            );
        }
    }

    // Draw Island 3 (Center App Dock)
    if i3_w >= search_w + ip {
        draw_island_glass(surface, i3_x, iy, i3_w, ih, ir, &theme, inner.any_maximized);
        let mut dx = i3_x + ip;

        // ⌘ Apps icon button
        surface.draw_pill_button(
            dx,
            pill_y,
            search_w,
            pill_h,
            "⌘",
            false,
            inner.hovered_id == Some(BTN_SEARCH),
            &theme,
            font_size + 1.0 * s,
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_SEARCH, dx, pill_y, search_w, pill_h));
        dx += search_w;

        // Folder stack button
        if folder_w > 0.0 {
            dx += app_gap;
            surface.draw_pill_button(
                dx,
                pill_y,
                folder_w,
                pill_h,
                "📁",
                false,
                inner.hovered_id == Some(BTN_FOLDERS),
                &theme,
                font_size,
            );
            inner
                .hit_rects
                .push(HitRect::new(BTN_FOLDERS, dx, pill_y, folder_w, pill_h));
            dx += folder_w;
        }

        if !visible_apps.is_empty() {
            dx += 6.0 * s;
            surface.draw_line(
                dx,
                iy + 9.0 * s,
                dx,
                iy + ih - 9.0 * s,
                1.0,
                with_alpha(theme.border, 0.5),
            );
            dx += 6.0 * s;

            for (app_idx, pw) in visible_apps {
                let app = &inner.apps[app_idx];
                let hit_id = BTN_APP_BASE + (app_idx as u32);
                let hovered = inner.hovered_id == Some(hit_id);
                let pr = (theme.corner_radius * 0.5 * s).clamp(5.0, pill_h * 0.5);

                if app.is_active || hovered {
                    let bg = if app.is_active {
                        with_alpha(theme.surface, 0.92)
                    } else {
                        with_alpha(theme.surface, 0.65)
                    };
                    surface.fill_rounded_rect(dx, pill_y, pw, pill_h, pr, bg);
                    if app.is_active {
                        surface.stroke_rounded_rect(dx, pill_y, pw, pill_h, pr, 1.0, with_alpha(theme.accent, 0.75));
                    }
                }

                if inner.config.icon_only_apps {
                    let ix = dx + (pw - icon_sz) * 0.5;
                    let iy_icon = pill_y + (pill_h - icon_sz) * 0.5 - if app.is_active { 1.0 * s } else { 0.0 };
                    let drew = surface.draw_window_icon(app.hwnd, ix, iy_icon, icon_sz);
                    if !drew {
                        let mono: String = app.title.chars().take(2).collect();
                        surface.draw_text(
                            &mono,
                            dx,
                            pill_y,
                            pw,
                            pill_h,
                            theme.font_family,
                            small_font,
                            app.is_active,
                            if app.is_minimized { theme.text_muted } else { theme.text },
                            TextAlign::Center,
                        );
                    }
                    if app.is_active {
                        surface.draw_circle(dx + pw * 0.5, pill_y + pill_h - 2.5 * s, 2.2 * s, theme.accent);
                    }
                } else {
                    let ix = dx + 6.0 * s;
                    let iy_icon = pill_y + (pill_h - icon_sz) * 0.5;
                    let drew = surface.draw_window_icon(app.hwnd, ix, iy_icon, icon_sz);
                    let tx = if drew { ix + icon_sz + 5.0 * s } else { dx + 7.0 * s };
                    surface.draw_text(
                        &app.title,
                        tx,
                        pill_y,
                        (dx + pw - tx - 6.0 * s).max(1.0),
                        pill_h,
                        theme.font_family,
                        small_font,
                        app.is_active,
                        if app.is_minimized && !app.is_active { theme.text_muted } else { theme.text },
                        TextAlign::Left,
                    );
                    if app.is_active {
                        let ind_w = (pw * 0.4).clamp(14.0 * s, 36.0 * s);
                        surface.fill_rounded_rect(
                            dx + (pw - ind_w) * 0.5,
                            pill_y + pill_h - 2.5 * s,
                            ind_w,
                            2.2 * s,
                            1.1 * s,
                            theme.accent,
                        );
                    }
                }

                inner
                    .hit_rects
                    .push(HitRect::new(hit_id, dx, pill_y, pw, pill_h));
                inner.app_hwnds.push(app.hwnd);
                dx += pw + app_gap;
            }
        }
    }

    let _ = surface.end_draw_and_present(inner.screen_x, inner.screen_y);
}

// =============================================================================
// CLASSIC SINGLE-BAR RENDERER (TopPill / TopSlim / BottomDock / BottomSlim)
// =============================================================================

fn paint_bar_hwnd(inner: &mut BarInner) {
    let Some(BarSurface::Hwnd(surface)) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config_dynamic(&inner.config, inner.any_maximized);
    let floating = is_floating_classic(inner.config.position);
    let radius = if floating {
        (theme.corner_radius * s).min(h * 0.5)
    } else {
        0.0
    };

    inner.hit_rects.clear();
    inner.app_hwnds.clear();

    surface.begin_draw();
    surface.clear(theme.bg);

    if floating {
        surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.0, theme.border);
    } else if inner.config.position == BarPosition::TopSlim {
        surface.draw_line(0.0, h - 1.0, w, h - 1.0, 1.0, theme.border);
    } else {
        surface.draw_line(0.0, 0.5, w, 0.5, 1.0, theme.border);
    }

    let pad_x = 10.0 * s;
    let pill_h = (h - 10.0 * s).clamp(20.0 * s, 34.0 * s);
    let pill_y = (h - pill_h) * 0.5;
    let gap = 6.0 * s;
    let font_size = (h * 0.30).clamp(11.0 * s, 13.0 * s);
    let small_font = (font_size - 0.8 * s).max(10.5 * s);

    // RIGHT CLUSTER
    let mut right_x = w - pad_x;

    let settings_lbl = "⚙ Settings";
    let (sw, _) = surface.measure_text(settings_lbl, theme.font_family, small_font, false);
    let settings_w = (sw + 18.0 * s).max(74.0 * s);
    right_x -= settings_w;
    surface.draw_pill_button(
        right_x,
        pill_y,
        settings_w,
        pill_h,
        settings_lbl,
        false,
        inner.hovered_id == Some(BTN_SETTINGS),
        &theme,
        small_font,
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_SETTINGS, right_x, pill_y, settings_w, pill_h));
    right_x -= gap;

    let game_lbl = if inner.game_mode { "GAME ON" } else { "Game" };
    let (gw, _) = surface.measure_text(game_lbl, theme.font_family, small_font, inner.game_mode);
    let game_w = (gw + 16.0 * s).max(52.0 * s);
    right_x -= game_w;
    surface.draw_pill_button(
        right_x,
        pill_y,
        game_w,
        pill_h,
        game_lbl,
        inner.game_mode,
        inner.hovered_id == Some(BTN_GAME),
        &theme,
        small_font,
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_GAME, right_x, pill_y, game_w, pill_h));
    right_x -= gap;

    if inner.config.show_volume {
        let vol_lbl = if inner.stats.volume_muted {
            "Muted".to_string()
        } else if let Some(v) = inner.stats.volume_percent {
            format!("Vol {}%", v)
        } else {
            "Vol --".to_string()
        };
        let (vw, _) = surface.measure_text(&vol_lbl, theme.font_family, small_font, false);
        let vol_w = (vw + 16.0 * s).max(56.0 * s);
        right_x -= vol_w;
        draw_muted_vol_pill_hwnd(
            surface,
            right_x,
            pill_y,
            vol_w,
            pill_h,
            &vol_lbl,
            inner.stats.volume_muted,
            inner.hovered_id == Some(BTN_VOLUME),
            &theme,
            small_font,
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_VOLUME, right_x, pill_y, vol_w, pill_h));
        right_x -= gap;
    }

    let mut telemetry_items: Vec<(String, D2D1_COLOR_F, bool)> = Vec::new();
    if inner.config.show_battery {
        if let Some(bat) = inner.stats.battery_percent {
            let lbl = if inner.stats.battery_charging {
                format!("⚡{}%", bat)
            } else {
                format!("BAT {}%", bat)
            };
            let col = if inner.stats.battery_charging || bat >= 40 {
                theme.good
            } else if bat >= 20 {
                theme.warn
            } else {
                theme.danger
            };
            telemetry_items.push((lbl, col, true));
        }
    }
    if inner.config.show_disk {
        telemetry_items.push((
            format!("SSD {:.0}G", inner.stats.disk_free_gb),
            theme.text_muted,
            false,
        ));
    }
    if inner.config.show_ram {
        let col = if inner.stats.ram_percent >= 85 {
            theme.danger
        } else if inner.stats.ram_percent >= 70 {
            theme.warn
        } else {
            theme.text_muted
        };
        telemetry_items.push((format!("RAM {}%", inner.stats.ram_percent), col, false));
    }
    if inner.config.show_cpu {
        let cpu = inner.stats.cpu_percent.round() as u32;
        let col = if cpu >= 85 {
            theme.danger
        } else if cpu >= 60 {
            theme.warn
        } else {
            theme.accent
        };
        telemetry_items.push((format!("CPU {}%", cpu), col, false));
    }

    let mut any_telemetry = !telemetry_items.is_empty() || inner.config.show_network;
    if any_telemetry {
        let div_x = right_x - 2.0 * s;
        surface.draw_line(
            div_x,
            pill_y + 4.0 * s,
            div_x,
            pill_y + pill_h - 4.0 * s,
            1.0,
            theme.border,
        );
        right_x = div_x - 8.0 * s;

        for (lbl, col, bold) in telemetry_items {
            let (tw, _) = surface.measure_text(&lbl, theme.font_family, small_font, bold);
            let cw = tw + 10.0 * s;
            right_x -= cw;
            surface.draw_text(
                &lbl,
                right_x,
                0.0,
                cw,
                h,
                theme.font_family,
                small_font,
                bold,
                col,
                TextAlign::Center,
            );
            right_x -= 4.0 * s;
        }

        if inner.config.show_network {
            let u = format!("↑{}", format_net_rate(inner.stats.net_up_bps));
            let d = format!("↓{}", format_net_rate(inner.stats.net_down_bps));
            let (uw, _) = surface.measure_text(&u, theme.font_family, small_font, false);
            let (dw, _) = surface.measure_text(&d, theme.font_family, small_font, false);
            right_x -= uw + 4.0 * s;
            surface.draw_text(&u, right_x, 0.0, uw + 4.0 * s, h, theme.font_family, small_font, false, theme.text_muted, TextAlign::Left);
            right_x -= 10.0 * s + dw + 4.0 * s;
            surface.draw_text(&d, right_x, 0.0, dw + 4.0 * s, h, theme.font_family, small_font, false, theme.text_muted, TextAlign::Left);
            right_x -= 6.0 * s;
        }
    } else {
        any_telemetry = false;
    }

    // CLOCK
    let clock_str = format_clock(&inner.config);
    let (clock_tw, _) = surface.measure_text(&clock_str, theme.font_family, font_size, true);
    let clock_w = clock_tw + 18.0 * s;
    let center_x = (w - clock_w) * 0.5;
    let can_center_clock = !inner.config.show_apps
        || (center_x + clock_w + 12.0 * s <= right_x && center_x >= 340.0 * s);

    let left_limit_x = if can_center_clock {
        surface.draw_text(
            &clock_str,
            center_x,
            0.0,
            clock_w,
            h,
            theme.font_family,
            font_size,
            true,
            theme.text,
            TextAlign::Center,
        );
        center_x - 12.0 * s
    } else {
        if any_telemetry {
            let div2 = right_x - 2.0 * s;
            surface.draw_line(
                div2,
                pill_y + 4.0 * s,
                div2,
                pill_y + pill_h - 4.0 * s,
                1.0,
                theme.border,
            );
            right_x = div2 - 8.0 * s;
        }
        right_x -= clock_w;
        surface.draw_text(
            &clock_str,
            right_x,
            0.0,
            clock_w,
            h,
            theme.font_family,
            font_size,
            true,
            theme.text,
            TextAlign::Center,
        );
        right_x - 12.0 * s
    };

    // LEFT CLUSTER
    let mut left_x = pad_x;
    let search_lbl = "⌘ Apps";
    let (srw, _) = surface.measure_text(search_lbl, theme.font_family, small_font, true);
    let search_w = (srw + 16.0 * s).max(62.0 * s);
    surface.draw_pill_button(
        left_x,
        pill_y,
        search_w,
        pill_h,
        search_lbl,
        false,
        inner.hovered_id == Some(BTN_SEARCH),
        &theme,
        small_font,
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_SEARCH, left_x, pill_y, search_w, pill_h));
    left_x += search_w + gap;

    if inner.config.show_folders {
        let folder_lbl = "Files";
        let (fw, _) = surface.measure_text(folder_lbl, theme.font_family, small_font, false);
        let folder_w = (fw + 16.0 * s).max(48.0 * s);
        if left_x + folder_w < left_limit_x {
            surface.draw_pill_button(
                left_x,
                pill_y,
                folder_w,
                pill_h,
                folder_lbl,
                false,
                inner.hovered_id == Some(BTN_FOLDERS),
                &theme,
                small_font,
            );
            inner
                .hit_rects
                .push(HitRect::new(BTN_FOLDERS, left_x, pill_y, folder_w, pill_h));
            left_x += folder_w + gap;
        }
    }

    if inner.config.show_apps && !inner.apps.is_empty() && left_x + 48.0 * s < left_limit_x {
        surface.draw_line(
            left_x - 2.0 * s,
            pill_y + 4.0 * s,
            left_x - 2.0 * s,
            pill_y + pill_h - 4.0 * s,
            1.0,
            theme.border,
        );
        left_x += 6.0 * s;

        let icon_sz = (pill_h - 8.0 * s).clamp(15.0 * s, 20.0 * s);
        let avail = (left_limit_x - left_x).max(0.0);
        let count = inner.apps.len();
        let max_pill_w = 152.0 * s;
        let min_pill_w = if inner.config.icon_only_apps { 34.0 * s } else { 72.0 * s };
        let total_gaps = gap * (count.saturating_sub(1) as f32);
        let per_app_cap = ((avail - total_gaps) / (count as f32)).min(max_pill_w);

        for (idx, app) in inner.apps.iter().enumerate() {
            let pw = if inner.config.icon_only_apps {
                34.0 * s
            } else {
                let (tw, _) =
                    surface.measure_text(&app.title, theme.font_family, small_font, app.is_active);
                let desired = (tw + icon_sz + 24.0 * s).clamp(min_pill_w, max_pill_w);
                desired.min(per_app_cap.max(min_pill_w))
            };
            if left_x + pw > left_limit_x {
                break;
            }

            let hit_id = BTN_APP_BASE + (idx as u32);
            let hovered = inner.hovered_id == Some(hit_id);
            let pill_r = (theme.corner_radius * 0.55 * s).clamp(4.0, pill_h * 0.5);

            if app.is_active || hovered || !inner.config.icon_only_apps {
                let bg = if app.is_active || hovered {
                    theme.surface
                } else {
                    with_alpha(theme.surface, theme.surface.a * 0.52)
                };
                let border = if app.is_active {
                    theme.accent
                } else if hovered {
                    theme.border
                } else {
                    with_alpha(theme.border, theme.border.a * 0.45)
                };
                surface.fill_rounded_rect(left_x, pill_y, pw, pill_h, pill_r, bg);
                surface.stroke_rounded_rect(left_x, pill_y, pw, pill_h, pill_r, 1.0, border);
            }

            if inner.config.icon_only_apps {
                let ix = left_x + (pw - icon_sz) * 0.5;
                let iy_i = pill_y + (pill_h - icon_sz) * 0.5 - if app.is_active { 1.0 * s } else { 0.0 };
                let drew = surface.draw_window_icon(app.hwnd, ix, iy_i, icon_sz);
                if !drew {
                    let mono: String = app.title.chars().take(2).collect();
                    surface.draw_text(&mono, left_x, pill_y, pw, pill_h, theme.font_family, small_font, app.is_active, theme.text, TextAlign::Center);
                }
                if app.is_active {
                    surface.draw_circle(left_x + pw * 0.5, pill_y + pill_h - 2.5 * s, 2.2 * s, theme.accent);
                }
            } else {
                let icon_x = left_x + 7.0 * s;
                let icon_y = pill_y + (pill_h - icon_sz) * 0.5;
                let drew_icon = surface.draw_window_icon(app.hwnd, icon_x, icon_y, icon_sz);
                let text_x = if drew_icon { icon_x + icon_sz + 6.0 * s } else { left_x + 8.0 * s };
                let text_w = (left_x + pw - text_x - 8.0 * s).max(1.0);
                surface.draw_text(
                    &app.title,
                    text_x,
                    pill_y,
                    text_w,
                    pill_h,
                    theme.font_family,
                    small_font,
                    app.is_active,
                    if app.is_minimized && !app.is_active { theme.text_muted } else { theme.text },
                    TextAlign::Left,
                );
                if app.is_active {
                    let ind_w = (pw * 0.44).clamp(16.0 * s, 44.0 * s);
                    let ind_h = (2.5 * s).max(2.0);
                    surface.fill_rounded_rect(
                        left_x + (pw - ind_w) * 0.5,
                        pill_y + pill_h - ind_h - 1.0,
                        ind_w,
                        ind_h,
                        ind_h * 0.5,
                        theme.accent,
                    );
                }
            }

            inner
                .hit_rects
                .push(HitRect::new(hit_id, left_x, pill_y, pw, pill_h));
            inner.app_hwnds.push(app.hwnd);
            left_x += pw + gap;
        }
    }

    if inner.config.show_active_title && left_x + 80.0 * s < left_limit_x {
        let title = if inner.stats.active_title.trim().is_empty() {
            "Desktop"
        } else {
            inner.stats.active_title.trim()
        };
        surface.draw_text(
            title,
            left_x + 4.0 * s,
            0.0,
            (left_limit_x - left_x - 8.0 * s).max(10.0),
            h,
            theme.font_family,
            small_font,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
    }

    let _ = surface.end_draw();
}

#[inline]
fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

unsafe extern "system" fn bar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let is_hover = BAR_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|i| i.hovered_id.is_some()))
                    .unwrap_or(false)
            });
            let cursor_id = if is_hover { IDC_HAND } else { IDC_ARROW };
            if let Ok(cur) = LoadCursorW(None, cursor_id) {
                SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let step: isize = if delta > 0 { 5 } else { -5 };
            let mut ctrl_opt: Option<HWND> = None;
            BAR_STATE.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(inner) = guard.as_ref() {
                        if inner.hovered_id == Some(BTN_VOLUME) {
                            ctrl_opt = Some(inner.controller_hwnd);
                        }
                    }
                }
            });
            if let Some(ctrl) = ctrl_opt {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_ADJUST_VOLUME), LPARAM(step));
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                BAR_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            if let Some(ref mut surf) = inner.surface {
                                match surf {
                                    BarSurface::Layered(ls) => {
                                        let _ = ls.resize(w, h);
                                    }
                                    BarSurface::Hwnd(hs) => {
                                        let _ = hs.resize(w, h);
                                    }
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (px, py) = lparam_xy(lparam);
            let mut changed = false;
            let mut start_track = false;
            BAR_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if !inner.tracking_mouse {
                            inner.tracking_mouse = true;
                            start_track = true;
                        }
                        let new_hover = inner
                            .hit_rects
                            .iter()
                            .find(|r| r.contains(px, py))
                            .map(|r| r.id);
                        if new_hover != inner.hovered_id {
                            inner.hovered_id = new_hover;
                            changed = true;
                        }
                    }
                }
            });
            if start_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            if changed {
                trigger_bar_paint(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut changed = false;
            BAR_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        inner.tracking_mouse = false;
                        if inner.hovered_id.is_some() {
                            inner.hovered_id = None;
                            changed = true;
                        }
                    }
                }
            });
            if changed {
                trigger_bar_paint(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = lparam_xy(lparam);
            let mut cmd_to_send: Option<(HWND, usize, isize)> = None;
            BAR_STATE.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(inner) = guard.as_ref() {
                        if let Some(hit) = inner.hit_rects.iter().find(|r| r.contains(px, py)) {
                            if hit.id >= BTN_APP_BASE {
                                let idx = (hit.id - BTN_APP_BASE) as usize;
                                if let Some(&app_hwnd) = inner.app_hwnds.get(idx) {
                                    cmd_to_send = Some((
                                        inner.controller_hwnd,
                                        CMD_ACTIVATE_APP,
                                        app_hwnd.0 as isize,
                                    ));
                                }
                            } else {
                                let cmd = match hit.id {
                                    BTN_SEARCH => Some(CMD_TOGGLE_LAUNCHER),
                                    BTN_FOLDERS => Some(CMD_TOGGLE_FOLDERS),
                                    BTN_VOLUME => Some(CMD_TOGGLE_MUTE),
                                    BTN_GAME => Some(CMD_TOGGLE_GAME_MODE),
                                    BTN_SETTINGS => Some(CMD_OPEN_SETTINGS),
                                    _ => None,
                                };
                                if let Some(c) = cmd {
                                    cmd_to_send = Some((inner.controller_hwnd, c, 0));
                                }
                            }
                        }
                    }
                }
            });
            if let Some((ctrl, cmd, lp)) = cmd_to_send {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(cmd), LPARAM(lp));
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            BAR_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            match inner.surface {
                                Some(BarSurface::Hwnd(_)) => paint_bar_hwnd(inner),
                                Some(BarSurface::Layered(_)) => paint_bar_layered(inner),
                                None => {}
                            }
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
