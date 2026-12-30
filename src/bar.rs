use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HMENU,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_NOACTIVATE, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_APP, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::config::{AppConfig, BarPosition};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::taskbar::OpenApp;
use crate::telemetry::{enumerate_monitors, format_net_rate, SystemStats};
use crate::theme::theme_for_config_dynamic;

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

// v3.0 settings commands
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

const BTN_SEARCH: u32 = 1;
const BTN_FOLDERS: u32 = 2;
const BTN_VOLUME: u32 = 3;
const BTN_GAME: u32 = 4;
const BTN_SETTINGS: u32 = 5;
const BTN_APP_BASE: u32 = 100;

struct BarInner {
    controller_hwnd: HWND,
    surface: Option<D2dSurface>,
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

            let (x, y, w, h) = compute_bar_rect(config, 1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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

            let theme = theme_for_config_dynamic(config, false);
            let rounded = is_floating_position(config.position);
            apply_window_style(hwnd, rounded, theme.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            BAR_STATE.with(|cell| {
                *cell.borrow_mut() = Some(BarInner {
                    controller_hwnd,
                    surface,
                    config: config.clone(),
                    stats: SystemStats::default(),
                    apps: Vec::new(),
                    any_maximized: false,
                    game_mode: false,
                    hit_rects: Vec::with_capacity(24),
                    app_hwnds: Vec::with_capacity(12),
                    hovered_id: None,
                    tracking_mouse: false,
                    visible: true,
                });
            });

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(hwnd, None, false);

            Ok(Self { hwnd })
        }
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
        let mut need_style = false;
        BAR_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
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

        if need_reposition {
            self.reposition(config);
        }
        if need_style {
            let theme = theme_for_config_dynamic(config, any_maximized);
            let rounded = is_floating_position(config.position);
            apply_window_style(self.hwnd, rounded, theme.use_acrylic);
        }

        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn reposition(&self, config: &AppConfig) {
        let scale = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_bar_rect(config, scale);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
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
            let _ = InvalidateRect(self.hwnd, None, false);
        }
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
                        surf.clear_icon_cache();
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

#[inline]
const fn is_floating_position(pos: BarPosition) -> bool {
    matches!(pos, BarPosition::TopPill | BarPosition::BottomDock)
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
        BarPosition::BottomSlim => {
            let y = bottom_anchor - h;
            (left, y, mon_w, h)
        }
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

fn paint_bar(inner: &mut BarInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config_dynamic(&inner.config, inner.any_maximized);
    let floating = is_floating_position(inner.config.position);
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

    // =========================================================================
    // 1. RIGHT CLUSTER: [Net] [CPU] [RAM] [BAT] | [Vol] [Game] [⚙]
    // =========================================================================
    let mut right_x = w - pad_x;

    // Settings pill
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

    // Game Mode pill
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

    // Interactive Volume pill (click to mute, wheel to adjust ±5%)
    if inner.config.show_volume {
        let vol_lbl = if inner.stats.volume_muted {
            "Muted".to_string()
        } else if let Some(v) = inner.stats.volume_percent {
            format!("Vol {}%", v)
        } else {
            "Vol --".to_string()
        };
        let (vw, _) = surface.measure_text(&vol_lbl, theme.font_family, small_font, inner.stats.volume_muted);
        let vol_w = (vw + 16.0 * s).max(56.0 * s);
        right_x -= vol_w;
        surface.draw_pill_button(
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

    // Telemetry chips (Battery, RAM, CPU, Network)
    let mut telemetry_items: Vec<(String, windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F, bool)> =
        Vec::new();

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

    if inner.config.show_network {
        let net_lbl = format!(
            "↓{} ↑{}",
            format_net_rate(inner.stats.net_down_bps),
            format_net_rate(inner.stats.net_up_bps)
        );
        telemetry_items.push((net_lbl, theme.text_muted, false));
    }

    let mut any_telemetry = false;
    if !telemetry_items.is_empty() {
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
        any_telemetry = true;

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
    }

    // =========================================================================
    // 2. CLOCK (Centered if clean room exists, otherwise docked neatly right)
    // =========================================================================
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

    // =========================================================================
    // 3. LEFT CLUSTER: [⌘ Apps] [Files] | [Open Apps with Real Icons]
    // =========================================================================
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

    // Open Apps Strip with Real Window Icons
    if inner.config.show_apps && !inner.apps.is_empty() && left_x + 76.0 * s < left_limit_x {
        surface.draw_line(
            left_x - 2.0 * s,
            pill_y + 4.0 * s,
            left_x - 2.0 * s,
            pill_y + pill_h - 4.0 * s,
            1.0,
            theme.border,
        );
        left_x += 6.0 * s;

        let avail = (left_limit_x - left_x).max(0.0);
        let count = inner.apps.len();
        let max_pill_w = 156.0 * s;
        let min_pill_w = 72.0 * s;
        let icon_sz = (pill_h - 10.0 * s).clamp(14.0 * s, 18.0 * s);
        let total_gaps = gap * (count.saturating_sub(1) as f32);
        let per_app_cap = ((avail - total_gaps) / (count as f32)).min(max_pill_w);

        for (idx, app) in inner.apps.iter().enumerate() {
            let (tw, _) =
                surface.measure_text(&app.title, theme.font_family, small_font, app.is_active);
            let desired = (tw + icon_sz + 24.0 * s).clamp(min_pill_w, max_pill_w);
            let pw = desired.min(per_app_cap.max(min_pill_w));
            if left_x + pw > left_limit_x {
                break;
            }

            let hit_id = BTN_APP_BASE + (idx as u32);
            let hovered = inner.hovered_id == Some(hit_id);

            let pill_r = (theme.corner_radius * 0.55 * s).clamp(4.0, pill_h * 0.5);
            let bg = if app.is_active || hovered {
                theme.surface
            } else {
                let mut subtle = theme.surface;
                subtle.a *= 0.52;
                subtle
            };
            let border = if app.is_active {
                theme.accent
            } else if hovered {
                theme.border
            } else {
                let mut b = theme.border;
                b.a *= 0.45;
                b
            };
            let fg = if app.is_minimized && !app.is_active {
                theme.text_muted
            } else {
                theme.text
            };

            surface.fill_rounded_rect(left_x, pill_y, pw, pill_h, pill_r, bg);
            surface.stroke_rounded_rect(left_x, pill_y, pw, pill_h, pill_r, 1.0, border);

            let icon_x = left_x + 7.0 * s;
            let icon_y = pill_y + (pill_h - icon_sz) * 0.5;
            let drew_icon = surface.draw_window_icon(app.hwnd, icon_x, icon_y, icon_sz);

            let text_x = if drew_icon {
                icon_x + icon_sz + 6.0 * s
            } else {
                left_x + 8.0 * s
            };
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
                fg,
                TextAlign::Left,
            );

            if app.is_active {
                let ind_w = (pw * 0.44).clamp(16.0 * s, 44.0 * s);
                let ind_h = (2.5 * s).max(2.0);
                let ind_x = left_x + (pw - ind_w) * 0.5;
                let ind_y = pill_y + pill_h - ind_h - 1.0;
                surface.fill_rounded_rect(ind_x, ind_y, ind_w, ind_h, ind_h * 0.5, theme.accent);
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
                                let _ = surf.resize(w, h);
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
                let _ = InvalidateRect(hwnd, None, false);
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
                let _ = InvalidateRect(hwnd, None, false);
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
                            paint_bar(inner);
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
