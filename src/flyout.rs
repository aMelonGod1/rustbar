use std::cell::RefCell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetCapture, TrackMouseEvent, ReleaseCapture, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetSystemMetrics, KillTimer, LoadCursorW, PostMessageW, RegisterClassExW, SetCursor,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_HAND, LWA_ALPHA,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::bar::{CMD_COLOR_PICKED, CMD_TOGGLE_FOLDER_SORT, WM_APP_CMD};
use crate::clipboard::ClipboardHistory;
use crate::config::{AppConfig, BarPosition};
use crate::powertools::{format_hex, sample_cursor_color};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::taskbar::{list_folder_entries, resolve_known_folder, FolderEntry};
use crate::telemetry::enumerate_monitors;
use crate::theme::{rgba, theme_for_config};

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_TOAST_HIDE: usize = 101;
const TIMER_PICKER_POLL: usize = 102;

// =============================================================================
// 1. FolderFlyout — Crisp Folder Stack Popup (Date / A-Z Sort)
// =============================================================================

const HIT_SORT_TOGGLE: u32 = 1;
const HIT_FOLDER_TAB_BASE: u32 = 10;
const HIT_ENTRY_BASE: u32 = 100;

struct FolderFlyoutInner {
    controller_hwnd: HWND,
    surface: Option<D2dSurface>,
    config: AppConfig,
    active_folder_idx: usize,
    entries: Vec<FolderEntry>,
    hits: Vec<HitRect>,
    hovered_id: Option<u32>,
    tracking_mouse: bool,
    visible: bool,
}

thread_local! {
    static FOLDER_STATE: RefCell<Option<FolderFlyoutInner>> = const { RefCell::new(None) };
}

pub struct FolderFlyout {
    hwnd: HWND,
}

impl FolderFlyout {
    pub fn create(
        controller_hwnd: HWND,
        factories: D2dFactories,
        config: &AppConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarFolderFlyoutClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(folder_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_flyout_rect(config, 1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("rustbar folders"),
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
            let (rx, ry, rw, rh) = compute_flyout_rect(config, s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, Default::default());

            let theme = theme_for_config(config);
            apply_window_style(hwnd, true, theme.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            FOLDER_STATE.with(|cell| {
                *cell.borrow_mut() = Some(FolderFlyoutInner {
                    controller_hwnd,
                    surface,
                    config: config.clone(),
                    active_folder_idx: 0,
                    entries: Vec::new(),
                    hits: Vec::with_capacity(24),
                    hovered_id: None,
                    tracking_mouse: false,
                    visible: false,
                });
            });

            Ok(Self { hwnd })
        }
    }

    pub fn update_config(&self, config: &AppConfig) {
        let mut is_vis = false;
        FOLDER_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.config = config.clone();
                    is_vis = inner.visible;
                    if is_vis {
                        refresh_folder_entries(inner);
                    }
                }
            }
        });
        let theme = theme_for_config(config);
        apply_window_style(self.hwnd, true, theme.use_acrylic);
        if is_vis {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn toggle(&self, config: &AppConfig) {
        let vis = FOLDER_STATE.with(|cell| {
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
        let (x, y, w, h) = compute_flyout_rect(config, s);
        FOLDER_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.config = config.clone();
                    if inner.active_folder_idx >= inner.config.pinned_folders.len() {
                        inner.active_folder_idx = 0;
                    }
                    refresh_folder_entries(inner);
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
        FOLDER_STATE.with(|cell| {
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
        FOLDER_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn refresh_folder_entries(inner: &mut FolderFlyoutInner) {
    let folder_name = inner
        .config
        .pinned_folders
        .get(inner.active_folder_idx)
        .map(String::as_str)
        .unwrap_or("Downloads");
    inner.entries = if let Some(path) = resolve_known_folder(folder_name) {
        list_folder_entries(&path, inner.config.folder_sort_by_date, 12)
    } else {
        Vec::new()
    };
}

fn compute_flyout_rect(config: &AppConfig, scale: f32) -> (i32, i32, i32, i32) {
    let monitors = enumerate_monitors();
    let mon = monitors
        .get(config.target_monitor)
        .or_else(|| monitors.first())
        .cloned();
    let (left, top, right, bottom, work_bottom) = match mon {
        Some(m) => (m.left, m.top, m.right, m.bottom, m.work_bottom),
        None => (0, 0, 1920, 1080, 1040),
    };

    let w = (360.0 * scale).round() as i32;
    let h = (430.0 * scale).round() as i32;
    let bar_h = ((config.bar_height.clamp(32, 56) as f32) * scale).round() as i32;
    let margin = ((config.bar_margin.clamp(0, 24) as f32) * scale).round() as i32;
    let gap = (8.0 * scale).round() as i32;

    let x = (left + (18.0 * scale).round() as i32).min(right - w - gap);
    let y = match config.position {
        BarPosition::TopPill => top + margin + bar_h + gap,
        BarPosition::TopSlim => top + bar_h + gap,
        BarPosition::BottomDock => {
            let anchor = if config.hide_windows_taskbar { bottom } else { work_bottom };
            anchor - margin - bar_h - gap - h
        }
        BarPosition::BottomSlim => {
            let anchor = if config.hide_windows_taskbar { bottom } else { work_bottom };
            anchor - bar_h - gap - h
        }
    };
    (x, y.max(top + gap), w, h)
}

fn paint_folder_flyout(inner: &mut FolderFlyoutInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config(&inner.config);
    let radius = (theme.corner_radius * s).clamp(8.0, 18.0);
    let hovered_id = inner.hovered_id;

    inner.hits.clear();

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.2 * s, theme.border);

    let pad = 12.0 * s;
    let content_w = (w - pad * 2.0).max(20.0);

    // Header: Pinned Folder Tabs + Date/A-Z Sort button
    let tab_y = 12.0 * s;
    let tab_h = 28.0 * s;
    let sort_lbl = if inner.config.folder_sort_by_date {
        "Sort: Date"
    } else {
        "Sort: A-Z"
    };
    let (sw, _) = surface.measure_text(sort_lbl, theme.font_family, 11.0 * s, true);
    let sort_w = (sw + 16.0 * s).max(68.0 * s);
    let sort_x = w - pad - sort_w;
    surface.draw_pill_button(
        sort_x,
        tab_y,
        sort_w,
        tab_h,
        sort_lbl,
        true,
        hovered_id == Some(HIT_SORT_TOGGLE),
        &theme,
        11.0 * s,
    );
    inner
        .hits
        .push(HitRect::new(HIT_SORT_TOGGLE, sort_x, tab_y, sort_w, tab_h));

    let mut tx = pad;
    let tab_limit = sort_x - 8.0 * s;
    for (idx, name) in inner.config.pinned_folders.iter().enumerate().take(4) {
        let (tw, _) = surface.measure_text(name, theme.font_family, 11.0 * s, idx == inner.active_folder_idx);
        let bw = (tw + 14.0 * s).clamp(52.0 * s, 96.0 * s);
        if tx + bw > tab_limit {
            break;
        }
        let id = HIT_FOLDER_TAB_BASE + idx as u32;
        surface.draw_pill_button(
            tx,
            tab_y,
            bw,
            tab_h,
            name,
            idx == inner.active_folder_idx,
            hovered_id == Some(id),
            &theme,
            11.0 * s,
        );
        inner.hits.push(HitRect::new(id, tx, tab_y, bw, tab_h));
        tx += bw + 5.0 * s;
    }

    surface.draw_line(
        pad,
        tab_y + tab_h + 8.0 * s,
        w - pad,
        tab_y + tab_h + 8.0 * s,
        1.0,
        theme.border,
    );

    // Entries list
    let mut y = tab_y + tab_h + 15.0 * s;
    let row_h = 28.0 * s;
    let row_gap = 3.0 * s;
    let row_r = (6.0 * s).min(row_h * 0.5);

    if inner.entries.is_empty() {
        surface.draw_text(
            "Folder is empty or unavailable",
            pad,
            y + 20.0 * s,
            content_w,
            28.0 * s,
            theme.font_family,
            12.0 * s,
            false,
            theme.text_muted,
            TextAlign::Center,
        );
    } else {
        for (idx, entry) in inner.entries.iter().enumerate() {
            if y + row_h > h - 22.0 * s {
                break;
            }
            let id = HIT_ENTRY_BASE + idx as u32;
            let hovered = hovered_id == Some(id);
            if hovered {
                surface.fill_rounded_rect(pad, y, content_w, row_h, row_r, theme.surface);
                surface.stroke_rounded_rect(pad, y, content_w, row_h, row_r, 1.0, theme.accent);
            }

            let badge = if entry.is_dir { "DIR" } else { "FILE" };
            let badge_col = if entry.is_dir {
                theme.accent
            } else {
                theme.text_muted
            };
            let badge_w = 34.0 * s;
            surface.draw_badge(
                pad + 6.0 * s,
                y + 5.0 * s,
                badge_w,
                row_h - 10.0 * s,
                badge,
                badge_col,
                &theme,
                9.0 * s,
            );

            surface.draw_text(
                &entry.name,
                pad + badge_w + 14.0 * s,
                y,
                (content_w - badge_w - 22.0 * s).max(10.0),
                row_h,
                theme.font_family,
                12.0 * s,
                hovered,
                theme.text,
                TextAlign::Left,
            );

            inner.hits.push(HitRect::new(id, pad, y, content_w, row_h));
            y += row_h + row_gap;
        }
    }

    surface.draw_text(
        "Click to open   •   Esc to close",
        pad,
        h - 20.0 * s,
        content_w,
        16.0 * s,
        theme.font_family,
        10.0 * s,
        false,
        theme.text_muted,
        TextAlign::Center,
    );

    let _ = surface.end_draw();
}

unsafe extern "system" fn folder_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let is_hover = FOLDER_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|i| i.hovered_id.is_some()))
                    .unwrap_or(false)
            });
            if let Ok(cur) = LoadCursorW(None, if is_hover { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                FOLDER_STATE.with(|cell| {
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
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                FOLDER_STATE.with(|cell| {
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
                FOLDER_STATE.with(|cell| {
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
            FOLDER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if !inner.tracking_mouse {
                            inner.tracking_mouse = true;
                            start_track = true;
                        }
                        let new_hover = inner
                            .hits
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
            FOLDER_STATE.with(|cell| {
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
            let mut post_sort: Option<HWND> = None;
            let mut open_path: Option<String> = None;
            let mut do_repaint = false;

            FOLDER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if let Some(hit) = inner.hits.iter().find(|r| r.contains(px, py)) {
                            let id = hit.id;
                            if id == HIT_SORT_TOGGLE {
                                inner.config.folder_sort_by_date = !inner.config.folder_sort_by_date;
                                refresh_folder_entries(inner);
                                post_sort = Some(inner.controller_hwnd);
                                do_repaint = true;
                            } else if id >= HIT_FOLDER_TAB_BASE && id < HIT_ENTRY_BASE {
                                let idx = (id - HIT_FOLDER_TAB_BASE) as usize;
                                if idx < inner.config.pinned_folders.len() {
                                    inner.active_folder_idx = idx;
                                    refresh_folder_entries(inner);
                                    do_repaint = true;
                                }
                            } else if id >= HIT_ENTRY_BASE {
                                let idx = (id - HIT_ENTRY_BASE) as usize;
                                if let Some(entry) = inner.entries.get(idx) {
                                    open_path = Some(entry.path.clone());
                                    inner.visible = false;
                                }
                            }
                        }
                    }
                }
            });

            if let Some(ctrl) = post_sort {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_TOGGLE_FOLDER_SORT), LPARAM(0));
            }
            if let Some(path) = open_path {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            } else if do_repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            FOLDER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            paint_folder_flyout(inner);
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

// =============================================================================
// 2. ToastOverlay — Non-Activating Click-Through Feedback Pill (auto-hides 2.2s)
// =============================================================================

struct ToastInner {
    surface: Option<D2dSurface>,
    config: AppConfig,
    message: String,
    visible: bool,
}

thread_local! {
    static TOAST_STATE: RefCell<Option<ToastInner>> = const { RefCell::new(None) };
}

pub struct ToastOverlay {
    hwnd: HWND,
}

impl ToastOverlay {
    pub fn create(factories: D2dFactories, config: &AppConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarToastClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(toast_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_toast_rect(config, 1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED,
                class_name,
                w!("rustbar toast"),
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

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 238, LWA_ALPHA);
            let s = get_window_dpi_scale(hwnd);
            let (rx, ry, rw, rh) = compute_toast_rect(config, s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, SWP_NOACTIVATE);
            apply_window_style(hwnd, true, false);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            TOAST_STATE.with(|cell| {
                *cell.borrow_mut() = Some(ToastInner {
                    surface,
                    config: config.clone(),
                    message: String::new(),
                    visible: false,
                });
            });

            Ok(Self { hwnd })
        }
    }

    pub fn show_message(&self, config: &AppConfig, msg: &str) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_toast_rect(config, s);
        TOAST_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.config = config.clone();
                    inner.message = msg.to_string();
                    inner.visible = true;
                }
            }
        });
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(self.hwnd, None, false);
            let _ = SetTimer(self.hwnd, TIMER_TOAST_HIDE, 2200, None);
        }
    }

    pub fn destroy(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TOAST_HIDE);
            let _ = DestroyWindow(self.hwnd);
        }
        TOAST_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn compute_toast_rect(config: &AppConfig, scale: f32) -> (i32, i32, i32, i32) {
    let monitors = enumerate_monitors();
    let mon = monitors
        .get(config.target_monitor)
        .or_else(|| monitors.first())
        .cloned();
    let (left, top, right, work_bottom) = match mon {
        Some(m) => (m.left, m.top, m.right, m.work_bottom),
        None => (0, 0, 1920, 1040),
    };

    let w = (340.0 * scale).round() as i32;
    let h = (38.0 * scale).round() as i32;
    let x = left + ((right - left) - w) / 2;
    let y = match config.position {
        BarPosition::TopPill | BarPosition::TopSlim => work_bottom - h - (24.0 * scale).round() as i32,
        BarPosition::BottomDock | BarPosition::BottomSlim => top + (24.0 * scale).round() as i32,
    };
    (x, y, w, h)
}

unsafe extern "system" fn toast_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            if wparam.0 == TIMER_TOAST_HIDE {
                let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
                TOAST_STATE.with(|cell| {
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
                TOAST_STATE.with(|cell| {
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
            TOAST_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            if let Some(surface) = inner.surface.as_mut() {
                                let w = surface.width();
                                let h = surface.height();
                                let s = surface.dpi_scale();
                                let theme = theme_for_config(&inner.config);
                                let radius = h * 0.5;
                                surface.begin_draw();
                                surface.clear(theme.bg);
                                surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.3 * s, theme.accent);
                                surface.fill_rounded_rect(
                                    12.0 * s,
                                    (h - 10.0 * s) * 0.5,
                                    10.0 * s,
                                    10.0 * s,
                                    5.0 * s,
                                    theme.accent,
                                );
                                surface.draw_text(
                                    &inner.message,
                                    28.0 * s,
                                    0.0,
                                    (w - 40.0 * s).max(10.0),
                                    h,
                                    theme.font_family,
                                    12.5 * s,
                                    true,
                                    theme.text,
                                    TextAlign::Left,
                                );
                                let _ = surface.end_draw();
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

// =============================================================================
// 3. ColorPickerOverlay — Fullscreen Capture + Floating Live Direct2D1 Badge
// =============================================================================

struct PickerInner {
    capture_hwnd: HWND,
    badge_hwnd: HWND,
    controller_hwnd: HWND,
    badge_surface: Option<D2dSurface>,
    config: AppConfig,
    rgb: (u8, u8, u8),
    active: bool,
}

thread_local! {
    static PICKER_STATE: RefCell<Option<PickerInner>> = const { RefCell::new(None) };
}

pub struct ColorPickerOverlay {
    capture_hwnd: HWND,
    badge_hwnd: HWND,
}

impl ColorPickerOverlay {
    pub fn create(
        controller_hwnd: HWND,
        factories: D2dFactories,
        config: &AppConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let cap_class = w!("RustbarColorCaptureClass");
            let badge_class = w!("RustbarColorBadgeClass");

            let wc_cap = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(picker_capture_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_CROSS)?,
                lpszClassName: cap_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_cap);

            let wc_badge = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(picker_badge_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: badge_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_badge);

            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1920);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1080);

            // Nearly-invisible capture window (alpha=1 so it intercepts clicks cleanly without dimming screen)
            let capture_hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                cap_class,
                w!("rustbar picker capture"),
                WS_POPUP,
                vx,
                vy,
                vw,
                vh,
                None,
                HMENU::default(),
                hinstance,
                None,
            )?;
            let _ = SetLayeredWindowAttributes(capture_hwnd, COLORREF(0), 1, LWA_ALPHA);

            let badge_hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                badge_class,
                w!("rustbar picker badge"),
                WS_POPUP,
                100,
                100,
                210,
                56,
                None,
                HMENU::default(),
                hinstance,
                None,
            )?;
            let _ = SetLayeredWindowAttributes(badge_hwnd, COLORREF(0), 242, LWA_ALPHA);
            apply_window_style(badge_hwnd, true, false);

            let badge_surface = D2dSurface::with_factories(badge_hwnd, 210, 56, factories).ok();

            PICKER_STATE.with(|cell| {
                *cell.borrow_mut() = Some(PickerInner {
                    capture_hwnd,
                    badge_hwnd,
                    controller_hwnd,
                    badge_surface,
                    config: config.clone(),
                    rgb: (56, 189, 248),
                    active: false,
                });
            });

            Ok(Self {
                capture_hwnd,
                badge_hwnd,
            })
        }
    }

    pub fn start(&self, config: &AppConfig) {
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1920);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1080);

            PICKER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        inner.config = config.clone();
                        inner.active = true;
                        if let Some((_, _, r, g, b)) = sample_cursor_color() {
                            inner.rgb = (r, g, b);
                        }
                    }
                }
            });

            let _ = SetWindowPos(self.capture_hwnd, HWND_TOPMOST, vx, vy, vw, vh, Default::default());
            let _ = ShowWindow(self.capture_hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.capture_hwnd);
            let _ = SetCapture(self.capture_hwnd);
            let _ = SetTimer(self.capture_hwnd, TIMER_PICKER_POLL, 30, None);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            position_badge(self.badge_hwnd, pt.x, pt.y);
            let _ = ShowWindow(self.badge_hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(self.badge_hwnd, None, false);
        }
    }

    pub fn cancel(&self) {
        stop_picker();
    }

    pub fn destroy(&self) {
        stop_picker();
        unsafe {
            let _ = DestroyWindow(self.badge_hwnd);
            let _ = DestroyWindow(self.capture_hwnd);
        }
        PICKER_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn position_badge(badge_hwnd: HWND, cx: i32, cy: i32) {
    let s = get_window_dpi_scale(badge_hwnd);
    let bw = (206.0 * s).round() as i32;
    let bh = (56.0 * s).round() as i32;
    let off = (20.0 * s).round() as i32;
    unsafe {
        let _ = SetWindowPos(badge_hwnd, HWND_TOPMOST, cx + off, cy + off, bw, bh, SWP_NOACTIVATE);
    }
}

fn stop_picker() {
    PICKER_STATE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(inner) = guard.as_mut() {
                inner.active = false;
                unsafe {
                    let _ = KillTimer(inner.capture_hwnd, TIMER_PICKER_POLL);
                    let _ = ReleaseCapture();
                    let _ = ShowWindow(inner.badge_hwnd, SW_HIDE);
                    let _ = ShowWindow(inner.capture_hwnd, SW_HIDE);
                }
            }
        }
    });
}

unsafe extern "system" fn picker_capture_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if let Ok(cur) = LoadCursorW(None, IDC_CROSS) {
                SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_PICKER_POLL {
                let mut badge = HWND::default();
                let mut pt = POINT::default();
                let mut active = false;
                if let Some((x, y, r, g, b)) = sample_cursor_color() {
                    pt = POINT { x, y };
                    PICKER_STATE.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(inner) = guard.as_mut() {
                                if inner.active {
                                    inner.rgb = (r, g, b);
                                    badge = inner.badge_hwnd;
                                    active = true;
                                }
                            }
                        }
                    });
                }
                if active && !badge.0.is_null() {
                    position_badge(badge, pt.x, pt.y);
                    let _ = InvalidateRect(badge, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut result: Option<(HWND, u8, u8, u8)> = None;
            PICKER_STATE.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(inner) = guard.as_ref() {
                        if inner.active {
                            result = Some((
                                inner.controller_hwnd,
                                inner.rgb.0,
                                inner.rgb.1,
                                inner.rgb.2,
                            ));
                        }
                    }
                }
            });
            stop_picker();
            if let Some((ctrl, r, g, b)) = result {
                let hex = format_hex(r, g, b);
                let _ = ClipboardHistory::copy_text(&hex);
                let packed = ((r as isize) << 16) | ((g as isize) << 8) | (b as isize);
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_COLOR_PICKED), LPARAM(packed));
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            stop_picker();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                stop_picker();
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn picker_badge_wndproc(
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
                PICKER_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            if let Some(ref mut surf) = inner.badge_surface {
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
            PICKER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.active {
                            let (r, g, b) = inner.rgb;
                            let hex = format_hex(r, g, b);
                            let rgb_txt = format!("RGB({}, {}, {})", r, g, b);
                            let theme = theme_for_config(&inner.config);
                            if let Some(surface) = inner.badge_surface.as_mut() {
                                let w = surface.width();
                                let h = surface.height();
                                let s = surface.dpi_scale();
                                let radius = 10.0 * s;
                                surface.begin_draw();
                                surface.clear(theme.bg);
                                surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.3 * s, theme.accent);

                                let sw_sz = 34.0 * s;
                                let sw_y = (h - sw_sz) * 0.5;
                                surface.fill_rounded_rect(
                                    10.0 * s,
                                    sw_y,
                                    sw_sz,
                                    sw_sz,
                                    8.0 * s,
                                    rgba(r, g, b, 1.0),
                                );
                                surface.stroke_rounded_rect(
                                    10.0 * s,
                                    sw_y,
                                    sw_sz,
                                    sw_sz,
                                    8.0 * s,
                                    1.0,
                                    theme.text,
                                );

                                let tx = 10.0 * s + sw_sz + 10.0 * s;
                                let tw = (w - tx - 8.0 * s).max(10.0);
                                surface.draw_text(
                                    &hex,
                                    tx,
                                    6.0 * s,
                                    tw,
                                    22.0 * s,
                                    "Consolas",
                                    14.0 * s,
                                    true,
                                    theme.text,
                                    TextAlign::Left,
                                );
                                surface.draw_text(
                                    &rgb_txt,
                                    tx,
                                    28.0 * s,
                                    tw,
                                    18.0 * s,
                                    theme.font_family,
                                    10.5 * s,
                                    false,
                                    theme.text_muted,
                                    TextAlign::Left,
                                );
                                let _ = surface.end_draw();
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

#[inline]
fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}
