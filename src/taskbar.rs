use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_HIDE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_APP, WS_CHILD, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

const MAX_OPEN_APPS: usize = 12;
const MAX_TITLE_CHARS: usize = 28;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "rustbar";

#[derive(Debug, Clone)]
pub struct OpenApp {
    pub hwnd: HWND,
    pub title: String,
    #[allow(dead_code)]
    pub exe_name: String,
    pub is_active: bool,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub modified_secs: u64,
}

/// Returns the executable filename (e.g. `"Code.exe"`) for a process ID using
/// `PROCESS_QUERY_LIMITED_INFORMATION`, or an empty string if unavailable.
pub fn process_exe_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    }
}

struct EnumState {
    self_pid: u32,
    fg_hwnd: HWND,
    apps: Vec<OpenApp>,
}

/// Enumerates visible top-level application windows suitable for a taskbar strip.
/// Skips invisible, child, tool, owned non-app, cloaked UWP, empty-title, desktop/shell,
/// and `self_pid` windows. Capped at `MAX_OPEN_APPS` (12) entries.
pub fn enumerate_open_windows(self_pid: u32) -> Vec<OpenApp> {
    let fg_hwnd = unsafe { GetForegroundWindow() };
    let mut state = EnumState {
        self_pid,
        fg_hwnd,
        apps: Vec::with_capacity(MAX_OPEN_APPS),
    };

    let lparam = LPARAM(&mut state as *mut EnumState as isize);
    let _ = unsafe { EnumWindows(Some(enum_window_proc), lparam) };
    state.apps
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);
    if state.apps.len() >= MAX_OPEN_APPS {
        return BOOL(0);
    }

    let Some(pid) = taskbar_window_pid(hwnd, state.self_pid) else {
        return BOOL(1);
    };

    let mut title_buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut title_buf);
    if len <= 0 {
        return BOOL(1);
    }

    let raw_title = String::from_utf16_lossy(&title_buf[..len as usize]);
    let title = clean_and_truncate_title(&raw_title, MAX_TITLE_CHARS);
    if title.is_empty() {
        return BOOL(1);
    }

    let exe_name = process_exe_name(pid);
    let is_minimized = IsIconic(hwnd).as_bool();
    let is_active = hwnd == state.fg_hwnd && !is_minimized;

    state.apps.push(OpenApp {
        hwnd,
        title,
        exe_name,
        is_active,
        is_minimized,
    });

    BOOL(1)
}

unsafe fn taskbar_window_pid(hwnd: HWND, self_pid: u32) -> Option<u32> {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
        return None;
    }

    // Skip rustbar's own windows.
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == self_pid {
        return None;
    }

    // Skip child windows and tool windows.
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    if (style & WS_CHILD.0) != 0 {
        return None;
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return None;
    }

    // Skip owned windows unless explicitly marked WS_EX_APPWINDOW.
    let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
    if !is_app_window {
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.0.is_null() {
                return None;
            }
        }
    }

    // Skip cloaked UWP / virtual-desktop windows.
    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    );
    if hr.is_ok() && cloaked != 0 {
        return None;
    }

    // Skip desktop and Windows shell surfaces.
    let mut class_buf = [0u16; 128];
    let class_len = GetClassNameW(hwnd, &mut class_buf);
    if class_len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
        if is_shell_or_desktop_class(&class_name) {
            return None;
        }
    }

    Some(pid)
}

fn is_shell_or_desktop_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Windows.UI.Core.CoreWindow"
            | "ApplicationManager_DesktopShellWindow"
            | "MultitaskingViewFrame"
            | "TaskListThumbnailWnd"
            | "XamlExplorerHostIslandWindow"
    )
}

fn clean_and_truncate_title(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    let mut iter = cleaned.chars();
    let taken: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        let trimmed = taken.trim_end();
        format!("{trimmed}…")
    } else {
        taken
    }
}

/// Focuses, restores, or minimizes a taskbar window:
/// - If currently foreground and not minimized -> minimizes (`SW_MINIMIZE`).
/// - If minimized -> restores (`SW_RESTORE`) and brings to foreground (`SetForegroundWindow`).
/// - Otherwise -> brings to foreground (`SetForegroundWindow`).
pub fn activate_or_toggle_window(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }

    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }

        let is_min = IsIconic(hwnd).as_bool();
        let is_fg = GetForegroundWindow() == hwnd;

        if is_fg && !is_min {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        } else if is_min {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        } else {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Resolves a known user folder name (`"Downloads"`, `"Documents"`, `"Desktop"`,
/// `"Pictures"`, `"Videos"`, `"Music"`) under `%USERPROFILE%`, or accepts an
/// explicit directory path.
pub fn resolve_known_folder(name_or_path: &str) -> Option<PathBuf> {
    let trimmed = name_or_path.trim();
    if trimmed.is_empty() {
        return None;
    }

    let known_sub = match trimmed.to_ascii_lowercase().as_str() {
        "downloads" => Some("Downloads"),
        "documents" => Some("Documents"),
        "desktop" => Some("Desktop"),
        "pictures" => Some("Pictures"),
        "videos" => Some("Videos"),
        "music" => Some("Music"),
        _ => None,
    };

    if let Some(sub) = known_sub {
        let profile = std::env::var_os("USERPROFILE")?;
        let candidate = PathBuf::from(profile).join(sub);
        return candidate.is_dir().then_some(candidate);
    }

    let explicit = PathBuf::from(trimmed);
    explicit.is_dir().then_some(explicit)
}

/// Lists entries inside `path` for Folder Stacks popups.
/// - When `sort_by_date` is `true`, sorts newest `modified_secs` first (tie-breaking A–Z).
/// - When `sort_by_date` is `false`, sorts directories first then A–Z (case-insensitive).
/// Skips `desktop.ini` and `.DS_Store`, and truncates to `limit`.
pub fn list_folder_entries(path: &Path, sort_by_date: bool, limit: usize) -> Vec<FolderEntry> {
    if limit == 0 {
        return Vec::new();
    }
    let Ok(read_dir) = std::fs::read_dir(path) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("desktop.ini") || name == ".DS_Store" {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        entries.push(FolderEntry {
            name,
            path: entry.path().to_string_lossy().into_owned(),
            is_dir,
            modified_secs,
        });
    }

    sort_folder_entries(&mut entries, sort_by_date);
    entries.truncate(limit);
    entries
}

fn sort_folder_entries(entries: &mut [FolderEntry], sort_by_date: bool) {
    if sort_by_date {
        entries.sort_by(|a, b| {
            b.modified_secs
                .cmp(&a.modified_secs)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    } else {
        entries.sort_by(|a, b| {
            (!a.is_dir)
                .cmp(&(!b.is_dir))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
}

/// Safely hides or shows the native Windows taskbar (`Shell_TrayWnd` and any
/// `Shell_SecondaryTrayWnd` on multi-monitor setups). Always restores visibility on `Drop`.
pub struct TaskbarController {
    hidden: bool,
}

impl Default for TaskbarController {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskbarController {
    pub fn new() -> Self {
        Self { hidden: false }
    }

    pub fn set_hidden(&mut self, hide: bool) {
        if self.hidden == hide {
            return;
        }
        set_native_taskbars_visible(!hide);
        self.hidden = hide;
    }

    #[allow(dead_code)]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Always restores the native Windows taskbar if it was hidden.
    pub fn restore(&mut self) {
        if self.hidden {
            set_native_taskbars_visible(true);
            self.hidden = false;
        }
    }
}

impl Drop for TaskbarController {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Callback message ID passed to `SHAppBarMessage(ABM_NEW)` on Windows 11.
pub const WM_APPBAR_CALLBACK: u32 = WM_APP + 50;

/// Manages Win32 Desktop AppBar work-area reservation (`SHAppBarMessage`) so maximized
/// windows sit cleanly below/above `rustbar` without getting covered. Always unregisters
/// (`ABM_REMOVE`) on `Drop`.
pub struct AppBarController {
    registered_hwnd: Option<HWND>,
    last_edge: Option<(bool, (i32, i32, i32, i32), i32)>,
    last_reserved: Option<(i32, i32, i32, i32)>,
}

impl Default for AppBarController {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBarController {
    pub fn new() -> Self {
        Self {
            registered_hwnd: None,
            last_edge: None,
            last_reserved: None,
        }
    }

    /// Registers/updates the AppBar reserved edge on `monitor_rect` (`(left, top, right, bottom)`).
    /// Returns the exact reserved screen `RECT` `(left, top, right, bottom)` when active,
    /// or `None` when disabled/unregistered.
    pub fn update(
        &mut self,
        hwnd: HWND,
        enabled: bool,
        is_top: bool,
        monitor_rect: (i32, i32, i32, i32),
        reserve_px: i32,
    ) -> Option<(i32, i32, i32, i32)> {
        if !enabled || hwnd.0.is_null() || reserve_px <= 0 {
            self.unregister();
            return None;
        }

        if let Some(prev) = self.registered_hwnd {
            if prev != hwnd {
                self.unregister();
            }
        }

        if self.registered_hwnd.is_none() {
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: WM_APPBAR_CALLBACK,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_NEW, &mut abd);
            }
            self.registered_hwnd = Some(hwnd);
            self.last_edge = None;
            self.last_reserved = None;
        }

        let desired = (is_top, monitor_rect, reserve_px);
        if self.last_edge == Some(desired) {
            return self.last_reserved;
        }

        let (mon_l, mon_t, mon_r, mon_b) = monitor_rect;
        let rc = if is_top {
            RECT {
                left: mon_l,
                top: mon_t,
                right: mon_r,
                bottom: mon_t + reserve_px,
            }
        } else {
            RECT {
                left: mon_l,
                top: mon_b - reserve_px,
                right: mon_r,
                bottom: mon_b,
            }
        };

        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_APPBAR_CALLBACK,
            uEdge: if is_top { ABE_TOP } else { ABE_BOTTOM },
            rc,
            ..Default::default()
        };

        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            if is_top {
                abd.rc.bottom = abd.rc.top + reserve_px;
            } else {
                abd.rc.top = abd.rc.bottom - reserve_px;
            }
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }

        let reserved = (abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
        self.last_edge = Some(desired);
        self.last_reserved = Some(reserved);
        Some(reserved)
    }

    pub fn unregister(&mut self) {
        if let Some(hwnd) = self.registered_hwnd.take() {
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
        }
        self.last_edge = None;
        self.last_reserved = None;
    }
}

impl Drop for AppBarController {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// Returns `true` when the mouse cursor is within `trigger_px` of the top or bottom
/// edge of `monitor_rect` (`(left, top, right, bottom)`), used for optional `auto_hide_bar`.
pub fn is_cursor_near_bar_edge(
    monitor_rect: (i32, i32, i32, i32),
    is_top: bool,
    trigger_px: i32,
) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    point_near_bar_edge(pt.x, pt.y, monitor_rect, is_top, trigger_px)
}

pub(crate) fn point_near_bar_edge(
    px: i32,
    py: i32,
    monitor_rect: (i32, i32, i32, i32),
    is_top: bool,
    trigger_px: i32,
) -> bool {
    let (mon_l, mon_t, mon_r, mon_b) = monitor_rect;
    if px < mon_l || px > mon_r {
        return false;
    }
    let band = trigger_px.max(1);
    if is_top {
        py >= mon_t && py <= mon_t + band
    } else {
        py <= mon_b && py >= mon_b - band
    }
}

fn set_native_taskbars_visible(visible: bool) {
    let cmd = if visible { SW_SHOW } else { SW_HIDE };
    unsafe {
        if let Ok(primary) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            if !primary.0.is_null() {
                let _ = ShowWindow(primary, cmd);
            }
        }

        let mut after = HWND::default();
        while let Ok(secondary) =
            FindWindowExW(HWND::default(), after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null())
        {
            if secondary.0.is_null() {
                break;
            }
            let _ = ShowWindow(secondary, cmd);
            after = secondary;
        }
    }
}

/// Enables or disables launching `rustbar` at Windows user sign-in via
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (value `"rustbar"`).
/// Uses `reg.exe` with `CREATE_NO_WINDOW` so no console window flashes and no
/// extra registry crate feature is required.
pub fn set_run_at_startup(enabled: bool) -> bool {
    if enabled {
        let Ok(exe_path) = std::env::current_exe() else {
            return false;
        };
        let quoted = format!("\"{}\"", exe_path.display());
        Command::new("reg.exe")
            .args([
                "add",
                RUN_KEY,
                "/v",
                RUN_VALUE_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &quoted,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        let deleted = Command::new("reg.exe")
            .args(["delete", RUN_KEY, "/v", RUN_VALUE_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        if deleted {
            return true;
        }

        // Treat already-absent startup entry as success.
        let still_exists = Command::new("reg.exe")
            .args(["query", RUN_KEY, "/v", RUN_VALUE_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        !still_exists
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, is_dir: bool, modified_secs: u64) -> FolderEntry {
        FolderEntry {
            name: name.to_string(),
            path: format!("C:\\test\\{name}"),
            is_dir,
            modified_secs,
        }
    }

    #[test]
    fn sort_folder_entries_by_date_puts_newest_first() {
        let mut items = vec![
            mk("old.txt", false, 100),
            mk("newest.pdf", false, 500),
            mk("mid_dir", true, 300),
            mk("same_b.txt", false, 300),
            mk("same_a.txt", false, 300),
        ];
        sort_folder_entries(&mut items, true);
        let names: Vec<&str> = items.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["newest.pdf", "mid_dir", "same_a.txt", "same_b.txt", "old.txt"]
        );
    }

    #[test]
    fn sort_folder_entries_alphabetical_puts_dirs_first() {
        let mut items = vec![
            mk("zebra.txt", false, 999),
            mk("alpha.txt", false, 10),
            mk("BetaDir", true, 50),
            mk("alphaDir", true, 1),
        ];
        sort_folder_entries(&mut items, false);
        let names: Vec<&str> = items.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["alphaDir", "BetaDir", "alpha.txt", "zebra.txt"]);
    }

    #[test]
    fn list_folder_entries_filters_desktop_ini_and_respects_limit() {
        let dir = std::env::temp_dir().join(format!(
            "rustbar_folder_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
        std::fs::write(dir.join("b_file.txt"), b"b").unwrap();
        std::fs::write(dir.join("a_file.txt"), b"a").unwrap();
        std::fs::create_dir_all(dir.join("z_dir")).unwrap();

        let alpha = list_folder_entries(&dir, false, 2);
        assert_eq!(alpha.len(), 2);
        assert_eq!(alpha[0].name, "z_dir");
        assert!(alpha[0].is_dir);
        assert_eq!(alpha[1].name, "a_file.txt");

        let all = list_folder_entries(&dir, true, 10);
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|e| !e.name.eq_ignore_ascii_case("desktop.ini")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn point_near_bar_edge_detects_top_and_bottom() {
        let mon = (0, 0, 1920, 1200);
        assert!(point_near_bar_edge(500, 0, mon, true, 6));
        assert!(point_near_bar_edge(500, 6, mon, true, 6));
        assert!(!point_near_bar_edge(500, 20, mon, true, 6));
        assert!(!point_near_bar_edge(-10, 2, mon, true, 6));

        assert!(point_near_bar_edge(960, 1200, mon, false, 6));
        assert!(point_near_bar_edge(960, 1194, mon, false, 6));
        assert!(!point_near_bar_edge(960, 1180, mon, false, 6));
    }
}
