use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, PostMessageW,
    RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    HMENU, HWND_TOPMOST, IDC_ARROW, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE,
    WM_CHAR, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SIZE,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::bar::{
    CMD_CYCLE_POSITION, CMD_CYCLE_THEME, CMD_OPEN_SETTINGS, CMD_QUIT, CMD_SET_POSITION,
    CMD_SET_THEME, CMD_TOGGLE_BORDERS, CMD_TOGGLE_GAME_MODE, CMD_TOGGLE_WIDGET, WM_APP_CMD,
};
use crate::config::{AppConfig, BarPosition, ThemeKind};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::theme::theme_for_config;

const MAX_VISIBLE_RESULTS: usize = 8;

#[derive(Clone)]
enum EntryKind {
    App(PathBuf),
    Command {
        cmd_id: usize,
        lparam: isize,
        desc: &'static str,
    },
}

#[derive(Clone)]
struct LauncherEntry {
    name: String,
    name_lower: String,
    kind: EntryKind,
}

struct LauncherInner {
    hwnd: HWND,
    controller_hwnd: HWND,
    surface: Option<D2dSurface>,
    config: AppConfig,
    query: String,
    entries: Vec<LauncherEntry>,
    filtered: Vec<usize>,
    selected: usize,
    row_hits: Vec<HitRect>,
    visible: bool,
}

thread_local! {
    static LAUNCHER_STATE: RefCell<Option<LauncherInner>> = const { RefCell::new(None) };
}

pub struct LauncherWindow {
    hwnd: HWND,
}

impl LauncherWindow {
    pub fn create(
        controller_hwnd: HWND,
        factories: D2dFactories,
        config: &AppConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("RustbarLauncherClass");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(launcher_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let (x, y, w, h) = compute_launcher_rect(1.0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("rustbar launcher"),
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
            let (rx, ry, rw, rh) = compute_launcher_rect(s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, Default::default());

            let colors = theme_for_config(config);
            apply_window_style(hwnd, true, colors.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            let entries = build_index();

            LAUNCHER_STATE.with(|cell| {
                let mut inner = LauncherInner {
                    hwnd,
                    controller_hwnd,
                    surface,
                    config: config.clone(),
                    query: String::new(),
                    entries,
                    filtered: Vec::new(),
                    selected: 0,
                    row_hits: Vec::with_capacity(MAX_VISIBLE_RESULTS),
                    visible: false,
                };
                rebuild_filter(&mut inner);
                *cell.borrow_mut() = Some(inner);
            });

            Ok(Self { hwnd })
        }
    }

    pub fn update_config(&self, config: &AppConfig) {
        let mut need_style = false;
        let mut is_vis = false;
        LAUNCHER_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    if inner.config.theme != config.theme
                        || inner.config.use_acrylic != config.use_acrylic
                    {
                        need_style = true;
                    }
                    inner.config = config.clone();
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
        let currently_visible = LAUNCHER_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|i| i.visible))
                .unwrap_or(false)
        });
        if currently_visible {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn show(&self) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_launcher_rect(s);
        LAUNCHER_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.query.clear();
                    inner.selected = 0;
                    inner.visible = true;
                    rebuild_filter(inner);
                }
            }
        });
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, Default::default());
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&self) {
        LAUNCHER_STATE.with(|cell| {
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
        LAUNCHER_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn compute_launcher_rect(scale: f32) -> (i32, i32, i32, i32) {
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

    let w = (560.0 * scale).round() as i32;
    let h = (420.0 * scale).round() as i32;
    let x = work.left + ((work.right - work.left) - w) / 2;
    let y = work.top + ((work.bottom - work.top) - h) / 3;
    (x, y, w, h)
}

fn build_index() -> Vec<LauncherEntry> {
    let mut entries = Vec::new();

    let commands: [(&str, usize, isize, &'static str); 7] = [
        (">settings", CMD_OPEN_SETTINGS, 0, "Open rustbar visual Settings window"),
        (">theme", CMD_CYCLE_THEME, 0, "Cycle theme (or >theme glass/mono/cyber/pastel)"),
        (">pos", CMD_CYCLE_POSITION, 0, "Cycle position (or >pos pill/slim/dock/taskbar)"),
        (">widget", CMD_TOGGLE_WIDGET, 0, "Toggle desktop widget"),
        (">borders", CMD_TOGGLE_BORDERS, 0, "Toggle active window borders"),
        (">game", CMD_TOGGLE_GAME_MODE, 0, "Toggle Game Mode + FPS HUD"),
        (">quit", CMD_QUIT, 0, "Exit rustbar cleanly"),
    ];

    for (name, cmd_id, lparam, desc) in commands {
        entries.push(LauncherEntry {
            name: name.to_string(),
            name_lower: name.to_ascii_lowercase(),
            kind: EntryKind::Command {
                cmd_id,
                lparam,
                desc,
            },
        });
    }

    let mut seen = HashSet::new();
    let mut roots = Vec::new();
    if let Ok(pd) = std::env::var("PROGRAMDATA") {
        roots.push(PathBuf::from(pd).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }

    let mut apps = Vec::new();
    for root in roots {
        scan_dir_recursive(&root, &mut seen, &mut apps, 0);
    }
    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    entries.extend(apps);
    entries
}

fn scan_dir_recursive(
    dir: &Path,
    seen: &mut HashSet<String>,
    out: &mut Vec<LauncherEntry>,
    depth: usize,
) {
    if depth > 4 {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir_recursive(&path, seen, out, depth + 1);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("lnk") && !ext.eq_ignore_ascii_case("exe") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = stem.to_ascii_lowercase();
        if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
            continue;
        }
        if seen.insert(lower.clone()) {
            out.push(LauncherEntry {
                name: stem.to_string(),
                name_lower: lower,
                kind: EntryKind::App(path),
            });
        }
    }
}

fn score_match(haystack: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    if haystack == needle {
        return Some(1000);
    }
    if haystack.starts_with(needle) {
        return Some(800 - (haystack.len() as i32).min(200));
    }
    if let Some(pos) = haystack.find(needle) {
        let bonus = if pos == 0 || haystack.as_bytes()[pos - 1] == b' ' {
            100
        } else {
            0
        };
        return Some(500 + bonus - (pos as i32).min(200));
    }
    let mut n_chars = needle.chars();
    let mut current = n_chars.next()?;
    let mut matched = 0i32;
    for ch in haystack.chars() {
        if ch == current {
            matched += 1;
            match n_chars.next() {
                Some(next) => current = next,
                None => return Some(200 + matched - (haystack.len() as i32).min(100)),
            }
        }
    }
    None
}

fn rebuild_filter(inner: &mut LauncherInner) {
    let q = inner.query.trim().to_ascii_lowercase();
    let command_mode = q.starts_with('>');
    let cmd_token = if command_mode {
        q.split_whitespace().next().unwrap_or("")
    } else {
        q.as_str()
    };

    let mut scored: Vec<(i32, usize)> = Vec::new();
    for (idx, entry) in inner.entries.iter().enumerate() {
        let is_cmd = matches!(entry.kind, EntryKind::Command { .. });
        if command_mode && !is_cmd {
            continue;
        }
        if !command_mode && q.is_empty() && is_cmd {
            continue;
        }
        if let Some(sc) = score_match(&entry.name_lower, cmd_token) {
            scored.push((sc, idx));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    inner.filtered = scored
        .into_iter()
        .take(MAX_VISIBLE_RESULTS)
        .map(|(_, i)| i)
        .collect();

    if inner.filtered.is_empty() {
        inner.selected = 0;
    } else if inner.selected >= inner.filtered.len() {
        inner.selected = inner.filtered.len() - 1;
    }
}

fn execute_selected(inner: &mut LauncherInner) {
    let q_trim = inner.query.trim().to_string();

    if q_trim.starts_with('>') {
        let mut parts = q_trim.splitn(2, char::is_whitespace);
        let head = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();
        if head == ">theme" && !arg.is_empty() {
            if let Some(t) = ThemeKind::from_str_loose(arg) {
                let idx = match t {
                    ThemeKind::FrostedGlass => 0,
                    ThemeKind::MinimalistMono => 1,
                    ThemeKind::TerminalCyber => 2,
                    ThemeKind::CozyPastel => 3,
                };
                let ctrl = inner.controller_hwnd;
                inner.visible = false;
                unsafe {
                    let _ = ShowWindow(inner.hwnd, SW_HIDE);
                    let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_SET_THEME), LPARAM(idx));
                }
                return;
            }
        }
        if head == ">pos" && !arg.is_empty() {
            if let Some(p) = BarPosition::from_str_loose(arg) {
                let idx = match p {
                    BarPosition::TopPill => 0,
                    BarPosition::TopSlim => 1,
                    BarPosition::BottomDock => 2,
                    BarPosition::BottomSlim => 3,
                };
                let ctrl = inner.controller_hwnd;
                inner.visible = false;
                unsafe {
                    let _ = ShowWindow(inner.hwnd, SW_HIDE);
                    let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_SET_POSITION), LPARAM(idx));
                }
                return;
            }
        }
    }

    let Some(&entry_idx) = inner.filtered.get(inner.selected) else {
        return;
    };
    let Some(entry) = inner.entries.get(entry_idx).cloned() else {
        return;
    };

    let ctrl = inner.controller_hwnd;
    let hwnd = inner.hwnd;
    inner.visible = false;
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }

    match entry.kind {
        EntryKind::Command { cmd_id, lparam, .. } => unsafe {
            let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(cmd_id), LPARAM(lparam));
        },
        EntryKind::App(path) => {
            let path_str = path.to_string_lossy();
            let wide: Vec<u16> = path_str.encode_utf16().chain(Some(0)).collect();
            unsafe {
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            }
        }
    }
}

fn paint_launcher(inner: &mut LauncherInner) {
    let Some(surface) = inner.surface.as_mut() else {
        return;
    };

    let w = surface.width();
    let h = surface.height();
    let s = surface.dpi_scale();
    let theme = theme_for_config(&inner.config);
    let radius = (theme.corner_radius * s).clamp(6.0, 20.0);

    inner.row_hits.clear();

    surface.begin_draw();
    surface.clear(theme.bg);
    surface.stroke_rounded_rect(0.0, 0.0, w, h, radius, 1.5 * s, theme.accent);

    let pad = 16.0 * s;
    let content_w = (w - pad * 2.0).max(20.0);

    let input_y = 16.0 * s;
    let input_h = 44.0 * s;
    let input_r = (theme.corner_radius * 0.7 * s).min(input_h * 0.5);
    surface.fill_rounded_rect(pad, input_y, content_w, input_h, input_r, theme.surface);
    surface.stroke_rounded_rect(pad, input_y, content_w, input_h, input_r, 1.0, theme.border);

    let prompt_text = if inner.query.is_empty() {
        "Search apps or type >settings, >theme, >pos, >game, >quit..."
    } else {
        inner.query.as_str()
    };
    let prompt_color = if inner.query.is_empty() {
        theme.text_muted
    } else {
        theme.text
    };
    let display_query = if inner.query.is_empty() {
        prompt_text.to_string()
    } else {
        format!("{}|", prompt_text)
    };
    surface.draw_text(
        &display_query,
        pad + 14.0 * s,
        input_y,
        content_w - 28.0 * s,
        input_h,
        theme.font_family,
        15.0 * s,
        !inner.query.is_empty(),
        prompt_color,
        TextAlign::Left,
    );

    let list_y = input_y + input_h + 12.0 * s;
    let row_h = 38.0 * s;
    let row_gap = 4.0 * s;
    let row_r = (theme.corner_radius * 0.55 * s).min(row_h * 0.5);

    if inner.filtered.is_empty() {
        surface.draw_text(
            "No matching apps or commands",
            pad,
            list_y + 20.0 * s,
            content_w,
            30.0 * s,
            theme.font_family,
            13.0 * s,
            false,
            theme.text_muted,
            TextAlign::Center,
        );
    } else {
        for (row_idx, &entry_idx) in inner.filtered.iter().enumerate() {
            let entry = &inner.entries[entry_idx];
            let ry = list_y + (row_idx as f32) * (row_h + row_gap);
            if ry + row_h > h - 28.0 * s {
                break;
            }
            let is_sel = row_idx == inner.selected;
            if is_sel {
                surface.fill_rounded_rect(pad, ry, content_w, row_h, row_r, theme.accent);
            } else {
                surface.fill_rounded_rect(pad, ry, content_w, row_h, row_r, theme.surface);
            }

            let fg = if is_sel { theme.bg } else { theme.text };
            let sub_fg = if is_sel { theme.bg } else { theme.text_muted };

            let (badge, subtitle) = match &entry.kind {
                EntryKind::Command { desc, .. } => ("CMD", *desc),
                EntryKind::App(_) => ("APP", ""),
            };

            let badge_w = 46.0 * s;
            surface.draw_text(
                &entry.name,
                pad + 12.0 * s,
                ry,
                content_w - badge_w - 28.0 * s,
                row_h,
                theme.font_family,
                13.5 * s,
                is_sel,
                fg,
                TextAlign::Left,
            );

            if !subtitle.is_empty() {
                surface.draw_text(
                    subtitle,
                    pad + 115.0 * s,
                    ry,
                    content_w - 125.0 * s - badge_w,
                    row_h,
                    theme.font_family,
                    11.0 * s,
                    false,
                    sub_fg,
                    TextAlign::Left,
                );
            }

            surface.draw_text(
                badge,
                pad + content_w - badge_w - 10.0 * s,
                ry,
                badge_w,
                row_h,
                theme.font_family,
                10.5 * s,
                true,
                sub_fg,
                TextAlign::Right,
            );

            inner
                .row_hits
                .push(HitRect::new(row_idx as u32, pad, ry, content_w, row_h));
        }
    }

    surface.draw_text(
        "Enter: Launch   •   Up/Down: Navigate   •   Esc: Close   •   >settings: Customize",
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
}

#[inline]
fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

unsafe extern "system" fn launcher_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            if state == WA_INACTIVE {
                LAUNCHER_STATE.with(|cell| {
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
                LAUNCHER_STATE.with(|cell| {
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
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let mut repaint = false;
            if vk == VK_ESCAPE.0 {
                LAUNCHER_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            inner.visible = false;
                        }
                    }
                });
                let _ = ShowWindow(hwnd, SW_HIDE);
                return LRESULT(0);
            } else if vk == VK_UP.0 {
                LAUNCHER_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            if !inner.filtered.is_empty() {
                                inner.selected = if inner.selected == 0 {
                                    inner.filtered.len() - 1
                                } else {
                                    inner.selected - 1
                                };
                                repaint = true;
                            }
                        }
                    }
                });
            } else if vk == VK_DOWN.0 {
                LAUNCHER_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            if !inner.filtered.is_empty() {
                                inner.selected = (inner.selected + 1) % inner.filtered.len();
                                repaint = true;
                            }
                        }
                    }
                });
            } else if vk == VK_RETURN.0 {
                LAUNCHER_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(inner) = guard.as_mut() {
                            execute_selected(inner);
                        }
                    }
                });
                return LRESULT(0);
            } else if vk == VK_BACK.0 {
                return LRESULT(0);
            }
            if repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let ch_u32 = wparam.0 as u32;
            let mut repaint = false;
            LAUNCHER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if ch_u32 == 0x08 {
                            if inner.query.pop().is_some() {
                                inner.selected = 0;
                                rebuild_filter(inner);
                                repaint = true;
                            }
                        } else if let Some(ch) = char::from_u32(ch_u32) {
                            if !ch.is_control() && inner.query.len() < 80 {
                                inner.query.push(ch);
                                inner.selected = 0;
                                rebuild_filter(inner);
                                repaint = true;
                            }
                        }
                    }
                }
            });
            if repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (px, py) = lparam_xy(lparam);
            let mut repaint = false;
            LAUNCHER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if let Some(hit) = inner.row_hits.iter().find(|r| r.contains(px, py)) {
                            let idx = hit.id as usize;
                            if inner.selected != idx && idx < inner.filtered.len() {
                                inner.selected = idx;
                                repaint = true;
                            }
                        }
                    }
                }
            });
            if repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = lparam_xy(lparam);
            LAUNCHER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if let Some(hit) = inner.row_hits.iter().find(|r| r.contains(px, py)) {
                            let idx = hit.id as usize;
                            if idx < inner.filtered.len() {
                                inner.selected = idx;
                                execute_selected(inner);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            LAUNCHER_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(inner) = guard.as_mut() {
                        if inner.visible {
                            paint_launcher(inner);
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
