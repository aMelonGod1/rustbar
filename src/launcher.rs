use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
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
    CMD_CYCLE_POSITION, CMD_CYCLE_THEME, CMD_EXPORT_PRESET, CMD_IMPORT_PRESET, CMD_OPEN_CLIPBOARD,
    CMD_OPEN_SETTINGS, CMD_QUIT, CMD_SET_POSITION, CMD_SET_THEME, CMD_SNAP_ZONE,
    CMD_START_COLOR_PICKER, CMD_TOAST_MESSAGE, CMD_TOGGLE_ALWAYS_ON_TOP, CMD_TOGGLE_BORDERS,
    CMD_TOGGLE_GAME_MODE, CMD_TOGGLE_WIDGET, WM_APP_CMD,
};
use crate::calc::evaluate_query;
use crate::clipboard::ClipboardHistory;
use crate::config::{AppConfig, BarPosition, ThemeKind};
use crate::frecency::{fuzzy_score, search_files_fast, FrecencyStore};
use crate::render::{
    apply_window_style, get_window_dpi_scale, D2dFactories, D2dSurface, HitRect, TextAlign,
};
use crate::telemetry::enumerate_monitors;
use crate::theme::theme_for_config;

const MAX_VISIBLE_RESULTS: usize = 8;

#[derive(Clone)]
enum ResultItem {
    Calc {
        display: String,
        copy_value: String,
    },
    Clip {
        preview: String,
        full_text: String,
    },
    File {
        name: String,
        path: String,
    },
    Command {
        name: String,
        desc: &'static str,
        cmd_id: usize,
        lparam: isize,
    },
    App {
        name: String,
        path: PathBuf,
    },
}

#[derive(Clone)]
struct StaticEntry {
    name: String,
    name_lower: String,
    is_cmd: bool,
    item: ResultItem,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LauncherMode {
    Normal,
    Clipboard,
}

struct LauncherInner {
    hwnd: HWND,
    controller_hwnd: HWND,
    surface: Option<D2dSurface>,
    config: AppConfig,
    mode: LauncherMode,
    query: String,
    entries: Vec<StaticEntry>,
    clipboard_snapshot: Vec<String>,
    results: Vec<ResultItem>,
    frecency: FrecencyStore,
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

            let (x, y, w, h) = compute_launcher_rect(config, 1.0);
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
            let (rx, ry, rw, rh) = compute_launcher_rect(config, s);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, rx, ry, rw, rh, Default::default());

            let colors = theme_for_config(config);
            apply_window_style(hwnd, true, colors.use_acrylic);

            let surface =
                D2dSurface::with_factories(hwnd, rw.max(1) as u32, rh.max(1) as u32, factories).ok();

            let entries = build_index();
            let frecency = FrecencyStore::load();

            LAUNCHER_STATE.with(|cell| {
                let mut inner = LauncherInner {
                    hwnd,
                    controller_hwnd,
                    surface,
                    config: config.clone(),
                    mode: LauncherMode::Normal,
                    query: String::new(),
                    entries,
                    clipboard_snapshot: Vec::new(),
                    results: Vec::new(),
                    frecency,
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

    pub fn toggle(&self, config: &AppConfig) {
        let currently_visible = LAUNCHER_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|i| i.visible && i.mode == LauncherMode::Normal))
                .unwrap_or(false)
        });
        if currently_visible {
            self.hide();
        } else {
            self.show_mode(config, LauncherMode::Normal, &[]);
        }
    }

    pub fn show_clipboard(&self, config: &AppConfig, items: &[String]) {
        self.show_mode(config, LauncherMode::Clipboard, items);
    }

    fn show_mode(&self, config: &AppConfig, mode: LauncherMode, clip_items: &[String]) {
        let s = get_window_dpi_scale(self.hwnd);
        let (x, y, w, h) = compute_launcher_rect(config, s);
        LAUNCHER_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(inner) = guard.as_mut() {
                    inner.config = config.clone();
                    inner.mode = mode;
                    inner.clipboard_snapshot = clip_items.to_vec();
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

fn compute_launcher_rect(config: &AppConfig, scale: f32) -> (i32, i32, i32, i32) {
    let monitors = enumerate_monitors();
    let mon = monitors
        .get(config.target_monitor)
        .or_else(|| monitors.first())
        .cloned();
    let (wl, wt, wr, wb) = match mon {
        Some(m) => (m.work_left, m.work_top, m.work_right, m.work_bottom),
        None => (0, 0, 1920, 1040),
    };

    let w = (580.0 * scale).round() as i32;
    let h = (430.0 * scale).round() as i32;
    let x = wl + ((wr - wl) - w) / 2;
    let y = wt + ((wb - wt) - h) / 3;
    (x, y, w, h)
}

fn build_index() -> Vec<StaticEntry> {
    let mut entries = Vec::new();

    let commands: [(&str, usize, isize, &'static str); 16] = [
        (">settings", CMD_OPEN_SETTINGS, 0, "Open rustbar visual Settings UI"),
        (">clip", CMD_OPEN_CLIPBOARD, 0, "Open Clipboard History (Ctrl+Shift+V)"),
        (">color", CMD_START_COLOR_PICKER, 0, "Pick screen color (Ctrl+Shift+C)"),
        (">top", CMD_TOGGLE_ALWAYS_ON_TOP, 0, "Toggle Always-on-Top (Ctrl+Win+T)"),
        (">snap left", CMD_SNAP_ZONE, 0, "Snap active window to Left Half"),
        (">snap right", CMD_SNAP_ZONE, 1, "Snap active window to Right Half"),
        (">snap center", CMD_SNAP_ZONE, 8, "Snap active window to Center Focus"),
        (">snap max", CMD_SNAP_ZONE, 9, "Maximize active window cleanly"),
        (">theme", CMD_CYCLE_THEME, 0, "Cycle theme (or >theme mocha/tokyo/cyber)"),
        (">pos", CMD_CYCLE_POSITION, 0, "Cycle position (or >pos pill/slim/dock/taskbar)"),
        (">widget", CMD_TOGGLE_WIDGET, 0, "Toggle floating desktop widget"),
        (">borders", CMD_TOGGLE_BORDERS, 0, "Toggle Win11 active window borders"),
        (">game", CMD_TOGGLE_GAME_MODE, 0, "Toggle Game Mode + FPS HUD"),
        (">export", CMD_EXPORT_PRESET, 0, "Export config preset JSON to clipboard"),
        (">import", CMD_IMPORT_PRESET, 0, "Import config preset JSON from clipboard"),
        (">quit", CMD_QUIT, 0, "Exit rustbar cleanly"),
    ];

    for (name, cmd_id, lparam, desc) in commands {
        entries.push(StaticEntry {
            name: name.to_string(),
            name_lower: name.to_ascii_lowercase(),
            is_cmd: true,
            item: ResultItem::Command {
                name: name.to_string(),
                desc,
                cmd_id,
                lparam,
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
    out: &mut Vec<StaticEntry>,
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
            out.push(StaticEntry {
                name: stem.to_string(),
                name_lower: lower,
                is_cmd: false,
                item: ResultItem::App {
                    name: stem.to_string(),
                    path,
                },
            });
        }
    }
}

fn rebuild_filter(inner: &mut LauncherInner) {
    inner.results.clear();
    let q_raw = inner.query.trim();
    let q_lower = q_raw.to_ascii_lowercase();

    // 1. Clipboard History Mode
    if inner.mode == LauncherMode::Clipboard {
        for text in &inner.clipboard_snapshot {
            if !q_lower.is_empty() && !text.to_ascii_lowercase().contains(&q_lower) {
                continue;
            }
            let single_line: String = text
                .chars()
                .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
                .take(96)
                .collect();
            inner.results.push(ResultItem::Clip {
                preview: single_line.trim().to_string(),
                full_text: text.clone(),
            });
            if inner.results.len() >= MAX_VISIBLE_RESULTS {
                break;
            }
        }
        clamp_selection(inner);
        return;
    }

    // 2. File Search Mode (`f <query>`)
    if let Some(file_q) = q_raw.strip_prefix("f ").or_else(|| q_raw.strip_prefix("F ")) {
        let fq = file_q.trim();
        if !fq.is_empty() {
            for m in search_files_fast(fq, MAX_VISIBLE_RESULTS) {
                inner.results.push(ResultItem::File {
                    name: m.name,
                    path: m.path,
                });
            }
            clamp_selection(inner);
            return;
        }
    }

    // 3. Inline Calculator & Unit Converter (always shown at index 0!)
    if let Some(calc) = evaluate_query(q_raw) {
        inner.results.push(ResultItem::Calc {
            display: calc.display,
            copy_value: calc.copy_value,
        });
    }

    // 4. Commands (`>`) or Fuzzy + Frecency App Search
    let command_mode = q_lower.starts_with('>');
    let match_token = if command_mode {
        q_lower.as_str()
    } else {
        q_lower.as_str()
    };

    let mut scored: Vec<(i32, usize)> = Vec::new();
    for (idx, entry) in inner.entries.iter().enumerate() {
        if command_mode && !entry.is_cmd {
            continue;
        }
        if !command_mode && q_lower.is_empty() && entry.is_cmd {
            continue;
        }
        if let Some(base_score) = fuzzy_score(match_token, &entry.name) {
            let frec = inner.frecency.score(&entry.name_lower) as i32;
            scored.push((base_score + frec * 6, idx));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let remaining = MAX_VISIBLE_RESULTS.saturating_sub(inner.results.len());
    for (_, idx) in scored.into_iter().take(remaining) {
        inner.results.push(inner.entries[idx].item.clone());
    }

    clamp_selection(inner);
}

fn clamp_selection(inner: &mut LauncherInner) {
    if inner.results.is_empty() {
        inner.selected = 0;
    } else if inner.selected >= inner.results.len() {
        inner.selected = inner.results.len() - 1;
    }
}

fn execute_selected(inner: &mut LauncherInner) {
    let q_trim = inner.query.trim().to_string();

    // Direct parameterized commands: `>theme <name>`, `>pos <name>`
    if inner.mode == LauncherMode::Normal && q_trim.starts_with('>') {
        let mut parts = q_trim.splitn(2, char::is_whitespace);
        let head = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();
        if head == ">theme" && !arg.is_empty() {
            if let Some(t) = ThemeKind::from_str_loose(arg) {
                if let Some(idx) = ThemeKind::ALL.iter().position(|&k| k == t) {
                    let ctrl = inner.controller_hwnd;
                    inner.visible = false;
                    unsafe {
                        let _ = ShowWindow(inner.hwnd, SW_HIDE);
                        let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_SET_THEME), LPARAM(idx as isize));
                    }
                    return;
                }
            }
        }
        if head == ">pos" && !arg.is_empty() {
            if let Some(p) = BarPosition::from_str_loose(arg) {
                if let Some(idx) = BarPosition::ALL.iter().position(|&k| k == p) {
                    let ctrl = inner.controller_hwnd;
                    inner.visible = false;
                    unsafe {
                        let _ = ShowWindow(inner.hwnd, SW_HIDE);
                        let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_SET_POSITION), LPARAM(idx as isize));
                    }
                    return;
                }
            }
        }
    }

    let Some(item) = inner.results.get(inner.selected).cloned() else {
        return;
    };

    let ctrl = inner.controller_hwnd;
    let hwnd = inner.hwnd;
    inner.visible = false;
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }

    match item {
        ResultItem::Calc { copy_value, .. } => {
            let _ = ClipboardHistory::copy_text(&copy_value);
            unsafe {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_TOAST_MESSAGE), LPARAM(1));
            }
        }
        ResultItem::Clip { full_text, .. } => {
            let _ = ClipboardHistory::copy_text(&full_text);
            unsafe {
                let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(CMD_TOAST_MESSAGE), LPARAM(2));
            }
        }
        ResultItem::File { path, .. } => {
            let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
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
        ResultItem::Command { cmd_id, lparam, .. } => unsafe {
            let _ = PostMessageW(ctrl, WM_APP_CMD, WPARAM(cmd_id), LPARAM(lparam));
        },
        ResultItem::App { name, path } => {
            inner.frecency.record_use(&name.to_ascii_lowercase());
            inner.frecency.save();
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

    let placeholder = match inner.mode {
        LauncherMode::Clipboard => "Filter clipboard history (Enter to copy)...",
        LauncherMode::Normal => "Apps, math (2+2, 10km to mi), f <file>, or >cmd...",
    };
    let prompt_color = if inner.query.is_empty() {
        theme.text_muted
    } else {
        theme.text
    };
    let display_query = if inner.query.is_empty() {
        placeholder.to_string()
    } else {
        format!("{}|", inner.query)
    };
    surface.draw_text(
        &display_query,
        pad + 14.0 * s,
        input_y,
        content_w - 28.0 * s,
        input_h,
        theme.font_family,
        14.5 * s,
        !inner.query.is_empty(),
        prompt_color,
        TextAlign::Left,
    );

    let list_y = input_y + input_h + 12.0 * s;
    let row_h = 38.0 * s;
    let row_gap = 4.0 * s;
    let row_r = (theme.corner_radius * 0.55 * s).min(row_h * 0.5);

    if inner.results.is_empty() {
        let empty_msg = match inner.mode {
            LauncherMode::Clipboard => "Clipboard history is empty",
            LauncherMode::Normal => "No matching apps, files, or commands",
        };
        surface.draw_text(
            empty_msg,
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
        for (row_idx, item) in inner.results.iter().enumerate() {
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

            let (title, subtitle, badge) = match item {
                ResultItem::Calc { display, .. } => (
                    format!("= {}", display),
                    "Enter to copy result".to_string(),
                    "CALC",
                ),
                ResultItem::Clip { preview, .. } => (preview.clone(), String::new(), "CLIP"),
                ResultItem::File { name, path } => (name.clone(), path.clone(), "FILE"),
                ResultItem::Command { name, desc, .. } => (name.clone(), (*desc).to_string(), "CMD"),
                ResultItem::App { name, .. } => (name.clone(), String::new(), "APP"),
            };

            let badge_w = 48.0 * s;
            if subtitle.is_empty() {
                surface.draw_text(
                    &title,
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
            } else {
                let title_w = 165.0 * s;
                surface.draw_text(
                    &title,
                    pad + 12.0 * s,
                    ry,
                    title_w,
                    row_h,
                    theme.font_family,
                    13.5 * s,
                    is_sel || matches!(item, ResultItem::Calc { .. }),
                    fg,
                    TextAlign::Left,
                );
                surface.draw_text(
                    &subtitle,
                    pad + title_w + 18.0 * s,
                    ry,
                    (content_w - title_w - badge_w - 30.0 * s).max(10.0),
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
        "Enter: Run/Copy   •   f <name>: Files   •   >cmd: Controls   •   Esc: Close",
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
                            if !inner.results.is_empty() {
                                inner.selected = if inner.selected == 0 {
                                    inner.results.len() - 1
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
                            if !inner.results.is_empty() {
                                inner.selected = (inner.selected + 1) % inner.results.len();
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
                            if !ch.is_control() && inner.query.len() < 96 {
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
                            if inner.selected != idx && idx < inner.results.len() {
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
                            if idx < inner.results.len() {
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
