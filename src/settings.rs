use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, PostMessageW,
    RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HMENU, HTCAPTION, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SW_HIDE, SW_SHOW,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCLBUTTONDOWN, WM_PAINT, WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::bar::{
    CMD_CYCLE_MONITOR, CMD_EXPORT_PRESET, CMD_IMPORT_PRESET, CMD_OPEN_CLIPBOARD, CMD_RESET_DEFAULTS,
    CMD_SET_ACCENT, CMD_SET_HUD_CORNER, CMD_SET_POSITION, CMD_SET_THEME, CMD_SNAP_ZONE,
    CMD_START_COLOR_PICKER, CMD_STEP_HEIGHT, CMD_STEP_MARGIN, CMD_STEP_OPACITY, CMD_STEP_RADIUS,
    CMD_STEP_SNAP_GAP, CMD_TOGGLE_ACRYLIC, CMD_TOGGLE_AUTO_GAME, CMD_TOGGLE_BORDERS,
    CMD_TOGGLE_CLOCK_24H, CMD_TOGGLE_CLOCK_SECONDS, CMD_TOGGLE_DYNAMIC_BAR,
    CMD_TOGGLE_ENABLE_CLIPBOARD, CMD_TOGGLE_ENABLE_PICKER, CMD_TOGGLE_ENABLE_SNAP,
    CMD_TOGGLE_ENABLE_TOP, CMD_TOGGLE_FOLDER_SORT, CMD_TOGGLE_GAME_HIDE_BAR, CMD_TOGGLE_GAME_MODE,
    CMD_TOGGLE_GAME_POWER_BOOST, CMD_TOGGLE_HIDE_TASKBAR, CMD_TOGGLE_HUD_CPU,
    CMD_TOGGLE_HUD_ENABLED, CMD_TOGGLE_HUD_FPS, CMD_TOGGLE_HUD_GPU, CMD_TOGGLE_HUD_RAM,
    CMD_TOGGLE_RUN_AT_STARTUP, CMD_TOGGLE_SHOW_ACTIVE_TITLE, CMD_TOGGLE_SHOW_APPS,
    CMD_TOGGLE_SHOW_BATTERY, CMD_TOGGLE_SHOW_CPU, CMD_TOGGLE_SHOW_DATE, CMD_TOGGLE_SHOW_DISK,
    CMD_TOGGLE_SHOW_FOLDERS, CMD_TOGGLE_SHOW_GREETING, CMD_TOGGLE_SHOW_NETWORK,
    CMD_TOGGLE_SHOW_RAM, CMD_TOGGLE_SHOW_VOLUME, CMD_TOGGLE_WIDGET, CMD_TOGGLE_WIDGET_NET,
    CMD_TOGGLE_ICON_ONLY_APPS, CMD_TOGGLE_RESERVE_SPACE, CMD_TOGGLE_AUTO_HIDE, WM_APP_CMD,
};
use crate::config::{AppConfig, BarPosition, HudCorner, ThemeKind};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::telemetry::enumerate_monitors;
use crate::theme::{parse_hex_color, rgba, theme_for, theme_for_config, ACCENT_SWATCHES};

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance,
    BarTaskbar,
    ModulesWidget,
    PowerTools,
    GameMode,
    PresetsHotkeys,
}

#[derive(Clone, Copy)]
enum HitAction {
    Close,
    SelectTab(SettingsTab),
    Command(usize, isize),
}

struct SettingsInner {
    controller_hwnd: HWND,
    surface: Option<D2dSurface>,
    config: AppConfig,
    game_mode: bool,
    tab: SettingsTab,
    hits: Vec<(HitRect, HitAction)>,
    hovered_id: Option<u32>,
    tracking_mouse: bool,
    visible: bool,
    header_height: f32,
}

thread_local! {
    static SETTINGS_STATE: RefCell<Option<SettingsInner>> = const { RefCell::new(None) };
}

pub struct SettingsWindow {
    hwnd: HWND,
}

impl SettingsWindow {
    pub fn create(
        controller_hwnd: HWND,
        factories: D2dFactories,
        config: &AppConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarSettingsClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_settings_rect(config, 1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("rustbar Settings"),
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
            let (rx, ry, rw, rh) = compute_settings_rect(config, s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, Default::default());

            let colors = theme_for_config(config);
            apply_window_style(hwnd, true, colors.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            SETTINGS_STATE.with(|cell| {
                *cell.borrow_mut() = Some(SettingsInner {
                    controller_hwnd,
                    surface,
                    config: config.clone(),
                    game_mode: false,
                    tab: SettingsTab::Appearance,
                    hits: Vec::with_capacity(64),
                    hovered_id: None,
                    tracking_mouse: false,
                    visible: false,
                    header_height: 46.0 * s,
                });
            });

            Ok(Self { hwnd })
        }
    }

    pub fn update(&self, config: &AppConfig, game_mode: bool) {
        let mut need_style = false;
        let mut is_vis = false;
        SETTINGS_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if inner.config.theme != config.theme
                        || inner.config.use_acrylic != config.use_acrylic
                    {
                        need_style = true;
                    }
                    inner.config = config.clone();
                    inner.game_mode = game_mode;
                    is_vis = inner.visible;
                }
            }
        });

        if need_style {
            let colors = theme_for_config(config);
            apply_window_style(self.hwnd, true, colors.use_acrylic);
        }
        if is_vis {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn toggle(&self, config: &AppConfig) {
        let vis = SETTINGS_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|i| i.visible))
                .unwrap_or(false)
        });
        if vis {
            self.hide();
        } else {
            self.show(config);
        }
    }

    pub fn show(&self, config: &AppConfig) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_settings_rect(config, s);
        SETTINGS_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.visible = true;
                    inner.hovered_id = None;
                }
            }
        });
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, Default::default());
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&self) {
        SETTINGS_STATE.with(|cell| {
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
        SETTINGS_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn compute_settings_rect(config: &AppConfig, scale: f32) -> (i32, i32, i32, i32) {
    let monitors = enumerate_monitors();
    let mon = monitors
        .get(config.target_monitor)
        .or_else(|| monitors.first())
        .cloned();
    let (wl, wt, wr, wb) = match mon {
        Some(m) => (m.work_left, m.work_top, m.work_right, m.work_bottom),
        None => (0, 0, 1920, 1040),
    };

    let w = (640.0 * scale).round() as i32;
    let h = (568.0 * scale).round() as i32;
    let x = wl + ((wr - wl) - w) / 2;
    let y = wt + ((wb - wt) - h) / 2;
    (x, y, w, h)
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    surface: &D2dSurface,
    hits: &mut Vec<(HitRect, HitAction)>,
    next_id: &mut u32,
    hovered_id: Option<u32>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    label: &str,
    sublabel: Option<&str>,
    on: bool,
    cmd: usize,
    theme: &crate::theme::ThemeColors,
) {
    let row_r = (theme.corner_radius * 0.55 * s).clamp(6.0, 12.0);
    surface.fill_rounded_rect(x, y, w, h, row_r, theme.surface);
    surface.stroke_rounded_rect(x, y, w, h, row_r, 1.0, theme.border);

    let tw = 40.0 * s;
    let th = 21.0 * s;
    let tx = x + w - tw - 10.0 * s;
    let ty = y + (h - th) * 0.5;

    let id = *next_id;
    *next_id += 1;
    hits.push((HitRect::new(id, x, y, w, h), HitAction::Command(cmd, 0)));
    let hovered = hovered_id == Some(id);

    let text_w = (tx - (x + 12.0 * s) - 8.0 * s).max(20.0);
    if let Some(sub) = sublabel {
        surface.draw_text(
            label,
            x + 12.0 * s,
            y + 2.0 * s,
            text_w,
            h * 0.52,
            theme.font_family,
            12.0 * s,
            true,
            theme.text,
            TextAlign::Left,
        );
        surface.draw_text(
            sub,
            x + 12.0 * s,
            y + h * 0.50,
            text_w,
            h * 0.44,
            theme.font_family,
            10.0 * s,
            false,
            theme.text_muted,
            TextAlign::Left,
        );
    } else {
        surface.draw_text(
            label,
            x + 12.0 * s,
            y,
            text_w,
            h,
            theme.font_family,
            12.0 * s,
            false,
            theme.text,
            TextAlign::Left,
        );
    }

    surface.draw_toggle(tx, ty, tw, th, on, hovered, theme);
}

#[allow(clippy::too_many_arguments)]
fn draw_stepper_row(
    surface: &D2dSurface,
    hits: &mut Vec<(HitRect, HitAction)>,
    next_id: &mut u32,
    hovered_id: Option<u32>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    label: &str,
    value_text: &str,
    cmd: usize,
    step_down: isize,
    step_up: isize,
    theme: &crate::theme::ThemeColors,
) {
    let row_r = (theme.corner_radius * 0.55 * s).clamp(6.0, 12.0);
    surface.fill_rounded_rect(x, y, w, h, row_r, theme.surface);
    surface.stroke_rounded_rect(x, y, w, h, row_r, 1.0, theme.border);

    let btn_w = 28.0 * s;
    let btn_h = (h - 10.0 * s).max(20.0 * s);
    let btn_y = y + (h - btn_h) * 0.5;
    let val_w = 54.0 * s;

    let plus_x = x + w - btn_w - 10.0 * s;
    let val_x = plus_x - val_w - 4.0 * s;
    let minus_x = val_x - btn_w - 4.0 * s;

    surface.draw_text(
        label,
        x + 12.0 * s,
        y,
        (minus_x - x - 18.0 * s).max(20.0),
        h,
        theme.font_family,
        12.0 * s,
        false,
        theme.text,
        TextAlign::Left,
    );

    let minus_id = *next_id;
    *next_id += 1;
    hits.push((
        HitRect::new(minus_id, minus_x, btn_y, btn_w, btn_h),
        HitAction::Command(cmd, step_down),
    ));
    surface.draw_pill_button(
        minus_x,
        btn_y,
        btn_w,
        btn_h,
        "−",
        false,
        hovered_id == Some(minus_id),
        theme,
        13.0 * s,
    );

    surface.draw_text(
        value_text,
        val_x,
        y,
        val_w,
        h,
        theme.font_family,
        12.0 * s,
        true,
        theme.accent,
        TextAlign::Center,
    );

    let plus_id = *next_id;
    *next_id += 1;
    hits.push((
        HitRect::new(plus_id, plus_x, btn_y, btn_w, btn_h),
        HitAction::Command(cmd, step_up),
    ));
    surface.draw_pill_button(
        plus_x,
        btn_y,
        btn_w,
        btn_h,
        "+",
        false,
        hovered_id == Some(plus_id),
        theme,
        13.0 * s,
    );
}

fn paint_settings(inner: &mut SettingsInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config(&inner.config);
    let radius = (theme.corner_radius * s).clamp(8.0, 20.0);

    inner.hits.clear();
    inner.header_height = 46.0 * s;
    let hovered_id = inner.hovered_id;
    let mut next_id: u32 = 1;
    let mut local_hits: Vec<(HitRect, HitAction)> = Vec::with_capacity(64);

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.2 * s, theme.border);

    let pad = 18.0 * s;
    let content_w = (w - pad * 2.0).max(40.0);

    // --- HEADER ---
    surface.fill_rounded_rect(pad, 15.0 * s, 6.0 * s, 18.0 * s, 3.0 * s, theme.accent);
    surface.draw_text(
        "rustbar v3.2 Settings",
        pad + 14.0 * s,
        8.0 * s,
        260.0 * s,
        30.0 * s,
        theme.font_family,
        15.5 * s,
        true,
        theme.text,
        TextAlign::Left,
    );
    surface.draw_text(
        "Live preview • Auto-saved",
        w - pad - 210.0 * s,
        8.0 * s,
        168.0 * s,
        30.0 * s,
        theme.font_family,
        11.0 * s,
        false,
        theme.text_muted,
        TextAlign::Right,
    );

    let close_sz = 28.0 * s;
    let close_x = w - pad - close_sz;
    let close_y = 9.0 * s;
    let close_id = next_id;
    next_id += 1;
    let close_hover = hovered_id == Some(close_id);
    surface.fill_rounded_rect(
        close_x,
        close_y,
        close_sz,
        close_sz,
        close_sz * 0.5,
        if close_hover { theme.danger } else { theme.surface },
    );
    surface.draw_text(
        "×",
        close_x,
        close_y - 1.0 * s,
        close_sz,
        close_sz,
        theme.font_family,
        16.0 * s,
        true,
        if close_hover { theme.bg } else { theme.text },
        TextAlign::Center,
    );
    local_hits.push((
        HitRect::new(close_id, close_x, close_y, close_sz, close_sz),
        HitAction::Close,
    ));

    // --- 6 TABS ---
    let tab_y = 48.0 * s;
    let tab_h = 32.0 * s;
    let tab_gap = 5.0 * s;
    let tabs = [
        (SettingsTab::Appearance, "Appearance"),
        (SettingsTab::BarTaskbar, "Bar & Taskbar"),
        (SettingsTab::ModulesWidget, "Modules"),
        (SettingsTab::PowerTools, "Power Tools"),
        (SettingsTab::GameMode, "Game Mode"),
        (SettingsTab::PresetsHotkeys, "Presets"),
    ];
    let tab_w = (content_w - tab_gap * 5.0) / 6.0;
    for (i, (tab_kind, label)) in tabs.iter().enumerate() {
        let tx = pad + (i as f32) * (tab_w + tab_gap);
        let tid = next_id;
        next_id += 1;
        local_hits.push((
            HitRect::new(tid, tx, tab_y, tab_w, tab_h),
            HitAction::SelectTab(*tab_kind),
        ));
        surface.draw_pill_button(
            tx,
            tab_y,
            tab_w,
            tab_h,
            label,
            inner.tab == *tab_kind,
            hovered_id == Some(tid),
            &theme,
            11.0 * s,
        );
    }

    surface.draw_line(
        pad,
        tab_y + tab_h + 9.0 * s,
        w - pad,
        tab_y + tab_h + 9.0 * s,
        1.0,
        theme.border,
    );

    let mut y = tab_y + tab_h + 18.0 * s;
    let row_h = 38.0 * s;
    let row_gap = 7.0 * s;

    match inner.tab {
        SettingsTab::Appearance => {
            surface.draw_section_header("6 Signature Themes", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            // 3x2 grid for 6 themes
            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 2.0) / 3.0;
            let btn_h = 32.0 * s;
            for (idx, kind) in ThemeKind::ALL.iter().enumerate() {
                let col = idx % 3;
                let row = idx / 3;
                let bx = pad + (col as f32) * (btn_w + btn_gap);
                let by = y + (row as f32) * (btn_h + 6.0 * s);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, by, btn_w, btn_h),
                    HitAction::Command(CMD_SET_THEME, idx as isize),
                ));
                surface.draw_pill_button(
                    bx,
                    by,
                    btn_w,
                    btn_h,
                    kind.label(),
                    inner.config.theme == *kind,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h * 2.0 + 20.0 * s;

            let active_swatch_name = match inner.config.custom_accent.as_deref() {
                None | Some("") => "Theme Default",
                Some(hex) => ACCENT_SWATCHES
                    .iter()
                    .find(|(_, h)| h.eq_ignore_ascii_case(hex))
                    .map(|(n, _)| *n)
                    .unwrap_or(hex),
            };
            surface.draw_section_header(
                &format!("Accent Color — {}", active_swatch_name),
                pad,
                y,
                content_w,
                20.0 * s,
                &theme,
                11.5 * s,
            );
            y += 26.0 * s;

            let sw_size = 30.0 * s;
            let sw_gap = ((content_w - sw_size * (ACCENT_SWATCHES.len() as f32))
                / ((ACCENT_SWATCHES.len().saturating_sub(1)) as f32))
                .clamp(8.0 * s, 28.0 * s);
            let base_theme = theme_for(inner.config.theme);
            for (idx, (_name, hex)) in ACCENT_SWATCHES.iter().enumerate() {
                let sx = pad + (idx as f32) * (sw_size + sw_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, sx, y, sw_size, sw_size),
                    HitAction::Command(CMD_SET_ACCENT, idx as isize),
                ));
                let swatch_color = if hex.is_empty() {
                    base_theme.accent
                } else if let Some((r, g, b)) = parse_hex_color(hex) {
                    rgba(r, g, b, 1.0)
                } else {
                    base_theme.accent
                };
                let selected = if hex.is_empty() {
                    inner.config.custom_accent.is_none()
                } else {
                    inner
                        .config
                        .custom_accent
                        .as_deref()
                        .map(|c| c.eq_ignore_ascii_case(hex))
                        .unwrap_or(false)
                };
                surface.draw_color_swatch(
                    sx,
                    y,
                    sw_size,
                    swatch_color,
                    selected,
                    hovered_id == Some(id),
                    &theme,
                );
            }
            y += sw_size + 16.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                44.0 * s,
                s,
                "Dynamic Bar Mode (TranslucentTB-Style)",
                Some("Clear glass on empty desktop, high-contrast when a window is maximized"),
                inner.config.dynamic_bar_mode,
                CMD_TOGGLE_DYNAMIC_BAR,
                &theme,
            );
            y += 44.0 * s + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Acrylic Glass Backdrop",
                None,
                inner.config.use_acrylic,
                CMD_TOGGLE_ACRYLIC,
                &theme,
            );
            y += row_h + row_gap;

            let half_w = (content_w - 8.0 * s) * 0.5;
            draw_stepper_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                row_h,
                s,
                "Corner Radius",
                &format!("{:.0} px", inner.config.corner_radius),
                CMD_STEP_RADIUS,
                -2,
                2,
                &theme,
            );
            draw_stepper_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                row_h,
                s,
                "Opacity",
                &format!("{:.0}%", inner.config.bg_opacity * 100.0),
                CMD_STEP_OPACITY,
                -5,
                5,
                &theme,
            );
        }

        SettingsTab::BarTaskbar => {
            surface.draw_section_header("6 Bar Layouts & Target Display", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 24.0 * s;

            // 3x2 grid for 6 layouts (Top Islands, Bottom Islands, Top Pill, Top Slim, Bottom Dock, Bottom Taskbar)
            let btn_gap = 7.0 * s;
            let btn_w = (content_w - btn_gap * 2.0) / 3.0;
            let btn_h = 30.0 * s;
            for (idx, pos) in BarPosition::ALL.iter().enumerate() {
                let col = idx % 3;
                let row = idx / 3;
                let bx = pad + (col as f32) * (btn_w + btn_gap);
                let by = y + (row as f32) * (btn_h + 6.0 * s);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, by, btn_w, btn_h),
                    HitAction::Command(CMD_SET_POSITION, idx as isize),
                ));
                surface.draw_pill_button(
                    bx,
                    by,
                    btn_w,
                    btn_h,
                    pos.label(),
                    inner.config.position == *pos,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h * 2.0 + 14.0 * s;

            // Monitor Picker row
            let monitors = enumerate_monitors();
            let mon_count = monitors.len().max(1);
            let mon_idx = inner.config.target_monitor.min(mon_count - 1);
            let mon_label = if mon_idx == 0 {
                format!("Target Display: Primary ({} detected) — Click to switch", mon_count)
            } else {
                format!("Target Display: Monitor {} ({} detected) — Click to switch", mon_idx + 1, mon_count)
            };
            let mon_id = next_id;
            next_id += 1;
            local_hits.push((
                HitRect::new(mon_id, pad, y, content_w, 30.0 * s),
                HitAction::Command(CMD_CYCLE_MONITOR, 0),
            ));
            surface.draw_pill_button(
                pad,
                y,
                content_w,
                30.0 * s,
                &mon_label,
                false,
                hovered_id == Some(mon_id),
                &theme,
                11.0 * s,
            );
            y += 30.0 * s + 8.0 * s;

            let half_w = (content_w - 8.0 * s) * 0.5;
            let c_row = 35.0 * s;
            draw_stepper_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                c_row,
                s,
                "Bar Height",
                &format!("{} px", inner.config.bar_height),
                CMD_STEP_HEIGHT,
                -2,
                2,
                &theme,
            );
            draw_stepper_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                c_row,
                s,
                "Margin",
                &format!("{} px", inner.config.bar_margin),
                CMD_STEP_MARGIN,
                -2,
                2,
                &theme,
            );
            y += c_row + 6.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                c_row,
                s,
                "Hide Win Taskbar",
                None,
                inner.config.hide_windows_taskbar,
                CMD_TOGGLE_HIDE_TASKBAR,
                &theme,
            );
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                c_row,
                s,
                "Reserve Space (AppBar)",
                None,
                inner.config.reserve_bar_space,
                CMD_TOGGLE_RESERVE_SPACE,
                &theme,
            );
            y += c_row + 6.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                c_row,
                s,
                "Show Open Apps",
                None,
                inner.config.show_apps,
                CMD_TOGGLE_SHOW_APPS,
                &theme,
            );
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                c_row,
                s,
                "Icon-Only App Dock",
                None,
                inner.config.icon_only_apps,
                CMD_TOGGLE_ICON_ONLY_APPS,
                &theme,
            );
            y += c_row + 6.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                c_row,
                s,
                "Show Folder Stacks",
                None,
                inner.config.show_folders,
                CMD_TOGGLE_SHOW_FOLDERS,
                &theme,
            );
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                c_row,
                s,
                "Sort Folders by Date",
                None,
                inner.config.folder_sort_by_date,
                CMD_TOGGLE_FOLDER_SORT,
                &theme,
            );
            y += c_row + 6.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                c_row,
                s,
                "Auto-Hide (Edge Hover)",
                None,
                inner.config.auto_hide_bar,
                CMD_TOGGLE_AUTO_HIDE,
                &theme,
            );
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                c_row,
                s,
                "Run at Windows Startup",
                None,
                inner.config.run_at_startup,
                CMD_TOGGLE_RUN_AT_STARTUP,
                &theme,
            );
        }

        SettingsTab::ModulesWidget => {
            surface.draw_section_header("Bar Modules, Gauges, Widget & Borders", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 24.0 * s;

            let items: [(&str, bool, usize); 14] = [
                ("24-Hour Clock", inner.config.clock_24h, CMD_TOGGLE_CLOCK_24H),
                ("Clock Seconds", inner.config.show_clock_seconds, CMD_TOGGLE_CLOCK_SECONDS),
                ("Show Date", inner.config.show_date, CMD_TOGGLE_SHOW_DATE),
                ("CPU Sparkline", inner.config.show_cpu, CMD_TOGGLE_SHOW_CPU),
                ("RAM Ring Gauge", inner.config.show_ram, CMD_TOGGLE_SHOW_RAM),
                ("Disk Space Gauge", inner.config.show_disk, CMD_TOGGLE_SHOW_DISK),
                ("Greeting Pill", inner.config.show_greeting, CMD_TOGGLE_SHOW_GREETING),
                ("Battery Chip", inner.config.show_battery, CMD_TOGGLE_SHOW_BATTERY),
                ("Network Speed (↓/↑)", inner.config.show_network, CMD_TOGGLE_SHOW_NETWORK),
                ("Volume Control", inner.config.show_volume, CMD_TOGGLE_SHOW_VOLUME),
                ("Active Window Title", inner.config.show_active_title, CMD_TOGGLE_SHOW_ACTIVE_TITLE),
                ("Desktop Widget Card", inner.config.widget_visible, CMD_TOGGLE_WIDGET),
                ("Widget Network Row", inner.config.widget_show_net, CMD_TOGGLE_WIDGET_NET),
                ("Win11 Window Borders", inner.config.borders_enabled, CMD_TOGGLE_BORDERS),
            ];
            let half_w = (content_w - 8.0 * s) * 0.5;
            let m_h = 33.0 * s;
            let m_gap = 6.0 * s;
            for (idx, (label, on, cmd)) in items.iter().enumerate() {
                let col = idx % 2;
                let row = idx / 2;
                let rx = pad + (col as f32) * (half_w + 8.0 * s);
                let ry = y + (row as f32) * (m_h + m_gap);
                draw_toggle_row(
                    surface,
                    &mut local_hits,
                    &mut next_id,
                    hovered_id,
                    rx,
                    ry,
                    half_w,
                    m_h,
                    s,
                    label,
                    None,
                    *on,
                    *cmd,
                    &theme,
                );
            }
        }

        SettingsTab::PowerTools => {
            surface.draw_section_header("Built-In Power Tools (Zero Extra Apps)", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Clipboard History  (Ctrl+Shift+V • 25 items, memory-only)",
                None,
                inner.config.enable_clipboard_history,
                CMD_TOGGLE_ENABLE_CLIPBOARD,
                &theme,
            );
            y += row_h + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Screen Color Picker  (Ctrl+Shift+C • Copies #RRGGBB)",
                None,
                inner.config.enable_color_picker,
                CMD_TOGGLE_ENABLE_PICKER,
                &theme,
            );
            y += row_h + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Always-on-Top Pinning  (Ctrl+Win+T • Accent Border)",
                None,
                inner.config.enable_always_on_top,
                CMD_TOGGLE_ENABLE_TOP,
                &theme,
            );
            y += row_h + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Window Snap Zones  (Alt+Win+Arrows / C)",
                None,
                inner.config.enable_window_snap,
                CMD_TOGGLE_ENABLE_SNAP,
                &theme,
            );
            y += row_h + row_gap;

            draw_stepper_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Window Snap Gap",
                &format!("{} px", inner.config.snap_gap),
                CMD_STEP_SNAP_GAP,
                -2,
                2,
                &theme,
            );
            y += row_h + 16.0 * s;

            surface.draw_section_header("Quick Launch Actions", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            let actions: [(&str, usize, isize); 5] = [
                ("Pick Color Now", CMD_START_COLOR_PICKER, 0),
                ("Clipboard", CMD_OPEN_CLIPBOARD, 0),
                ("Snap Left", CMD_SNAP_ZONE, 0),
                ("Snap Right", CMD_SNAP_ZONE, 1),
                ("Snap Center", CMD_SNAP_ZONE, 8),
            ];
            let agap = 6.0 * s;
            let aw = (content_w - agap * 4.0) / 5.0;
            for (i, (lbl, cmd, lp)) in actions.iter().enumerate() {
                let ax = pad + (i as f32) * (aw + agap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, ax, y, aw, 34.0 * s),
                    HitAction::Command(*cmd, *lp),
                ));
                surface.draw_pill_button(
                    ax,
                    y,
                    aw,
                    34.0 * s,
                    lbl,
                    false,
                    hovered_id == Some(id),
                    &theme,
                    11.0 * s,
                );
            }
        }

        SettingsTab::GameMode => {
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                44.0 * s,
                s,
                "Game Mode Active  (Alt + Shift + G)",
                Some("Pauses widget & borders, enables click-through HUD + power boost"),
                inner.game_mode,
                CMD_TOGGLE_GAME_MODE,
                &theme,
            );
            y += 44.0 * s + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Auto-Detect Fullscreen Games (Seamless Pause/Restore)",
                None,
                inner.config.auto_game_mode,
                CMD_TOGGLE_AUTO_GAME,
                &theme,
            );
            y += row_h + 12.0 * s;

            surface.draw_section_header("Gaming HUD Corner", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 3.0) / 4.0;
            let btn_h = 32.0 * s;
            for (idx, corner) in HudCorner::ALL.iter().enumerate() {
                let bx = pad + (idx as f32) * (btn_w + btn_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, y, btn_w, btn_h),
                    HitAction::Command(CMD_SET_HUD_CORNER, idx as isize),
                ));
                surface.draw_pill_button(
                    bx,
                    y,
                    btn_w,
                    btn_h,
                    corner.label(),
                    inner.config.hud_corner == *corner,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h + 12.0 * s;

            let half_w = (content_w - 8.0 * s) * 0.5;
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                half_w,
                row_h,
                s,
                "Hide Main Bar",
                None,
                inner.config.game_mode_hide_bar,
                CMD_TOGGLE_GAME_HIDE_BAR,
                &theme,
            );
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad + half_w + 8.0 * s,
                y,
                half_w,
                row_h,
                s,
                "Power Plan Boost",
                None,
                inner.config.game_mode_power_boost,
                CMD_TOGGLE_GAME_POWER_BOOST,
                &theme,
            );
            y += row_h + row_gap;

            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                row_h,
                s,
                "Enable Click-Through FPS HUD",
                None,
                inner.config.fps_hud_enabled,
                CMD_TOGGLE_HUD_ENABLED,
                &theme,
            );
            y += row_h + 12.0 * s;

            surface.draw_section_header("HUD Metrics", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            let metrics = [
                ("FPS", inner.config.hud_show_fps, CMD_TOGGLE_HUD_FPS),
                ("GPU % / °C", inner.config.hud_show_gpu, CMD_TOGGLE_HUD_GPU),
                ("CPU %", inner.config.hud_show_cpu, CMD_TOGGLE_HUD_CPU),
                ("RAM GB", inner.config.hud_show_ram, CMD_TOGGLE_HUD_RAM),
            ];
            for (idx, (lbl, on, cmd)) in metrics.iter().enumerate() {
                let bx = pad + (idx as f32) * (btn_w + btn_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, y, btn_w, btn_h),
                    HitAction::Command(*cmd, 0),
                ));
                surface.draw_pill_button(
                    bx,
                    y,
                    btn_w,
                    btn_h,
                    lbl,
                    *on,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
        }

        SettingsTab::PresetsHotkeys => {
            surface.draw_section_header("Shareable JSON Presets", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 2.0) / 3.0;
            let btn_h = 36.0 * s;
            let preset_btns = [
                ("Export to Clipboard", CMD_EXPORT_PRESET),
                ("Import from Clipboard", CMD_IMPORT_PRESET),
                ("Reset All Defaults", CMD_RESET_DEFAULTS),
            ];
            for (idx, (lbl, cmd)) in preset_btns.iter().enumerate() {
                let bx = pad + (idx as f32) * (btn_w + btn_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, y, btn_w, btn_h),
                    HitAction::Command(*cmd, 0),
                ));
                surface.draw_pill_button(
                    bx,
                    y,
                    btn_w,
                    btn_h,
                    lbl,
                    idx == 0,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h + 18.0 * s;

            surface.draw_section_header("Active Global Hotkeys", pad, y, content_w, 20.0 * s, &theme, 11.5 * s);
            y += 26.0 * s;

            let hotkeys = [
                ("Omni-Launcher (Apps, Calc, Files)", inner.config.hotkey_launcher.as_str()),
                ("Toggle Game Mode + FPS HUD", inner.config.hotkey_game_mode.as_str()),
                ("Screen Color Picker", inner.config.hotkey_color_picker.as_str()),
                ("Always-on-Top Active Window", inner.config.hotkey_always_on_top.as_str()),
                ("Clipboard History", inner.config.hotkey_clipboard.as_str()),
                ("Window Snap Zones", "Alt+Win+Arrows / C"),
            ];
            let hk_h = 28.0 * s;
            for (desc, keys) in hotkeys {
                surface.fill_rounded_rect(pad, y, content_w, hk_h, 6.0 * s, theme.surface);
                surface.draw_text(
                    desc,
                    pad + 10.0 * s,
                    y,
                    content_w - 160.0 * s,
                    hk_h,
                    theme.font_family,
                    11.5 * s,
                    false,
                    theme.text,
                    TextAlign::Left,
                );
                surface.draw_text(
                    keys,
                    pad + content_w - 155.0 * s,
                    y,
                    145.0 * s,
                    hk_h,
                    "Consolas",
                    11.5 * s,
                    true,
                    theme.accent,
                    TextAlign::Right,
                );
                y += hk_h + 5.0 * s;
            }

            y += 8.0 * s;
            let excl = if inner.config.border_exclusions.is_empty() {
                "Border Exclusions: None".to_string()
            } else {
                format!(
                    "Border & Auto-Game Exclusions: {}",
                    inner.config.border_exclusions.join(", ")
                )
            };
            surface.draw_text(
                &excl,
                pad,
                y,
                content_w,
                22.0 * s,
                theme.font_family,
                11.0 * s,
                false,
                theme.text_muted,
                TextAlign::Left,
            );
        }
    }

    surface.draw_text(
        "Alt+Space: Launcher  •  Ctrl+Shift+C: Color Picker  •  Ctrl+Shift+V: Clipboard  •  Esc: Close",
        pad,
        h - 24.0 * s,
        content_w,
        18.0 * s,
        theme.font_family,
        10.5 * s,
        false,
        theme.text_muted,
        TextAlign::Center,
    );

    let _ = surface.end_draw();
    inner.hits = local_hits;
}

#[inline]
fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let is_hover = SETTINGS_STATE.with(|cell| {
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
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                SETTINGS_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            inner.visible = false;
                        }
                    }
                });
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                SETTINGS_STATE.with(|cell| {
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
            SETTINGS_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if !inner.tracking_mouse {
                            inner.tracking_mouse = true;
                            start_track = true;
                        }
                        let new_hover = inner
                            .hits
                            .iter()
                            .find(|(r, _)| r.contains(px, py))
                            .map(|(r, _)| r.id);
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
            SETTINGS_STATE.with(|cell| {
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
        WM_LBUTTONDOWN => {
            let (px, py) = lparam_xy(lparam);
            let should_drag = SETTINGS_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().map(|inner| {
                            py <= inner.header_height
                                && !inner.hits.iter().any(|(r, _)| r.contains(px, py))
                        })
                    })
                    .unwrap_or(false)
            });
            if should_drag {
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = lparam_xy(lparam);
            let mut post_cmd: Option<(HWND, usize, isize)> = None;
            let mut do_hide = false;
            let mut do_repaint = false;

            SETTINGS_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        let found = inner
                            .hits
                            .iter()
                            .find(|(r, _)| r.contains(px, py))
                            .map(|(_, a)| *a);
                        if let Some(action) = found {
                            match action {
                                HitAction::Close => {
                                    inner.visible = false;
                                    do_hide = true;
                                }
                                HitAction::SelectTab(tab) => {
                                    if inner.tab != tab {
                                        inner.tab = tab;
                                        inner.hovered_id = None;
                                        do_repaint = true;
                                    }
                                }
                                HitAction::Command(cmd, lp) => {
                                    post_cmd = Some((inner.controller_hwnd, cmd, lp));
                                }
                            }
                        }
                    }
                }
            });

            if do_hide {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            if do_repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            if let Some((ctrl, cmd, lp)) = post_cmd {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(cmd), LPARAM(lp));
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            SETTINGS_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            paint_settings(inner);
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
