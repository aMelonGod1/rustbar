#![windows_subsystem = "windows"]

mod bar;
mod borders;
mod calc;
mod clipboard;
mod config;
mod flyout;
mod frecency;
mod hud;
mod launcher;
mod power;
mod powertools;
mod render;
mod settings;
mod taskbar;
mod telemetry;
mod theme;
mod tray;
mod widget;

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT, MOD_WIN, VK_DOWN,
    VK_LEFT, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
    GetForegroundWindow, GetMessageW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetTimer, TranslateMessage, EVENT_SYSTEM_FOREGROUND, HMENU, MSG,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLIPBOARDUPDATE, WM_COMMAND,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_OVERLAPPED,
};

use crate::bar::{
    StatusBar, CMD_ACTIVATE_APP, CMD_ADJUST_VOLUME, CMD_COLOR_PICKED, CMD_CYCLE_MONITOR,
    CMD_CYCLE_POSITION, CMD_CYCLE_THEME, CMD_EXPORT_PRESET, CMD_IMPORT_PRESET, CMD_OPEN_CLIPBOARD,
    CMD_OPEN_SETTINGS, CMD_QUIT, CMD_RESET_DEFAULTS, CMD_SET_ACCENT, CMD_SET_HUD_CORNER,
    CMD_SET_POSITION, CMD_SET_THEME, CMD_SNAP_ZONE, CMD_START_COLOR_PICKER, CMD_STEP_HEIGHT,
    CMD_STEP_MARGIN, CMD_STEP_OPACITY, CMD_STEP_RADIUS, CMD_STEP_SNAP_GAP, CMD_TOAST_MESSAGE,
    CMD_TOGGLE_ACRYLIC, CMD_TOGGLE_ALWAYS_ON_TOP, CMD_TOGGLE_AUTO_GAME, CMD_TOGGLE_AUTO_HIDE,
    CMD_TOGGLE_BORDERS,
    CMD_TOGGLE_CLOCK_24H, CMD_TOGGLE_CLOCK_SECONDS, CMD_TOGGLE_DYNAMIC_BAR,
    CMD_TOGGLE_ENABLE_CLIPBOARD, CMD_TOGGLE_ENABLE_PICKER, CMD_TOGGLE_ENABLE_SNAP,
    CMD_TOGGLE_ENABLE_TOP, CMD_TOGGLE_FOLDERS, CMD_TOGGLE_FOLDER_SORT, CMD_TOGGLE_GAME_HIDE_BAR,
    CMD_TOGGLE_GAME_MODE, CMD_TOGGLE_GAME_POWER_BOOST, CMD_TOGGLE_HIDE_TASKBAR,
    CMD_TOGGLE_HUD_CPU, CMD_TOGGLE_HUD_ENABLED, CMD_TOGGLE_HUD_FPS, CMD_TOGGLE_HUD_GPU,
    CMD_TOGGLE_HUD_RAM, CMD_TOGGLE_ICON_ONLY_APPS, CMD_TOGGLE_LAUNCHER, CMD_TOGGLE_MUTE,
    CMD_TOGGLE_RESERVE_SPACE, CMD_TOGGLE_RUN_AT_STARTUP, CMD_TOGGLE_SHOW_ACTIVE_TITLE,
    CMD_TOGGLE_SHOW_APPS, CMD_TOGGLE_SHOW_BATTERY, CMD_TOGGLE_SHOW_CPU, CMD_TOGGLE_SHOW_DATE,
    CMD_TOGGLE_SHOW_DISK, CMD_TOGGLE_SHOW_FOLDERS, CMD_TOGGLE_SHOW_GREETING,
    CMD_TOGGLE_SHOW_NETWORK, CMD_TOGGLE_SHOW_RAM, CMD_TOGGLE_SHOW_VOLUME, CMD_TOGGLE_WIDGET,
    CMD_TOGGLE_WIDGET_NET, WM_APP_CMD,
};
use crate::borders::BorderManager;
use crate::clipboard::ClipboardHistory;
use crate::config::{AppConfig, BarPosition, HudCorner, ThemeKind};
use crate::flyout::{ColorPickerOverlay, FolderFlyout, ToastOverlay};
use crate::hud::GamingHud;
use crate::launcher::LauncherWindow;
use crate::power::PowerManager;
use crate::powertools::{
    format_hex, parse_hotkey, snap_foreground_window, AlwaysOnTopManager, SnapZone,
};
use crate::render::create_factory;
use crate::settings::SettingsWindow;
use crate::taskbar::{
    activate_or_toggle_window, enumerate_open_windows, is_cursor_near_bar_edge, set_run_at_startup,
    AppBarController, TaskbarController,
};
use crate::telemetry::{
    adjust_master_volume, enumerate_monitors, is_any_window_maximized, is_fullscreen_game_active,
    toggle_master_mute, TelemetryCollector,
};
use crate::theme::{colorref, theme_for_config, ACCENT_SWATCHES};
use crate::tray::{TrayIcon, WM_TRAYICON};
use crate::widget::DesktopWidget;

const HOTKEY_LAUNCHER: i32 = 1;
const HOTKEY_GAME_MODE: i32 = 2;
const HOTKEY_COLOR_PICKER: i32 = 3;
const HOTKEY_ALWAYS_ON_TOP: i32 = 4;
const HOTKEY_CLIPBOARD: i32 = 5;
const HOTKEY_SNAP_LEFT: i32 = 6;
const HOTKEY_SNAP_RIGHT: i32 = 7;
const HOTKEY_SNAP_UP: i32 = 8;
const HOTKEY_SNAP_DOWN: i32 = 9;
const HOTKEY_SNAP_CENTER: i32 = 10;

const TIMER_NORMAL: usize = 1;
const TIMER_GAME: usize = 2;
const TIMER_AUTO_GAME: usize = 3;
const TIMER_AUTO_HIDE: usize = 4;

const WM_APP_FOREGROUND: u32 = WM_APP + 11;

static CONTROLLER_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_OPEN_SETTINGS_IPC: AtomicU32 = AtomicU32::new(0);

struct AppState {
    ctrl_hwnd: HWND,
    own_pid: u32,
    config: AppConfig,
    game_mode: bool,
    auto_game_triggered: bool,
    telemetry: TelemetryCollector,
    power: PowerManager,
    borders: BorderManager,
    taskbar: TaskbarController,
    appbar: AppBarController,
    clipboard: ClipboardHistory,
    always_on_top: AlwaysOnTopManager,
    bar: StatusBar,
    widget: DesktopWidget,
    hud: GamingHud,
    launcher: LauncherWindow,
    settings: SettingsWindow,
    folders: FolderFlyout,
    toast: ToastOverlay,
    picker: ColorPickerOverlay,
    tray: TrayIcon,
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn tick_normal(&mut self) {
        if self.game_mode {
            return;
        }
        let stats = self.telemetry.sample_basic();
        let apps = if self.config.show_apps {
            enumerate_open_windows(self.own_pid)
        } else {
            Vec::new()
        };
        let any_max = if self.config.dynamic_bar_mode {
            is_any_window_maximized(self.own_pid)
        } else {
            false
        };
        self.bar
            .update(&self.config, &stats, &apps, any_max, false);
        if self.config.widget_visible {
            self.widget.update(&self.config, &stats);
        }
    }

    fn tick_gaming(&mut self) {
        if !self.game_mode {
            return;
        }
        let stats = self.telemetry.sample_gaming();
        if self.config.fps_hud_enabled {
            self.hud.update(&self.config, &stats);
        }
        if !self.config.game_mode_hide_bar {
            let apps = if self.config.show_apps {
                enumerate_open_windows(self.own_pid)
            } else {
                Vec::new()
            };
            self.bar
                .update(&self.config, &stats, &apps, true, true);
        }
    }

    fn tick_auto_game_check(&mut self) {
        if !self.config.auto_game_mode {
            return;
        }
        let fs_active = is_fullscreen_game_active(self.own_pid, &self.config.border_exclusions);
        if fs_active && !self.game_mode {
            self.auto_game_triggered = true;
            self.set_game_mode(true, true);
        } else if !fs_active && self.game_mode && self.auto_game_triggered {
            self.auto_game_triggered = false;
            self.set_game_mode(false, true);
        }
    }

    fn update_appbar(&mut self) {
        let should_reserve = self.config.reserve_bar_space
            && !self.config.auto_hide_bar
            && (!self.game_mode || !self.config.game_mode_hide_bar);
        if !should_reserve {
            self.appbar.unregister();
            self.bar.reposition_with_reserved(&self.config, None);
            return;
        }
        let monitors = enumerate_monitors();
        let mon = monitors
            .get(self.config.target_monitor)
            .or_else(|| monitors.first());
        let rect = match mon {
            Some(m) => (m.left, m.top, m.right, m.bottom),
            None => (0, 0, 1920, 1080),
        };
        let height_px = self.bar.reserved_height_px(&self.config);
        let reserved = self.appbar.update(
            self.bar.hwnd(),
            true,
            self.config.position.is_top(),
            rect,
            height_px,
        );
        self.bar.reposition_with_reserved(&self.config, reserved);
    }

    fn tick_auto_hide(&mut self) {
        if !self.config.auto_hide_bar || self.game_mode {
            return;
        }
        let monitors = enumerate_monitors();
        let mon = monitors
            .get(self.config.target_monitor)
            .or_else(|| monitors.first());
        let rect = match mon {
            Some(m) => (m.left, m.top, m.right, m.bottom),
            None => (0, 0, 1920, 1080),
        };
        let trigger_px = if self.bar.is_visible() {
            self.bar.reserved_height_px(&self.config) + 12
        } else {
            8
        };
        let near = is_cursor_near_bar_edge(rect, self.config.position.is_top(), trigger_px);
        if near && !self.bar.is_visible() {
            self.bar.show();
        } else if !near && self.bar.is_visible() {
            self.bar.hide();
        }
    }

    fn sync_config_everywhere(&mut self) {
        self.config.clamp_fields();
        let _ = self.config.save();

        let colors = theme_for_config(&self.config);
        self.borders
            .set_colors(colors.dwm_border_colorref, colors.dwm_inactive_colorref);
        self.borders
            .set_exclusions(self.config.border_exclusions.clone());
        self.launcher.update_config(&self.config);
        self.folders.update_config(&self.config);
        self.settings.update(&self.config, self.game_mode);
        self.update_appbar();

        if self.game_mode {
            if self.config.game_mode_hide_bar {
                self.appbar.unregister();
                self.bar.hide();
            } else {
                self.bar.show();
            }
            if self.config.fps_hud_enabled {
                self.hud.show();
            } else {
                self.hud.hide();
            }
            self.tick_gaming();
        } else {
            self.tick_normal();
        }
    }

    fn toggle_widget(&mut self) {
        self.config.widget_visible = !self.config.widget_visible;
        if !self.game_mode {
            if self.config.widget_visible {
                self.widget.show();
            } else {
                self.widget.hide();
            }
        }
        self.sync_config_everywhere();
    }

    fn toggle_borders(&mut self) {
        self.config.borders_enabled = !self.config.borders_enabled;
        if !self.game_mode {
            self.borders.set_enabled(self.config.borders_enabled);
        }
        self.sync_config_everywhere();
    }

    fn set_game_mode(&mut self, enable: bool, is_auto: bool) {
        if self.game_mode == enable {
            return;
        }
        if !enable {
            self.game_mode = false;
            self.auto_game_triggered = false;
            self.hud.hide();
            unsafe {
                let _ = KillTimer(self.ctrl_hwnd, TIMER_GAME);
                let _ = SetTimer(self.ctrl_hwnd, TIMER_NORMAL, 1000, None);
            }
            self.power.exit_game_mode();
            self.bar.show();
            self.update_appbar();
            if self.config.widget_visible {
                self.widget.show();
            }
            self.borders.set_enabled(self.config.borders_enabled);
            self.settings.update(&self.config, false);
            self.tick_normal();
            self.toast.show_message(
                &self.config,
                if is_auto {
                    "Auto Game Mode OFF • Restored"
                } else {
                    "Game Mode OFF • Restored"
                },
            );
        } else {
            self.game_mode = true;
            self.launcher.hide();
            self.folders.hide();
            self.widget.hide();
            self.borders.set_enabled(false);
            let boosted = if self.config.game_mode_power_boost {
                self.power.enter_game_mode()
            } else {
                false
            };

            if self.config.game_mode_hide_bar {
                self.appbar.unregister();
                self.bar.hide();
            }

            unsafe {
                let _ = KillTimer(self.ctrl_hwnd, TIMER_NORMAL);
                let _ = SetTimer(self.ctrl_hwnd, TIMER_GAME, 500, None);
            }

            if self.config.fps_hud_enabled {
                self.hud.show();
            }
            self.settings.update(&self.config, true);
            self.tick_gaming();
            let msg = match (is_auto, boosted) {
                (true, true) => "Auto Game Mode ON • High Performance",
                (true, false) => "Auto Game Mode ON • HUD Active",
                (false, true) => "Game Mode ON • High Performance",
                (false, false) => "Game Mode ON • HUD Active",
            };
            self.toast.show_message(&self.config, msg);
        }
    }

    fn snap_zone_from_code(code: isize) -> SnapZone {
        match code {
            0 => SnapZone::LeftHalf,
            1 => SnapZone::RightHalf,
            2 => SnapZone::TopHalf,
            3 => SnapZone::BottomHalf,
            4 => SnapZone::TopLeft,
            5 => SnapZone::TopRight,
            6 => SnapZone::BottomLeft,
            7 => SnapZone::BottomRight,
            8 => SnapZone::CenterFocus,
            _ => SnapZone::Maximize,
        }
    }

    fn handle_command(&mut self, cmd: usize, lparam: isize) {
        match cmd {
            CMD_TOGGLE_LAUNCHER => self.launcher.toggle(&self.config),
            CMD_OPEN_CLIPBOARD => {
                if self.config.enable_clipboard_history {
                    self.clipboard.capture_current();
                    self.launcher
                        .show_clipboard(&self.config, self.clipboard.items());
                }
            }
            CMD_OPEN_SETTINGS => {
                self.settings.update(&self.config, self.game_mode);
                self.settings.toggle(&self.config);
            }
            CMD_TOGGLE_FOLDERS => {
                self.folders.toggle(&self.config);
            }
            CMD_TOGGLE_MUTE => {
                if let Some((pct, muted)) = toggle_master_mute() {
                    let msg = if muted {
                        "Audio Muted".to_string()
                    } else {
                        format!("Volume {}%", pct)
                    };
                    self.toast.show_message(&self.config, &msg);
                    self.tick_normal();
                }
            }
            CMD_ADJUST_VOLUME => {
                if let Some((pct, muted)) = adjust_master_volume(lparam as i32) {
                    let msg = if muted {
                        "Audio Muted".to_string()
                    } else {
                        format!("Volume {}%", pct)
                    };
                    self.toast.show_message(&self.config, &msg);
                    self.tick_normal();
                }
            }
            CMD_START_COLOR_PICKER => {
                if self.config.enable_color_picker {
                    self.picker.start(&self.config);
                }
            }
            CMD_COLOR_PICKED => {
                let r = ((lparam >> 16) & 0xFF) as u8;
                let g = ((lparam >> 8) & 0xFF) as u8;
                let b = (lparam & 0xFF) as u8;
                let hex = format_hex(r, g, b);
                self.toast
                    .show_message(&self.config, &format!("Copied {} to clipboard", hex));
            }
            CMD_TOGGLE_ALWAYS_ON_TOP => {
                if self.config.enable_always_on_top {
                    if let Some((hwnd, title, pinned)) = self.always_on_top.toggle_foreground() {
                        let pin_color = colorref(251, 191, 36);
                        self.borders.set_pinned_highlight(hwnd, pinned, pin_color);
                        let short: String = title.chars().take(24).collect();
                        let msg = if pinned {
                            format!("Pinned On Top: {}", short)
                        } else {
                            format!("Unpinned: {}", short)
                        };
                        self.toast.show_message(&self.config, &msg);
                    }
                }
            }
            CMD_SNAP_ZONE => {
                if self.config.enable_window_snap {
                    let zone = Self::snap_zone_from_code(lparam);
                    let bar_reserve = (self.config.bar_height + self.config.bar_margin + 4) as i32;
                    let (top_res, bot_res) = if self.config.position.is_top() {
                        (bar_reserve, 0)
                    } else {
                        (0, bar_reserve)
                    };
                    if snap_foreground_window(zone, self.config.snap_gap as i32, top_res, bot_res)
                        .is_some()
                    {
                        self.toast
                            .show_message(&self.config, &format!("Snapped • {}", zone.label()));
                    }
                }
            }
            CMD_TOAST_MESSAGE => {
                let msg = match lparam {
                    1 => "Copied calculation result",
                    2 => "Copied from clipboard history",
                    _ => "Done",
                };
                self.toast.show_message(&self.config, msg);
            }
            CMD_ACTIVATE_APP => {
                let target = HWND(lparam as *mut c_void);
                activate_or_toggle_window(target);
                self.tick_normal();
            }
            CMD_CYCLE_THEME => {
                self.config.theme = self.config.theme.next();
                self.sync_config_everywhere();
            }
            CMD_SET_THEME => {
                if let Some(&t) = ThemeKind::ALL.get(lparam.max(0) as usize) {
                    self.config.theme = t;
                    self.sync_config_everywhere();
                }
            }
            CMD_CYCLE_POSITION => {
                self.config.position = self.config.position.next();
                self.sync_config_everywhere();
            }
            CMD_SET_POSITION => {
                if let Some(&p) = BarPosition::ALL.get(lparam.max(0) as usize) {
                    self.config.position = p;
                    self.sync_config_everywhere();
                }
            }
            CMD_CYCLE_MONITOR => {
                let count = enumerate_monitors().len().max(1);
                self.config.target_monitor = (self.config.target_monitor + 1) % count;
                self.sync_config_everywhere();
            }
            CMD_SET_ACCENT => {
                if let Some(&(_, hex)) = ACCENT_SWATCHES.get(lparam.max(0) as usize) {
                    self.config.custom_accent = if hex.is_empty() {
                        None
                    } else {
                        Some(hex.to_string())
                    };
                    self.sync_config_everywhere();
                }
            }
            CMD_TOGGLE_DYNAMIC_BAR => {
                self.config.dynamic_bar_mode = !self.config.dynamic_bar_mode;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ACRYLIC => {
                self.config.use_acrylic = !self.config.use_acrylic;
                self.sync_config_everywhere();
            }
            CMD_STEP_RADIUS => {
                self.config.corner_radius =
                    (self.config.corner_radius + lparam as f32).clamp(0.0, 24.0);
                self.sync_config_everywhere();
            }
            CMD_STEP_OPACITY => {
                let next = self.config.bg_opacity + (lparam as f32) / 100.0;
                self.config.bg_opacity = (next * 20.0).round() / 20.0;
                self.sync_config_everywhere();
            }
            CMD_STEP_HEIGHT => {
                self.config.bar_height =
                    (self.config.bar_height as isize + lparam).clamp(32, 56) as u32;
                self.sync_config_everywhere();
            }
            CMD_STEP_MARGIN => {
                self.config.bar_margin =
                    (self.config.bar_margin as isize + lparam).clamp(0, 24) as u32;
                self.sync_config_everywhere();
            }
            CMD_STEP_SNAP_GAP => {
                self.config.snap_gap =
                    (self.config.snap_gap as isize + lparam).clamp(0, 32) as u32;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HIDE_TASKBAR => {
                self.config.hide_windows_taskbar = !self.config.hide_windows_taskbar;
                self.taskbar.set_hidden(self.config.hide_windows_taskbar);
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_APPS => {
                self.config.show_apps = !self.config.show_apps;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_FOLDERS => {
                self.config.show_folders = !self.config.show_folders;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_FOLDER_SORT => {
                self.config.folder_sort_by_date = !self.config.folder_sort_by_date;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_RUN_AT_STARTUP => {
                let desired = !self.config.run_at_startup;
                if set_run_at_startup(desired) {
                    self.config.run_at_startup = desired;
                }
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_CLOCK_24H => {
                self.config.clock_24h = !self.config.clock_24h;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_CLOCK_SECONDS => {
                self.config.show_clock_seconds = !self.config.show_clock_seconds;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_DATE => {
                self.config.show_date = !self.config.show_date;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_CPU => {
                self.config.show_cpu = !self.config.show_cpu;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_RAM => {
                self.config.show_ram = !self.config.show_ram;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_BATTERY => {
                self.config.show_battery = !self.config.show_battery;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_DISK => {
                self.config.show_disk = !self.config.show_disk;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_GREETING => {
                self.config.show_greeting = !self.config.show_greeting;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ICON_ONLY_APPS => {
                self.config.icon_only_apps = !self.config.icon_only_apps;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_RESERVE_SPACE => {
                self.config.reserve_bar_space = !self.config.reserve_bar_space;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_AUTO_HIDE => {
                self.config.auto_hide_bar = !self.config.auto_hide_bar;
                if !self.config.auto_hide_bar && !self.game_mode {
                    self.bar.show();
                }
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_NETWORK => {
                self.config.show_network = !self.config.show_network;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_VOLUME => {
                self.config.show_volume = !self.config.show_volume;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_SHOW_ACTIVE_TITLE => {
                self.config.show_active_title = !self.config.show_active_title;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_WIDGET => self.toggle_widget(),
            CMD_TOGGLE_WIDGET_NET => {
                self.config.widget_show_net = !self.config.widget_show_net;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_BORDERS => self.toggle_borders(),
            CMD_TOGGLE_GAME_MODE => {
                self.auto_game_triggered = false;
                self.set_game_mode(!self.game_mode, false);
            }
            CMD_TOGGLE_AUTO_GAME => {
                self.config.auto_game_mode = !self.config.auto_game_mode;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ENABLE_CLIPBOARD => {
                self.config.enable_clipboard_history = !self.config.enable_clipboard_history;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ENABLE_PICKER => {
                self.config.enable_color_picker = !self.config.enable_color_picker;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ENABLE_TOP => {
                self.config.enable_always_on_top = !self.config.enable_always_on_top;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_ENABLE_SNAP => {
                self.config.enable_window_snap = !self.config.enable_window_snap;
                self.sync_config_everywhere();
            }
            CMD_SET_HUD_CORNER => {
                if let Some(&c) = HudCorner::ALL.get(lparam.max(0) as usize) {
                    self.config.hud_corner = c;
                    self.hud.reposition(c);
                    self.sync_config_everywhere();
                }
            }
            CMD_TOGGLE_GAME_HIDE_BAR => {
                self.config.game_mode_hide_bar = !self.config.game_mode_hide_bar;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_GAME_POWER_BOOST => {
                self.config.game_mode_power_boost = !self.config.game_mode_power_boost;
                if self.game_mode {
                    if self.config.game_mode_power_boost {
                        let _ = self.power.enter_game_mode();
                    } else {
                        self.power.exit_game_mode();
                    }
                }
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HUD_ENABLED => {
                self.config.fps_hud_enabled = !self.config.fps_hud_enabled;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HUD_FPS => {
                self.config.hud_show_fps = !self.config.hud_show_fps;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HUD_GPU => {
                self.config.hud_show_gpu = !self.config.hud_show_gpu;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HUD_CPU => {
                self.config.hud_show_cpu = !self.config.hud_show_cpu;
                self.sync_config_everywhere();
            }
            CMD_TOGGLE_HUD_RAM => {
                self.config.hud_show_ram = !self.config.hud_show_ram;
                self.sync_config_everywhere();
            }
            CMD_EXPORT_PRESET => {
                let json = self.config.export_preset_json();
                if ClipboardHistory::copy_text(&json) {
                    self.toast
                        .show_message(&self.config, "Preset JSON copied to clipboard!");
                }
            }
            CMD_IMPORT_PRESET => {
                self.clipboard.capture_current();
                if let Some(latest) = self.clipboard.items().first().cloned() {
                    match self.config.import_preset_json(&latest) {
                        Ok(()) => {
                            self.taskbar.set_hidden(self.config.hide_windows_taskbar);
                            self.borders.set_enabled(self.config.borders_enabled);
                            if !self.game_mode {
                                if self.config.widget_visible {
                                    self.widget.show();
                                } else {
                                    self.widget.hide();
                                }
                            }
                            self.sync_config_everywhere();
                            self.toast
                                .show_message(&self.config, "Preset imported & applied!");
                        }
                        Err(_) => {
                            self.toast
                                .show_message(&self.config, "Clipboard does not contain valid preset JSON");
                        }
                    }
                } else {
                    self.toast
                        .show_message(&self.config, "Clipboard is empty");
                }
            }
            CMD_RESET_DEFAULTS => {
                self.config.reset_defaults();
                self.taskbar.set_hidden(self.config.hide_windows_taskbar);
                self.borders.set_enabled(self.config.borders_enabled);
                if !self.game_mode {
                    self.widget.show();
                }
                self.sync_config_everywhere();
                self.toast
                    .show_message(&self.config, "Reset all settings to defaults");
            }
            CMD_QUIT => unsafe {
                let _ = DestroyWindow(self.ctrl_hwnd);
            },
            _ => {}
        }
    }

    fn cleanup(&mut self) {
        self.appbar.unregister();
        self.picker.cancel();
        self.always_on_top.restore_all();
        self.taskbar.restore();
        self.borders.restore_all();
        self.power.exit_game_mode();
        self.tray.remove();
        self.picker.destroy();
        self.toast.destroy();
        self.folders.destroy();
        self.settings.destroy();
        self.launcher.destroy();
        self.hud.destroy();
        self.widget.destroy();
        self.bar.destroy();
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND && !hwnd.0.is_null() {
        let ctrl_raw = CONTROLLER_HWND.load(Ordering::Relaxed);
        if ctrl_raw != 0 {
            let ctrl = HWND(ctrl_raw as *mut c_void);
            let _ = PostMessageW(ctrl, WM_APP_FOREGROUND, WPARAM(0), LPARAM(hwnd.0 as isize));
        }
    }
}

unsafe extern "system" fn controller_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ipc_msg = WM_OPEN_SETTINGS_IPC.load(Ordering::Relaxed);
    if ipc_msg != 0 && msg == ipc_msg {
        APP_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.settings.update(&app.config, app.game_mode);
                    app.settings.show(&app.config);
                }
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_CLIPBOARDUPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.config.enable_clipboard_history {
                            app.clipboard.capture_current();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            let action = match id {
                HOTKEY_LAUNCHER => Some((CMD_TOGGLE_LAUNCHER, 0)),
                HOTKEY_GAME_MODE => Some((CMD_TOGGLE_GAME_MODE, 0)),
                HOTKEY_COLOR_PICKER => Some((CMD_START_COLOR_PICKER, 0)),
                HOTKEY_ALWAYS_ON_TOP => Some((CMD_TOGGLE_ALWAYS_ON_TOP, 0)),
                HOTKEY_CLIPBOARD => Some((CMD_OPEN_CLIPBOARD, 0)),
                HOTKEY_SNAP_LEFT => Some((CMD_SNAP_ZONE, 0)),
                HOTKEY_SNAP_RIGHT => Some((CMD_SNAP_ZONE, 1)),
                HOTKEY_SNAP_UP => Some((CMD_SNAP_ZONE, 9)),
                HOTKEY_SNAP_DOWN => Some((CMD_SNAP_ZONE, 3)),
                HOTKEY_SNAP_CENTER => Some((CMD_SNAP_ZONE, 8)),
                _ => None,
            };
            if let Some((cmd, lp)) = action {
                APP_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.handle_command(cmd, lp);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        match wparam.0 {
                            TIMER_NORMAL => app.tick_normal(),
                            TIMER_GAME => app.tick_gaming(),
                            TIMER_AUTO_GAME => app.tick_auto_game_check(),
                            TIMER_AUTO_HIDE => app.tick_auto_hide(),
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_CMD => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.handle_command(wparam.0, lparam.0);
                    }
                }
            });
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = (wparam.0 & 0xFFFF) as usize;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.handle_command(cmd_id, 0);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP {
                APP_STATE.with(|cell| {
                    if let Ok(guard) = cell.try_borrow() {
                        if let Some(app) = guard.as_ref() {
                            app.tray.show_context_menu(&app.config, app.game_mode);
                        }
                    }
                });
            } else if event == WM_LBUTTONUP {
                APP_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.settings.update(&app.config, app.game_mode);
                            app.settings.toggle(&app.config);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_FOREGROUND => {
            let fg = HWND(lparam.0 as *mut c_void);
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.borders.on_foreground_changed(fg);
                        if !app.game_mode {
                            app.tick_normal();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            APP_STATE.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        app.bar.reposition(&app.config);
                        app.widget.reposition(&app.config);
                        app.hud.reposition(app.config.hud_corner);
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_parsed_hotkey(hwnd: HWND, id: i32, spec: &str) {
    if let Some((mods, vk)) = parse_hotkey(spec) {
        unsafe {
            let _ = RegisterHotKey(hwnd, id, HOT_KEY_MODIFIERS(mods), vk);
        }
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let open_settings_arg = std::env::args().any(|a| a == "--open-settings");
        let ipc_msg = RegisterWindowMessageW(w!("RustbarOpenSettingsMsg"));
        WM_OPEN_SETTINGS_IPC.store(ipc_msg, Ordering::Relaxed);

        let mutex = CreateMutexW(None, true, w!("Local\\RustbarSingleInstanceMutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if open_settings_arg && ipc_msg != 0 {
                if let Ok(existing) =
                    FindWindowW(w!("RustbarControllerClass"), w!("rustbar-controller"))
                {
                    if !existing.0.is_null() {
                        let _ = PostMessageW(existing, ipc_msg, WPARAM(0), LPARAM(0));
                    }
                }
            }
            if let Ok(h) = mutex {
                let _ = CloseHandle(h);
            }
            return;
        }

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let Ok(hinstance) = GetModuleHandleW(None) else {
            CoUninitialize();
            return;
        };

        let class_name = w!("RustbarControllerClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(controller_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let Ok(ctrl_hwnd) = CreateWindowExW(
            Default::default(),
            class_name,
            w!("rustbar-controller"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            HMENU::default(),
            hinstance,
            None,
        ) else {
            CoUninitialize();
            return;
        };

        CONTROLLER_HWND.store(ctrl_hwnd.0 as isize, Ordering::Relaxed);
        let own_pid = GetCurrentProcessId();

        let config = AppConfig::load();
        let Ok(factories) = create_factory() else {
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };

        let theme_colors = theme_for_config(&config);
        let mut borders = BorderManager::new(
            theme_colors.dwm_border_colorref,
            theme_colors.dwm_inactive_colorref,
        );
        borders.set_exclusions(config.border_exclusions.clone());
        borders.set_enabled(config.borders_enabled);
        if config.borders_enabled {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                borders.on_foreground_changed(fg);
            }
        }

        let mut taskbar = TaskbarController::new();
        if config.hide_windows_taskbar {
            taskbar.set_hidden(true);
        }

        let telemetry = TelemetryCollector::new();
        let power = PowerManager::new();
        let mut clipboard = ClipboardHistory::new();
        if config.enable_clipboard_history {
            clipboard.capture_current();
        }
        let always_on_top = AlwaysOnTopManager::new();

        let Ok(bar) = StatusBar::create(ctrl_hwnd, factories.clone(), &config) else {
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(widget) = DesktopWidget::create(factories.clone(), &config, config.widget_visible)
        else {
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(hud) = GamingHud::create(factories.clone(), &config) else {
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(launcher) = LauncherWindow::create(ctrl_hwnd, factories.clone(), &config) else {
            hud.destroy();
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(settings) = SettingsWindow::create(ctrl_hwnd, factories.clone(), &config) else {
            launcher.destroy();
            hud.destroy();
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(folders) = FolderFlyout::create(ctrl_hwnd, factories.clone(), &config) else {
            settings.destroy();
            launcher.destroy();
            hud.destroy();
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(toast) = ToastOverlay::create(factories.clone(), &config) else {
            folders.destroy();
            settings.destroy();
            launcher.destroy();
            hud.destroy();
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };
        let Ok(picker) = ColorPickerOverlay::create(ctrl_hwnd, factories, &config) else {
            toast.destroy();
            folders.destroy();
            settings.destroy();
            launcher.destroy();
            hud.destroy();
            widget.destroy();
            bar.destroy();
            taskbar.restore();
            let _ = DestroyWindow(ctrl_hwnd);
            CoUninitialize();
            return;
        };

        let tray = TrayIcon::new(ctrl_hwnd);

        // Register configurable hotkeys + non-clashing Window Snap hotkeys
        register_parsed_hotkey(ctrl_hwnd, HOTKEY_LAUNCHER, &config.hotkey_launcher);
        register_parsed_hotkey(ctrl_hwnd, HOTKEY_GAME_MODE, &config.hotkey_game_mode);
        register_parsed_hotkey(ctrl_hwnd, HOTKEY_COLOR_PICKER, &config.hotkey_color_picker);
        register_parsed_hotkey(ctrl_hwnd, HOTKEY_ALWAYS_ON_TOP, &config.hotkey_always_on_top);
        register_parsed_hotkey(ctrl_hwnd, HOTKEY_CLIPBOARD, &config.hotkey_clipboard);

        let snap_mods = MOD_ALT | MOD_WIN | MOD_NOREPEAT;
        let _ = RegisterHotKey(ctrl_hwnd, HOTKEY_SNAP_LEFT, snap_mods, VK_LEFT.0 as u32);
        let _ = RegisterHotKey(ctrl_hwnd, HOTKEY_SNAP_RIGHT, snap_mods, VK_RIGHT.0 as u32);
        let _ = RegisterHotKey(ctrl_hwnd, HOTKEY_SNAP_UP, snap_mods, VK_UP.0 as u32);
        let _ = RegisterHotKey(ctrl_hwnd, HOTKEY_SNAP_DOWN, snap_mods, VK_DOWN.0 as u32);
        let _ = RegisterHotKey(ctrl_hwnd, HOTKEY_SNAP_CENTER, snap_mods, b'C' as u32);

        let _ = AddClipboardFormatListener(ctrl_hwnd);

        APP_STATE.with(|cell| {
            let mut app = AppState {
                ctrl_hwnd,
                own_pid,
                config,
                game_mode: false,
                auto_game_triggered: false,
                telemetry,
                power,
                borders,
                taskbar,
                appbar: AppBarController::new(),
                clipboard,
                always_on_top,
                bar,
                widget,
                hud,
                launcher,
                settings,
                folders,
                toast,
                picker,
                tray,
            };
            app.update_appbar();
            app.tick_normal();
            if open_settings_arg {
                app.settings.update(&app.config, app.game_mode);
                app.settings.show(&app.config);
            }
            *cell.borrow_mut() = Some(app);
        });

        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let _ = SetTimer(ctrl_hwnd, TIMER_NORMAL, 1000, None);
        let _ = SetTimer(ctrl_hwnd, TIMER_AUTO_GAME, 1500, None);
        let _ = SetTimer(ctrl_hwnd, TIMER_AUTO_HIDE, 150, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(ctrl_hwnd, TIMER_NORMAL);
        let _ = KillTimer(ctrl_hwnd, TIMER_GAME);
        let _ = KillTimer(ctrl_hwnd, TIMER_AUTO_GAME);
        let _ = KillTimer(ctrl_hwnd, TIMER_AUTO_HIDE);
        let _ = RemoveClipboardFormatListener(ctrl_hwnd);
        if !hook.is_invalid() {
            let _ = UnhookWinEvent(hook);
        }
        for id in HOTKEY_LAUNCHER..=HOTKEY_SNAP_CENTER {
            let _ = UnregisterHotKey(ctrl_hwnd, id);
        }

        CONTROLLER_HWND.store(0, Ordering::Relaxed);
        APP_STATE.with(|cell| {
            if let Some(mut app) = cell.borrow_mut().take() {
                app.cleanup();
            }
        });

        CoUninitialize();
        if let Ok(h) = mutex {
            let _ = CloseHandle(h);
        }
    }
}
