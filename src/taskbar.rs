use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_HIDE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOW, WS_CHILD, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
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
    pub is_active: bool,
    pub is_minimized: bool,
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

    if !is_taskbar_window(hwnd, state.self_pid) {
        return BOOL(1);
    }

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

    let is_minimized = IsIconic(hwnd).as_bool();
    let is_active = hwnd == state.fg_hwnd && !is_minimized;

    state.apps.push(OpenApp {
        hwnd,
        title,
        is_active,
        is_minimized,
    });

    BOOL(1)
}

unsafe fn is_taskbar_window(hwnd: HWND, self_pid: u32) -> bool {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }

    // Skip rustbar's own windows.
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == self_pid {
        return false;
    }

    // Skip child windows and tool windows.
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    if (style & WS_CHILD.0) != 0 {
        return false;
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }

    // Skip owned windows unless explicitly marked WS_EX_APPWINDOW.
    let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
    if !is_app_window {
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.0.is_null() {
                return false;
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
        return false;
    }

    // Skip desktop and Windows shell surfaces.
    let mut class_buf = [0u16; 128];
    let class_len = GetClassNameW(hwnd, &mut class_buf);
    if class_len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
        if is_shell_or_desktop_class(&class_name) {
            return false;
        }
    }

    true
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
