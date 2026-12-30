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
use crate::theme::{rgba, theme_for_config_dynamic};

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

// v3.0 - v3.2 settings commands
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
pub const CMD_TOGGLE_AUTO_HIDE: usize = 66;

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
    reserved_rect: Option<(i32, i32, i32, i32)>,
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

            let (x, y, w, h) = compute_bar_rect(config, 1.0, None);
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
            let (rx, ry, rw, rh) = compute_bar_rect(config, dpi_scale, None);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, SWP_NOACTIVATE);

            let surface = build_bar_surface(hwnd, rw, rh, config, false, &factories);

            BAR_STATE.with(|cell| {
                *cell.borrow_mut() = Some(BarInner {
                    controller_hwnd,
                    factories,
                    surface,
                    screen_x: rx,
                    screen_y: ry,
                    reserved_rect: None,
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
        let extra = if config.position.is_islands() {
            (4.0 * scale).round() as i32
        } else {
            0
        };
        h + margin + extra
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
        let mut reserved = None;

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
                    reserved = inner.reserved_rect;
                    inner.config = config.clone();
                    inner.stats = stats.clone();
                    inner.apps = apps.to_vec();
                    inner.any_maximized = any_maximized;
                    inner.game_mode = game_mode;
                }
            }
        });

        if need_mode_switch {
            self.switch_surface_mode(config, any_maximized, reserved);
        } else if need_reposition {
            self.reposition_with_reserved(config, reserved);
        } else if need_style && !config.position.is_islands() {
            let theme = theme_for_config_dynamic(config, any_maximized);
            let rounded = is_floating_classic(config.position);
            apply_window_style(self.hwnd, rounded, theme.use_acrylic);
        }

        trigger_bar_paint(self.hwnd);
    }

    fn switch_surface_mode(
        &self,
        config: &AppConfig,
        any_maximized: bool,
        reserved: Option<(i32, i32, i32, i32)>,
    ) {
        let scale = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_bar_rect(config, scale, reserved);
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
                    inner.surface = None;
                    inner.surface =
                        build_bar_surface(self.hwnd, w, h, config, any_maximized, &inner.factories);
                }
            }
        });
    }

    pub fn reposition(&self, config: &AppConfig) {
        let reserved = BAR_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().and_then(|i| i.reserved_rect))
        });
        self.reposition_with_reserved(config, reserved);
    }

    pub fn reposition_with_reserved(
        &self,
        config: &AppConfig,
        reserved: Option<(i32, i32, i32, i32)>,
    ) {
        let scale = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_bar_rect(config, scale, reserved);
        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.reserved_rect = reserved;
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

    pub fn is_visible(&self) -> bool {
        BAR_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|i| i.visible))
                .unwrap_or(false)
        })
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

fn compute_bar_rect(
    config: &AppConfig,
    scale: f32,
    reserved: Option<(i32, i32, i32, i32)>,
) -> (i32, i32, i32, i32) {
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

    // If AppBar reserved a strip, anchor cleanly inside it!
    if let Some((rl, rt, rr, rb)) = reserved {
        let rw = (rr - rl).max(640);
        let rh = (rb - rt).max(h);
        return match config.position {
            BarPosition::TopIslands | BarPosition::BottomIslands => {
                let win_h = (h + (4.0 * scale).round() as i32).min(rh);
                let y = rt + (rh - win_h) / 2;
                (rl, y, rw, win_h)
            }
            BarPosition::TopPill | BarPosition::BottomDock => {
                let margin_x = (margin.max(8) * 2).min(rw / 6);
                let w = (rw - margin_x * 2).max(640);
                let x = rl + (rw - w) / 2;
                let y = rt + (rh - h) / 2;
                (x, y, w, h)
            }
            BarPosition::TopSlim | BarPosition::BottomSlim => (rl, rt, rw, h),
        };
    }

    let bottom_anchor = if config.hide_windows_taskbar {
        bottom
    } else {
        work_bottom
    };

    match config.position {
        BarPosition::TopIslands => {
            let win_h = h + (4.0 * scale).round() as i32;
            (left, top + margin.saturating_sub(2), mon_w, win_h)
        }
        BarPosition::BottomIslands => {
            let win_h = h + (4.0 * scale).round() as i32;
            (left, bottom_anchor - win_h - margin.saturating_sub(2), mon_w, win_h)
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

fn format_clock_parts(cfg: &AppConfig) -> (Option<String>, String) {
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
        return (None, time_part);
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
    (Some(format!("{} {:02}", weekday, st.wDay)), time_part)
}

#[inline]
fn hover_wash() -> D2D1_COLOR_F {
    rgba(255, 255, 255, 0.10)
}

#[inline]
fn active_wash() -> D2D1_COLOR_F {
    rgba(255, 255, 255, 0.09)
}

#[inline]
fn hair_divider() -> D2D1_COLOR_F {
    rgba(255, 255, 255, 0.12)
}

#[inline]
fn ring_track() -> D2D1_COLOR_F {
    rgba(255, 255, 255, 0.13)
}

// =============================================================================
// v3.2 LUXURY FLOATING GLASS CAPSULES (6 Symmetrically Centered Pills!)
// =============================================================================

fn paint_bar_layered(inner: &mut BarInner) {
    let Some(BarSurface::Layered(surface)) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let mut theme = theme_for_config_dynamic(&inner.config, inner.any_maximized);
    theme.bg.a = if inner.any_maximized {
        theme.bg.a.max(0.92)
    } else {
        theme.bg.a.clamp(0.82, 0.94)
    };

    // Leave clean 3px breathing room top/bottom for draw_glass_capsule's soft outer shadow halo
    let pill_h = (h - 6.0 * s).clamp(28.0 * s, 44.0 * s);
    let pill_y = (h - pill_h) * 0.5;
    let pill_r = pill_h * 0.5; // Full capsule radius!
    let pad = 14.0 * s;
    let cap_gap = 10.0 * s;
    let font_main = (pill_h * 0.31).clamp(11.5 * s, 13.0 * s);
    let font_sub = (font_main - 1.0 * s).max(10.0 * s);
    let icon_btn_w = 30.0 * s;
    let icon_btn_h = (pill_h - 8.0 * s).max(22.0 * s);
    let icon_btn_y = pill_y + (pill_h - icon_btn_h) * 0.5;
    let icon_sz = 14.5 * s;

    inner.hit_rects.clear();
    inner.app_hwnds.clear();

    surface.begin_draw();
    surface.clear_transparent();

    // --- Pre-measure Capsule 1: CPU ---
    let cpu_val = inner.stats.cpu_percent.round() as u32;
    let cpu_txt = format!("{}%", cpu_val);
    let spark_w = 42.0 * s;
    let (cpu_tw, _) = surface.measure_text(&cpu_txt, theme.font_family, font_main, true);
    let cap_cpu_w = if inner.config.show_cpu {
        pad + 15.0 * s + 6.0 * s + cpu_tw + 8.0 * s + spark_w + pad
    } else {
        0.0
    };

    // --- Pre-measure Capsule 2: RAM ---
    let ram_pct_txt = format!("{}%", inner.stats.ram_percent);
    let ram_gb_txt = format!("{:.1} GB", inner.stats.ram_used_gb);
    let ring_r = (8.0 * s).min(pill_h * 0.24);
    let (ram_w1, _) = surface.measure_text(&ram_pct_txt, theme.font_family, font_main, true);
    let (ram_w2, _) = surface.measure_text(&ram_gb_txt, theme.font_family, font_sub, false);
    let cap_ram_w = if inner.config.show_ram {
        pad + ring_r * 2.0 + 7.0 * s + ram_w1 + 5.0 * s + ram_w2 + pad
    } else {
        0.0
    };

    // --- Pre-measure Capsule 3: Disk ---
    let disk_gb_txt = format!("{:.1} GB", inner.stats.disk_free_gb);
    let disk_sub_txt = "free";
    let (disk_w1, _) = surface.measure_text(&disk_gb_txt, theme.font_family, font_main, true);
    let (disk_w2, _) = surface.measure_text(disk_sub_txt, theme.font_family, font_sub, false);
    let cap_disk_w = if inner.config.show_disk {
        pad + ring_r * 2.0 + 7.0 * s + disk_w1 + 4.0 * s + disk_w2 + pad
    } else {
        0.0
    };

    // --- Pre-measure Capsule 4: Greeting ---
    let greeting = time_of_day_greeting();
    let (gr_tw, _) = surface.measure_text(&greeting, theme.font_family, font_main, false);
    let mut cap_greet_w = if inner.config.show_greeting {
        pad + 6.0 * s + 8.0 * s + gr_tw + pad
    } else {
        0.0
    };

    // --- Pre-measure Capsule 6: Right Controls & Clock ---
    let (date_opt, time_str) = format_clock_parts(&inner.config);
    let (time_w, _) = surface.measure_text(&time_str, theme.font_family, font_main, true);
    let date_w = date_opt
        .as_ref()
        .map(|d| surface.measure_text(d, theme.font_family, font_sub, false).0)
        .unwrap_or(0.0);

    let bat_pct = if inner.config.show_battery {
        inner.stats.battery_percent
    } else {
        None
    };
    let bat_txt = bat_pct.map(|b| format!("{}%", b)).unwrap_or_default();
    let bat_tw = if bat_pct.is_some() {
        surface.measure_text(&bat_txt, theme.font_family, font_sub, false).0
    } else {
        0.0
    };

    let net_d = format!("↓{}", format_net_rate(inner.stats.net_down_bps));
    let net_u = format!("↑{}", format_net_rate(inner.stats.net_up_bps));
    let (net_dw, _) = surface.measure_text(&net_d, theme.font_family, font_sub, false);
    let (net_uw, _) = surface.measure_text(&net_u, theme.font_family, font_sub, false);
    let mut show_net_cap = inner.config.show_network;
    let net_block_w = net_dw + 8.0 * s + net_uw + 12.0 * s;

    let compute_right_w = |include_net: bool| -> f32 {
        let mut rw = pad * 2.0;
        if include_net {
            rw += net_block_w;
        }
        if inner.config.show_volume {
            rw += icon_btn_w + 4.0 * s;
        }
        if bat_pct.is_some() {
            rw += 18.0 * s + 5.0 * s + bat_tw + 8.0 * s;
        }
        if include_net || inner.config.show_volume || bat_pct.is_some() {
            rw += 9.0 * s; // hair divider
        }
        if date_w > 0.0 {
            rw += date_w + 7.0 * s;
        }
        rw += time_w + 10.0 * s; // hair divider after clock
        rw += icon_btn_w + 2.0 * s + icon_btn_w; // Game + Settings
        rw
    };

    // --- Pre-measure Capsule 5: App Dock ---
    let app_icon_sz = (pill_h - 14.0 * s).clamp(18.0 * s, 23.0 * s);
    let app_slot_w = 34.0 * s;
    let app_gap = 4.0 * s;
    let mut dock_base_w = pad * 2.0 + icon_btn_w;
    if inner.config.show_folders {
        dock_base_w += 3.0 * s + icon_btn_w;
    }

    let max_bar_w = (w - 12.0 * s).max(400.0);
    let mut cap_right_w = compute_right_w(show_net_cap);

    // Measure desired apps
    let mut app_widths: Vec<f32> = Vec::new();
    if inner.config.show_apps {
        for app in &inner.apps {
            let aw = if inner.config.icon_only_apps {
                app_slot_w
            } else {
                let (tw, _) =
                    surface.measure_text(&app.title, theme.font_family, font_sub, app.is_active);
                (tw + app_icon_sz + 18.0 * s).clamp(72.0 * s, 128.0 * s)
            };
            app_widths.push(aw);
        }
    }

    let calc_total = |greet_w: f32, right_w: f32, apps_slice: &[f32]| -> (f32, f32) {
        let dock_w = if apps_slice.is_empty() {
            dock_base_w
        } else {
            dock_base_w
                + 11.0 * s
                + apps_slice.iter().sum::<f32>()
                + app_gap * (apps_slice.len().saturating_sub(1) as f32)
        };
        let caps = [cap_cpu_w, cap_ram_w, cap_disk_w, greet_w, dock_w, right_w];
        let count = caps.iter().filter(|&&c| c > 0.0).count();
        let total = caps.iter().sum::<f32>() + cap_gap * (count.saturating_sub(1) as f32);
        (total, dock_w)
    };

    // Smart responsive fit: hide Greeting -> hide Net -> trim app count so ZERO overlap ever!
    let mut visible_app_count = app_widths.len();
    let (mut total_w, mut cap_dock_w) = calc_total(cap_greet_w, cap_right_w, &app_widths[..visible_app_count]);
    if total_w > max_bar_w && cap_greet_w > 0.0 {
        cap_greet_w = 0.0;
        let res = calc_total(cap_greet_w, cap_right_w, &app_widths[..visible_app_count]);
        total_w = res.0;
        cap_dock_w = res.1;
    }
    if total_w > max_bar_w && show_net_cap {
        show_net_cap = false;
        cap_right_w = compute_right_w(false);
        let res = calc_total(cap_greet_w, cap_right_w, &app_widths[..visible_app_count]);
        total_w = res.0;
        cap_dock_w = res.1;
    }
    while total_w > max_bar_w && visible_app_count > 1 {
        visible_app_count -= 1;
        let res = calc_total(cap_greet_w, cap_right_w, &app_widths[..visible_app_count]);
        total_w = res.0;
        cap_dock_w = res.1;
    }

    // Symmetrically center the entire floating capsule row!
    let mut x = ((w - total_w) * 0.5).max(6.0 * s);
    let cy = pill_y + pill_h * 0.5;

    // 1. CPU Capsule
    if cap_cpu_w > 0.0 {
        surface.draw_glass_capsule(x, pill_y, cap_cpu_w, pill_h, pill_r, &theme);
        let mut cx = x + pad;
        let cpu_col = if cpu_val >= 85 {
            theme.danger
        } else if cpu_val >= 60 {
            theme.warn
        } else {
            theme.accent
        };
        surface.draw_icon_cpu(cx + 7.5 * s, cy, 14.0 * s, theme.text_muted);
        cx += 15.0 * s + 6.0 * s;
        surface.draw_text(
            &cpu_txt,
            cx,
            pill_y,
            cpu_tw + 2.0,
            pill_h,
            theme.font_family,
            font_main,
            true,
            theme.text,
            TextAlign::Left,
        );
        cx += cpu_tw + 8.0 * s;
        let sh = (pill_h - 18.0 * s).clamp(13.0 * s, 18.0 * s);
        surface.draw_sparkline(cx, cy - sh * 0.5, spark_w, sh, &inner.stats.cpu_history, cpu_col);
        x += cap_cpu_w + cap_gap;
    }

    // 2. RAM Capsule
    if cap_ram_w > 0.0 {
        surface.draw_glass_capsule(x, pill_y, cap_ram_w, pill_h, pill_r, &theme);
        let mut cx = x + pad;
        let ram_col = if inner.stats.ram_percent >= 85 {
            theme.danger
        } else if inner.stats.ram_percent >= 70 {
            theme.warn
        } else {
            theme.accent_alt
        };
        surface.draw_ring_gauge(
            cx + ring_r,
            cy,
            ring_r,
            2.1 * s,
            (inner.stats.ram_percent as f32) / 100.0,
            ring_track(),
            ram_col,
        );
        cx += ring_r * 2.0 + 7.0 * s;
        surface.draw_text(
            &ram_pct_txt,
            cx,
            pill_y,
            ram_w1 + 2.0,
            pill_h,
            theme.font_family,
            font_main,
            true,
            theme.text,
            TextAlign::Left,
        );
        cx += ram_w1 + 5.0 * s;
        surface.draw_text(
            &ram_gb_txt,
            cx,
            pill_y,
            ram_w2 + 2.0,
            pill_h,
            theme.font_family,
            font_sub,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
        x += cap_ram_w + cap_gap;
    }

    // 3. Disk Capsule
    if cap_disk_w > 0.0 {
        surface.draw_glass_capsule(x, pill_y, cap_disk_w, pill_h, pill_r, &theme);
        let mut cx = x + pad;
        let disk_col = if inner.stats.disk_used_percent >= 90.0 {
            theme.danger
        } else if inner.stats.disk_used_percent >= 80.0 {
            theme.warn
        } else {
            theme.good
        };
        surface.draw_ring_gauge(
            cx + ring_r,
            cy,
            ring_r,
            2.1 * s,
            inner.stats.disk_used_percent / 100.0,
            ring_track(),
            disk_col,
        );
        cx += ring_r * 2.0 + 7.0 * s;
        surface.draw_text(
            &disk_gb_txt,
            cx,
            pill_y,
            disk_w1 + 2.0,
            pill_h,
            theme.font_family,
            font_main,
            true,
            theme.text,
            TextAlign::Left,
        );
        cx += disk_w1 + 4.0 * s;
        surface.draw_text(
            disk_sub_txt,
            cx,
            pill_y,
            disk_w2 + 2.0,
            pill_h,
            theme.font_family,
            font_sub,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
        x += cap_disk_w + cap_gap;
    }

    // 4. Greeting Capsule
    if cap_greet_w > 0.0 {
        surface.draw_glass_capsule(x, pill_y, cap_greet_w, pill_h, pill_r, &theme);
        surface.draw_circle(x + pad + 3.0 * s, cy, 3.2 * s, theme.good);
        surface.draw_text(
            &greeting,
            x + pad + 14.0 * s,
            pill_y,
            gr_tw + 2.0,
            pill_h,
            theme.font_family,
            font_main,
            false,
            theme.text,
            TextAlign::Left,
        );
        x += cap_greet_w + cap_gap;
    }

    // 5. App Dock Capsule (Zero nested boxes — soft hover wash + glowing bottom dot!)
    surface.draw_glass_capsule(x, pill_y, cap_dock_w, pill_h, pill_r, &theme);
    let mut dx = x + pad;

    // Apps launcher vector icon
    if inner.hovered_id == Some(BTN_SEARCH) {
        surface.fill_rounded_rect(dx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, hover_wash());
    }
    surface.draw_icon_apps(
        dx + icon_btn_w * 0.5,
        cy,
        icon_sz,
        if inner.hovered_id == Some(BTN_SEARCH) { theme.accent } else { theme.text },
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_SEARCH, dx, icon_btn_y, icon_btn_w, icon_btn_h));
    dx += icon_btn_w;

    // Folder Stacks vector icon
    if inner.config.show_folders {
        dx += 3.0 * s;
        if inner.hovered_id == Some(BTN_FOLDERS) {
            surface.fill_rounded_rect(dx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, hover_wash());
        }
        surface.draw_icon_folder(
            dx + icon_btn_w * 0.5,
            cy,
            icon_sz,
            if inner.hovered_id == Some(BTN_FOLDERS) { theme.accent } else { theme.text_muted },
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_FOLDERS, dx, icon_btn_y, icon_btn_w, icon_btn_h));
        dx += icon_btn_w;
    }

    // Open Apps
    if visible_app_count > 0 {
        dx += 5.0 * s;
        surface.draw_line(dx, pill_y + 9.0 * s, dx, pill_y + pill_h - 9.0 * s, 1.0, hair_divider());
        dx += 6.0 * s;

        for idx in 0..visible_app_count {
            let app = &inner.apps[idx];
            let aw = app_widths[idx];
            let hit_id = BTN_APP_BASE + (idx as u32);
            let hovered = inner.hovered_id == Some(hit_id);

            if hovered {
                surface.fill_rounded_rect(dx, icon_btn_y, aw, icon_btn_h, 8.0 * s, hover_wash());
            } else if app.is_active {
                surface.fill_rounded_rect(dx, icon_btn_y, aw, icon_btn_h, 8.0 * s, active_wash());
            }

            if inner.config.icon_only_apps {
                let ix = dx + (aw - app_icon_sz) * 0.5;
                let iy_i = cy - app_icon_sz * 0.5 - if app.is_active { 1.2 * s } else { 0.0 };
                let drew = surface.draw_window_icon(app.hwnd, ix, iy_i, app_icon_sz);
                if !drew {
                    let mono: String = app.title.chars().take(2).collect();
                    surface.draw_text(
                        &mono,
                        dx,
                        pill_y,
                        aw,
                        pill_h,
                        theme.font_family,
                        font_sub,
                        app.is_active,
                        if app.is_minimized { theme.text_muted } else { theme.text },
                        TextAlign::Center,
                    );
                }
                if app.is_active {
                    let ind_w = 12.0 * s;
                    let ind_h = 2.5 * s;
                    surface.fill_rounded_rect(
                        dx + (aw - ind_w) * 0.5,
                        pill_y + pill_h - ind_h - 2.0 * s,
                        ind_w,
                        ind_h,
                        ind_h * 0.5,
                        theme.accent,
                    );
                }
            } else {
                let ix = dx + 6.0 * s;
                let iy_i = cy - app_icon_sz * 0.5;
                let drew = surface.draw_window_icon(app.hwnd, ix, iy_i, app_icon_sz);
                let tx = if drew { ix + app_icon_sz + 5.0 * s } else { dx + 7.0 * s };
                surface.draw_text(
                    &app.title,
                    tx,
                    pill_y,
                    (dx + aw - tx - 6.0 * s).max(1.0),
                    pill_h,
                    theme.font_family,
                    font_sub,
                    app.is_active,
                    if app.is_minimized && !app.is_active { theme.text_muted } else { theme.text },
                    TextAlign::Left,
                );
                if app.is_active {
                    let ind_w = 16.0 * s;
                    let ind_h = 2.5 * s;
                    surface.fill_rounded_rect(
                        dx + (aw - ind_w) * 0.5,
                        pill_y + pill_h - ind_h - 2.0 * s,
                        ind_w,
                        ind_h,
                        ind_h * 0.5,
                        theme.accent,
                    );
                }
            }

            inner
                .hit_rects
                .push(HitRect::new(hit_id, dx, icon_btn_y, aw, icon_btn_h));
            inner.app_hwnds.push(app.hwnd);
            dx += aw + app_gap;
        }
    }
    x += cap_dock_w + cap_gap;

    // 6. Right System & Controls Capsule (Vector Icons — ZERO nested boxes!)
    surface.draw_glass_capsule(x, pill_y, cap_right_w, pill_h, pill_r, &theme);
    let mut rx = x + pad;
    let mut drew_left_sys = false;

    if show_net_cap {
        surface.draw_text(&net_d, rx, pill_y, net_dw + 2.0, pill_h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Left);
        rx += net_dw + 8.0 * s;
        surface.draw_text(&net_u, rx, pill_y, net_uw + 2.0, pill_h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Left);
        rx += net_uw + 12.0 * s;
        drew_left_sys = true;
    }

    if inner.config.show_volume {
        if inner.hovered_id == Some(BTN_VOLUME) {
            surface.fill_rounded_rect(rx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, hover_wash());
        }
        surface.draw_icon_volume(
            rx + icon_btn_w * 0.5,
            cy,
            icon_sz,
            inner.stats.volume_percent.unwrap_or(50),
            inner.stats.volume_muted,
            theme.text,
            theme.warn,
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_VOLUME, rx, icon_btn_y, icon_btn_w, icon_btn_h));
        rx += icon_btn_w + 4.0 * s;
        drew_left_sys = true;
    }

    if let Some(bp) = bat_pct {
        let bat_fill = if inner.stats.battery_charging || bp >= 40 {
            theme.good
        } else if bp >= 20 {
            theme.warn
        } else {
            theme.danger
        };
        surface.draw_icon_battery(
            rx + 9.0 * s,
            cy,
            16.0 * s,
            bp,
            inner.stats.battery_charging,
            theme.text_muted,
            bat_fill,
        );
        rx += 18.0 * s + 5.0 * s;
        surface.draw_text(
            &bat_txt,
            rx,
            pill_y,
            bat_tw + 2.0,
            pill_h,
            theme.font_family,
            font_sub,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
        rx += bat_tw + 8.0 * s;
        drew_left_sys = true;
    }

    if drew_left_sys {
        surface.draw_line(rx, pill_y + 9.0 * s, rx, pill_y + pill_h - 9.0 * s, 1.0, hair_divider());
        rx += 9.0 * s;
    }

    // Date (muted) + Time (bright bold)
    if let Some(ref d_str) = date_opt {
        surface.draw_text(
            d_str,
            rx,
            pill_y,
            date_w + 2.0,
            pill_h,
            theme.font_family,
            font_sub,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
        rx += date_w + 7.0 * s;
    }
    surface.draw_text(
        &time_str,
        rx,
        pill_y,
        time_w + 2.0,
        pill_h,
        theme.font_family,
        font_main,
        true,
        theme.text,
        TextAlign::Left,
    );
    rx += time_w + 5.0 * s;

    surface.draw_line(rx, pill_y + 9.0 * s, rx, pill_y + pill_h - 9.0 * s, 1.0, hair_divider());
    rx += 5.0 * s;

    // Game Mode vector icon
    if inner.hovered_id == Some(BTN_GAME) {
        surface.fill_rounded_rect(rx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, hover_wash());
    } else if inner.game_mode {
        surface.fill_rounded_rect(rx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, active_wash());
    }
    surface.draw_icon_game(
        rx + icon_btn_w * 0.5,
        cy,
        icon_sz,
        if inner.game_mode { theme.accent } else { theme.text_muted },
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_GAME, rx, icon_btn_y, icon_btn_w, icon_btn_h));
    rx += icon_btn_w + 2.0 * s;

    // Settings vector icon
    if inner.hovered_id == Some(BTN_SETTINGS) {
        surface.fill_rounded_rect(rx, icon_btn_y, icon_btn_w, icon_btn_h, 8.0 * s, hover_wash());
    }
    surface.draw_icon_settings(
        rx + icon_btn_w * 0.5,
        cy,
        icon_sz,
        if inner.hovered_id == Some(BTN_SETTINGS) { theme.text } else { theme.text_muted },
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_SETTINGS, rx, icon_btn_y, icon_btn_w, icon_btn_h));

    let _ = surface.end_draw_and_present(inner.screen_x, inner.screen_y);
}

// =============================================================================
// CLASSIC SINGLE-BAR RENDERER (Zero Nested Boxes + Crisp Vector Icons!)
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

    let pad_x = 12.0 * s;
    let cy = h * 0.5;
    let btn_h = (h - 8.0 * s).clamp(22.0 * s, 32.0 * s);
    let btn_y = cy - btn_h * 0.5;
    let icon_btn_w = 30.0 * s;
    let icon_sz = 14.5 * s;
    let font_main = (h * 0.30).clamp(11.5 * s, 13.0 * s);
    let font_sub = (font_main - 1.0 * s).max(10.0 * s);

    // RIGHT CLUSTER (Vector icons, zero nested boxes)
    let mut right_x = w - pad_x;

    // Settings
    right_x -= icon_btn_w;
    if inner.hovered_id == Some(BTN_SETTINGS) {
        surface.fill_rounded_rect(right_x, btn_y, icon_btn_w, btn_h, 8.0 * s, hover_wash());
    }
    surface.draw_icon_settings(right_x + icon_btn_w * 0.5, cy, icon_sz, theme.text_muted);
    inner
        .hit_rects
        .push(HitRect::new(BTN_SETTINGS, right_x, btn_y, icon_btn_w, btn_h));
    right_x -= 4.0 * s;

    // Game Mode
    right_x -= icon_btn_w;
    if inner.hovered_id == Some(BTN_GAME) {
        surface.fill_rounded_rect(right_x, btn_y, icon_btn_w, btn_h, 8.0 * s, hover_wash());
    } else if inner.game_mode {
        surface.fill_rounded_rect(right_x, btn_y, icon_btn_w, btn_h, 8.0 * s, active_wash());
    }
    surface.draw_icon_game(
        right_x + icon_btn_w * 0.5,
        cy,
        icon_sz,
        if inner.game_mode { theme.accent } else { theme.text_muted },
    );
    inner
        .hit_rects
        .push(HitRect::new(BTN_GAME, right_x, btn_y, icon_btn_w, btn_h));
    right_x -= 6.0 * s;

    // Volume
    if inner.config.show_volume {
        right_x -= icon_btn_w;
        if inner.hovered_id == Some(BTN_VOLUME) {
            surface.fill_rounded_rect(right_x, btn_y, icon_btn_w, btn_h, 8.0 * s, hover_wash());
        }
        surface.draw_icon_volume(
            right_x + icon_btn_w * 0.5,
            cy,
            icon_sz,
            inner.stats.volume_percent.unwrap_or(50),
            inner.stats.volume_muted,
            theme.text,
            theme.warn,
        );
        inner
            .hit_rects
            .push(HitRect::new(BTN_VOLUME, right_x, btn_y, icon_btn_w, btn_h));
        right_x -= 8.0 * s;
    }

    // Battery
    if inner.config.show_battery {
        if let Some(bp) = inner.stats.battery_percent {
            let bat_txt = format!("{}%", bp);
            let (bw, _) = surface.measure_text(&bat_txt, theme.font_family, font_sub, false);
            let bat_fill = if inner.stats.battery_charging || bp >= 40 {
                theme.good
            } else if bp >= 20 {
                theme.warn
            } else {
                theme.danger
            };
            right_x -= bw + 2.0;
            surface.draw_text(&bat_txt, right_x, 0.0, bw + 2.0, h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Left);
            right_x -= 22.0 * s;
            surface.draw_icon_battery(right_x + 9.0 * s, cy, 16.0 * s, bp, inner.stats.battery_charging, theme.text_muted, bat_fill);
            right_x -= 10.0 * s;
        }
    }

    // Divider before telemetry
    surface.draw_line(right_x, btn_y + 4.0 * s, right_x, btn_y + btn_h - 4.0 * s, 1.0, hair_divider());
    right_x -= 10.0 * s;

    // Telemetry chips (Disk, RAM, CPU, Net)
    if inner.config.show_disk {
        let lbl = format!("SSD {:.0}G", inner.stats.disk_free_gb);
        let (tw, _) = surface.measure_text(&lbl, theme.font_family, font_sub, false);
        right_x -= tw + 8.0 * s;
        surface.draw_text(&lbl, right_x, 0.0, tw + 8.0 * s, h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Center);
    }
    if inner.config.show_ram {
        let lbl = format!("RAM {}%", inner.stats.ram_percent);
        let (tw, _) = surface.measure_text(&lbl, theme.font_family, font_sub, false);
        right_x -= tw + 10.0 * s;
        surface.draw_text(&lbl, right_x, 0.0, tw + 10.0 * s, h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Center);
    }
    if inner.config.show_cpu {
        let lbl = format!("CPU {:.0}%", inner.stats.cpu_percent);
        let (tw, _) = surface.measure_text(&lbl, theme.font_family, font_sub, true);
        right_x -= tw + 10.0 * s;
        surface.draw_text(&lbl, right_x, 0.0, tw + 10.0 * s, h, theme.font_family, font_sub, true, theme.text, TextAlign::Center);
    }
    if inner.config.show_network {
        let u = format!("↑{}", format_net_rate(inner.stats.net_up_bps));
        let d = format!("↓{}", format_net_rate(inner.stats.net_down_bps));
        let (uw, _) = surface.measure_text(&u, theme.font_family, font_sub, false);
        let (dw, _) = surface.measure_text(&d, theme.font_family, font_sub, false);
        right_x -= uw + 4.0 * s;
        surface.draw_text(&u, right_x, 0.0, uw + 4.0 * s, h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Left);
        right_x -= 10.0 * s + dw + 4.0 * s;
        surface.draw_text(&d, right_x, 0.0, dw + 4.0 * s, h, theme.font_family, font_sub, false, theme.text_muted, TextAlign::Left);
        right_x -= 8.0 * s;
    }

    // CENTER CLOCK
    let (date_opt, time_str) = format_clock_parts(&inner.config);
    let clock_full = match date_opt {
        Some(d) => format!("{}   {}", d, time_str),
        None => time_str,
    };
    let (cw, _) = surface.measure_text(&clock_full, theme.font_family, font_main, true);
    let clock_w = cw + 16.0 * s;
    let center_x = (w - clock_w) * 0.5;
    let left_limit_x = if center_x + clock_w + 10.0 * s <= right_x && center_x >= 260.0 * s {
        surface.draw_text(&clock_full, center_x, 0.0, clock_w, h, theme.font_family, font_main, true, theme.text, TextAlign::Center);
        center_x - 10.0 * s
    } else {
        right_x -= clock_w;
        surface.draw_text(&clock_full, right_x, 0.0, clock_w, h, theme.font_family, font_main, true, theme.text, TextAlign::Center);
        right_x - 10.0 * s
    };

    // LEFT CLUSTER
    let mut left_x = pad_x;
    if inner.hovered_id == Some(BTN_SEARCH) {
        surface.fill_rounded_rect(left_x, btn_y, icon_btn_w, btn_h, 8.0 * s, hover_wash());
    }
    surface.draw_icon_apps(left_x + icon_btn_w * 0.5, cy, icon_sz, theme.text);
    inner
        .hit_rects
        .push(HitRect::new(BTN_SEARCH, left_x, btn_y, icon_btn_w, btn_h));
    left_x += icon_btn_w + 4.0 * s;

    if inner.config.show_folders {
        if inner.hovered_id == Some(BTN_FOLDERS) {
            surface.fill_rounded_rect(left_x, btn_y, icon_btn_w, btn_h, 8.0 * s, hover_wash());
        }
        surface.draw_icon_folder(left_x + icon_btn_w * 0.5, cy, icon_sz, theme.text_muted);
        inner
            .hit_rects
            .push(HitRect::new(BTN_FOLDERS, left_x, btn_y, icon_btn_w, btn_h));
        left_x += icon_btn_w + 6.0 * s;
    }

    if inner.config.show_apps && !inner.apps.is_empty() && left_x + 40.0 * s < left_limit_x {
        surface.draw_line(left_x, btn_y + 4.0 * s, left_x, btn_y + btn_h - 4.0 * s, 1.0, hair_divider());
        left_x += 8.0 * s;
        let app_icon_sz = (btn_h - 8.0 * s).clamp(16.0 * s, 21.0 * s);
        for (idx, app) in inner.apps.iter().enumerate() {
            let pw = if inner.config.icon_only_apps {
                34.0 * s
            } else {
                let (tw, _) = surface.measure_text(&app.title, theme.font_family, font_sub, app.is_active);
                (tw + app_icon_sz + 18.0 * s).clamp(72.0 * s, 136.0 * s)
            };
            if left_x + pw > left_limit_x {
                break;
            }
            let hit_id = BTN_APP_BASE + (idx as u32);
            let hovered = inner.hovered_id == Some(hit_id);
            if hovered {
                surface.fill_rounded_rect(left_x, btn_y, pw, btn_h, 8.0 * s, hover_wash());
            } else if app.is_active {
                surface.fill_rounded_rect(left_x, btn_y, pw, btn_h, 8.0 * s, active_wash());
            }

            if inner.config.icon_only_apps {
                let ix = left_x + (pw - app_icon_sz) * 0.5;
                let iy_i = cy - app_icon_sz * 0.5;
                let drew = surface.draw_window_icon(app.hwnd, ix, iy_i, app_icon_sz);
                if !drew {
                    let mono: String = app.title.chars().take(2).collect();
                    surface.draw_text(&mono, left_x, btn_y, pw, btn_h, theme.font_family, font_sub, app.is_active, theme.text, TextAlign::Center);
                }
            } else {
                let ix = left_x + 6.0 * s;
                let iy_i = cy - app_icon_sz * 0.5;
                let drew = surface.draw_window_icon(app.hwnd, ix, iy_i, app_icon_sz);
                let tx = if drew { ix + app_icon_sz + 5.0 * s } else { left_x + 7.0 * s };
                surface.draw_text(&app.title, tx, btn_y, (left_x + pw - tx - 6.0 * s).max(1.0), btn_h, theme.font_family, font_sub, app.is_active, theme.text, TextAlign::Left);
            }
            if app.is_active {
                let ind_w = 12.0 * s;
                surface.fill_rounded_rect(left_x + (pw - ind_w) * 0.5, h - 3.5 * s, ind_w, 2.5 * s, 1.2 * s, theme.accent);
            }
            inner.hit_rects.push(HitRect::new(hit_id, left_x, btn_y, pw, btn_h));
            inner.app_hwnds.push(app.hwnd);
            left_x += pw + 4.0 * s;
        }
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
