use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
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
    CMD_SET_ACCENT, CMD_SET_HUD_CORNER, CMD_SET_POSITION, CMD_SET_THEME, CMD_STEP_HEIGHT,
    CMD_STEP_MARGIN, CMD_STEP_OPACITY, CMD_STEP_RADIUS, CMD_TOGGLE_ACRYLIC, CMD_TOGGLE_BORDERS,
    CMD_TOGGLE_CLOCK_24H, CMD_TOGGLE_CLOCK_SECONDS, CMD_TOGGLE_GAME_HIDE_BAR, CMD_TOGGLE_GAME_MODE,
    CMD_TOGGLE_GAME_POWER_BOOST, CMD_TOGGLE_HIDE_TASKBAR, CMD_TOGGLE_HUD_CPU,
    CMD_TOGGLE_HUD_ENABLED, CMD_TOGGLE_HUD_FPS, CMD_TOGGLE_HUD_GPU, CMD_TOGGLE_HUD_RAM,
    CMD_TOGGLE_RUN_AT_STARTUP, CMD_TOGGLE_SHOW_ACTIVE_TITLE, CMD_TOGGLE_SHOW_APPS,
    CMD_TOGGLE_SHOW_BATTERY, CMD_TOGGLE_SHOW_CPU, CMD_TOGGLE_SHOW_DATE, CMD_TOGGLE_SHOW_RAM,
    CMD_TOGGLE_WIDGET, WM_APP_CMD,
};
use crate::config::{AppConfig, BarPosition, HudCorner, ThemeKind};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::theme::{parse_hex_color, rgba, theme_for, theme_for_config, ACCENT_SWATCHES};

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance,
    BarTaskbar,
    Modules,
    GameMode,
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

            let (x, y, w, h) = compute_settings_rect(1.0);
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
            let (rx, ry, rw, rh) = compute_settings_rect(s);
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
                    hits: Vec::with_capacity(48),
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

    pub fn toggle(&self) {
        let vis = SETTINGS_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|i| i.visible))
                .unwrap_or(false)
        });
        if vis {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn show(&self) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_settings_rect(s);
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

fn compute_settings_rect(scale: f32) -> (i32, i32, i32, i32) {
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

    let w = (580.0 * scale).round() as i32;
    let h = (536.0 * scale).round() as i32;
    let x = work.left + ((work.right - work.left) - w) / 2;
    let y = work.top + ((work.bottom - work.top) - h) / 2;
    (x, y, w, h)
}

fn draw_toggle_row(
    surface: &D2dSurface,
    inner_hits: &mut Vec<(HitRect, HitAction)>,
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
    let row_r = (theme.corner_radius * 0.6 * s).clamp(6.0, 12.0);
    surface.fill_rounded_rect(x, y, w, h, row_r, theme.surface);
    surface.stroke_rounded_rect(x, y, w, h, row_r, 1.0, theme.border);

    let tw = 42.0 * s;
    let th = 22.0 * s;
    let tx = x + w - tw - 12.0 * s;
    let ty = y + (h - th) * 0.5;

    let id = *next_id;
    *next_id += 1;
    inner_hits.push((HitRect::new(id, x, y, w, h), HitAction::Command(cmd, 0)));
    let hovered = hovered_id == Some(id);

    let text_w = (tx - (x + 12.0 * s) - 8.0 * s).max(20.0);
    if let Some(sub) = sublabel {
        surface.draw_text(
            label,
            x + 12.0 * s,
            y + 3.0 * s,
            text_w,
            h * 0.52,
            theme.font_family,
            12.5 * s,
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
            10.5 * s,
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
            12.5 * s,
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
    inner_hits: &mut Vec<(HitRect, HitAction)>,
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
    let row_r = (theme.corner_radius * 0.6 * s).clamp(6.0, 12.0);
    surface.fill_rounded_rect(x, y, w, h, row_r, theme.surface);
    surface.stroke_rounded_rect(x, y, w, h, row_r, 1.0, theme.border);

    let btn_w = 30.0 * s;
    let btn_h = (h - 10.0 * s).max(20.0 * s);
    let btn_y = y + (h - btn_h) * 0.5;
    let val_w = 56.0 * s;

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
        12.5 * s,
        false,
        theme.text,
        TextAlign::Left,
    );

    let minus_id = *next_id;
    *next_id += 1;
    inner_hits.push((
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
        12.5 * s,
        true,
        theme.accent,
        TextAlign::Center,
    );

    let plus_id = *next_id;
    *next_id += 1;
    inner_hits.push((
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

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.2 * s, theme.border);

    let pad = 18.0 * s;
    let content_w = (w - pad * 2.0).max(40.0);

    // --- HEADER ---
    surface.fill_rounded_rect(pad, 15.0 * s, 6.0 * s, 18.0 * s, 3.0 * s, theme.accent);
    surface.draw_text(
        "rustbar Settings",
        pad + 14.0 * s,
        8.0 * s,
        240.0 * s,
        30.0 * s,
        theme.font_family,
        16.0 * s,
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

    // Close button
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

    let mut local_hits: Vec<(HitRect, HitAction)> = Vec::with_capacity(48);
    local_hits.push((
        HitRect::new(close_id, close_x, close_y, close_sz, close_sz),
        HitAction::Close,
    ));

    // --- TABS ---
    let tab_y = 50.0 * s;
    let tab_h = 34.0 * s;
    let tab_gap = 6.0 * s;
    let tabs = [
        (SettingsTab::Appearance, "Appearance"),
        (SettingsTab::BarTaskbar, "Bar & Taskbar"),
        (SettingsTab::Modules, "Modules"),
        (SettingsTab::GameMode, "Game Mode"),
    ];
    let tab_w = (content_w - tab_gap * 3.0) / 4.0;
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
            12.0 * s,
        );
    }

    surface.draw_line(
        pad,
        tab_y + tab_h + 10.0 * s,
        w - pad,
        tab_y + tab_h + 10.0 * s,
        1.0,
        theme.border,
    );

    let mut y = tab_y + tab_h + 20.0 * s;
    let row_h = 40.0 * s;
    let row_gap = 8.0 * s;

    match inner.tab {
        SettingsTab::Appearance => {
            // Theme Presets
            surface.draw_text(
                "Theme Preset",
                pad,
                y,
                content_w,
                18.0 * s,
                theme.font_family,
                11.5 * s,
                true,
                theme.text_muted,
                TextAlign::Left,
            );
            y += 22.0 * s;

            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 3.0) / 4.0;
            let btn_h = 34.0 * s;
            for (idx, kind) in ThemeKind::ALL.iter().enumerate() {
                let bx = pad + (idx as f32) * (btn_w + btn_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, y, btn_w, btn_h),
                    HitAction::Command(CMD_SET_THEME, idx as isize),
                ));
                surface.draw_pill_button(
                    bx,
                    y,
                    btn_w,
                    btn_h,
                    kind.label(),
                    inner.config.theme == *kind,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h + 16.0 * s;

            // Accent Swatches
            let active_swatch_name = match inner.config.custom_accent.as_deref() {
                None | Some("") => "Theme Default",
                Some(hex) => ACCENT_SWATCHES
                    .iter()
                    .find(|(_, h)| h.eq_ignore_ascii_case(hex))
                    .map(|(n, _)| *n)
                    .unwrap_or(hex),
            };
            surface.draw_text(
                &format!("Accent Color — {}", active_swatch_name),
                pad,
                y,
                content_w,
                18.0 * s,
                theme.font_family,
                11.5 * s,
                true,
                theme.text_muted,
                TextAlign::Left,
            );
            y += 24.0 * s;

            let sw_size = 30.0 * s;
            let sw_gap = ((content_w - sw_size * (ACCENT_SWATCHES.len() as f32))
                / ((ACCENT_SWATCHES.len().saturating_sub(1)) as f32))
                .clamp(8.0 * s, 24.0 * s);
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
            y += sw_size + 18.0 * s;

            // Toggles & Steppers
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
                "Win11 Active Window Borders",
                None,
                inner.config.borders_enabled,
                CMD_TOGGLE_BORDERS,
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
                "Corner Radius",
                &format!("{:.0} px", inner.config.corner_radius),
                CMD_STEP_RADIUS,
                -2,
                2,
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
                "Background Opacity",
                &format!("{:.0}%", inner.config.bg_opacity * 100.0),
                CMD_STEP_OPACITY,
                -5,
                5,
                &theme,
            );
        }

        SettingsTab::BarTaskbar => {
            surface.draw_text(
                "Bar Position",
                pad,
                y,
                content_w,
                18.0 * s,
                theme.font_family,
                11.5 * s,
                true,
                theme.text_muted,
                TextAlign::Left,
            );
            y += 22.0 * s;

            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 3.0) / 4.0;
            let btn_h = 34.0 * s;
            for (idx, pos) in BarPosition::ALL.iter().enumerate() {
                let bx = pad + (idx as f32) * (btn_w + btn_gap);
                let id = next_id;
                next_id += 1;
                local_hits.push((
                    HitRect::new(id, bx, y, btn_w, btn_h),
                    HitAction::Command(CMD_SET_POSITION, idx as isize),
                ));
                surface.draw_pill_button(
                    bx,
                    y,
                    btn_w,
                    btn_h,
                    pos.label(),
                    inner.config.position == *pos,
                    hovered_id == Some(id),
                    &theme,
                    11.5 * s,
                );
            }
            y += btn_h + 14.0 * s;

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
                "Bar Height",
                &format!("{} px", inner.config.bar_height),
                CMD_STEP_HEIGHT,
                -2,
                2,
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
                "Floating Margin",
                &format!("{} px", inner.config.bar_margin),
                CMD_STEP_MARGIN,
                -2,
                2,
                &theme,
            );
            y += row_h + row_gap;

            let tall_row = 48.0 * s;
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                tall_row,
                s,
                "Hide Windows Taskbar (All-in-One)",
                Some("Replaces native taskbar; automatically restored on exit"),
                inner.config.hide_windows_taskbar,
                CMD_TOGGLE_HIDE_TASKBAR,
                &theme,
            );
            y += tall_row + row_gap;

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
                "Show Open Apps on Bar",
                None,
                inner.config.show_apps,
                CMD_TOGGLE_SHOW_APPS,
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
                "Run at Windows Startup",
                None,
                inner.config.run_at_startup,
                CMD_TOGGLE_RUN_AT_STARTUP,
                &theme,
            );
        }

        SettingsTab::Modules => {
            let items: [(&str, bool, usize); 8] = [
                ("24-Hour Clock Format", inner.config.clock_24h, CMD_TOGGLE_CLOCK_24H),
                ("Show Clock Seconds", inner.config.show_clock_seconds, CMD_TOGGLE_CLOCK_SECONDS),
                ("Show Date on Bar", inner.config.show_date, CMD_TOGGLE_SHOW_DATE),
                ("CPU Usage Indicator", inner.config.show_cpu, CMD_TOGGLE_SHOW_CPU),
                ("RAM Usage Indicator", inner.config.show_ram, CMD_TOGGLE_SHOW_RAM),
                ("Battery Indicator", inner.config.show_battery, CMD_TOGGLE_SHOW_BATTERY),
                ("Active Window Title", inner.config.show_active_title, CMD_TOGGLE_SHOW_ACTIVE_TITLE),
                ("Floating Desktop Widget", inner.config.widget_visible, CMD_TOGGLE_WIDGET),
            ];
            let m_row_h = 39.0 * s;
            let m_gap = 7.0 * s;
            for (label, on, cmd) in items {
                draw_toggle_row(
                    surface,
                    &mut local_hits,
                    &mut next_id,
                    hovered_id,
                    pad,
                    y,
                    content_w,
                    m_row_h,
                    s,
                    label,
                    None,
                    on,
                    cmd,
                    &theme,
                );
                y += m_row_h + m_gap;
            }
        }

        SettingsTab::GameMode => {
            let tall_row = 46.0 * s;
            draw_toggle_row(
                surface,
                &mut local_hits,
                &mut next_id,
                hovered_id,
                pad,
                y,
                content_w,
                tall_row,
                s,
                "Game Mode Active  (Alt + Shift + G)",
                Some("Pauses widget & borders, activates HUD + power boost"),
                inner.game_mode,
                CMD_TOGGLE_GAME_MODE,
                &theme,
            );
            y += tall_row + 14.0 * s;

            surface.draw_text(
                "Gaming HUD Corner",
                pad,
                y,
                content_w,
                18.0 * s,
                theme.font_family,
                11.5 * s,
                true,
                theme.text_muted,
                TextAlign::Left,
            );
            y += 22.0 * s;

            let btn_gap = 8.0 * s;
            let btn_w = (content_w - btn_gap * 3.0) / 4.0;
            let btn_h = 34.0 * s;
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
            y += btn_h + 14.0 * s;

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
                "Hide Main Bar in Game Mode",
                None,
                inner.config.game_mode_hide_bar,
                CMD_TOGGLE_GAME_HIDE_BAR,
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
                "High-Performance Power Boost",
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
            y += row_h + 14.0 * s;

            surface.draw_text(
                "HUD Metrics",
                pad,
                y,
                content_w,
                18.0 * s,
                theme.font_family,
                11.5 * s,
                true,
                theme.text_muted,
                TextAlign::Left,
            );
            y += 22.0 * s;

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
    }

    // Footer hint
    surface.draw_text(
        "Alt+Space: Launcher   •   Alt+Shift+G: Game Mode   •   Esc: Close Settings",
        pad,
        h - 26.0 * s,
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
