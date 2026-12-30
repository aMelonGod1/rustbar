use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, GWL_EXSTYLE, GWL_STYLE, WS_CHILD, WS_EX_TOOLWINDOW,
};

/// Resets `DWMWA_BORDER_COLOR` back to the Windows 11 system default.
const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

pub struct BorderManager {
    active_colorref: u32,
    inactive_colorref: u32,
    enabled: bool,
    current_foreground: Option<HWND>,
    tracked_windows: HashSet<isize>,
    pinned_windows: HashMap<isize, u32>,
    exclusions: HashSet<String>,
    own_pid: u32,
}

impl BorderManager {
    pub fn new(active_colorref: u32, inactive_colorref: u32) -> Self {
        let own_pid = unsafe { GetCurrentProcessId() };
        Self {
            active_colorref,
            inactive_colorref,
            enabled: true,
            current_foreground: None,
            tracked_windows: HashSet::new(),
            pinned_windows: HashMap::new(),
            exclusions: HashSet::new(),
            own_pid,
        }
    }

    /// Sets case-insensitive executable filename exclusions (e.g. `["obs64.exe", "vlc.exe"]`).
    /// Any currently tracked windows matching an exclusion immediately have their default
    /// Win11 border restored.
    pub fn set_exclusions(&mut self, exclusions: Vec<String>) {
        self.exclusions = exclusions
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        if !self.enabled || self.exclusions.is_empty() {
            return;
        }

        let to_restore: Vec<isize> = self
            .tracked_windows
            .iter()
            .copied()
            .filter(|&raw| {
                if self.pinned_windows.contains_key(&raw) {
                    return false;
                }
                let hwnd = HWND(raw as *mut c_void);
                is_valid_window(hwnd) && self.is_hwnd_excluded(hwnd)
            })
            .collect();

        for raw in to_restore {
            let hwnd = HWND(raw as *mut c_void);
            set_border_color(hwnd, DWMWA_COLOR_DEFAULT);
            self.tracked_windows.remove(&raw);
            if self.current_foreground == Some(hwnd) {
                self.current_foreground = None;
            }
        }
    }

    /// Applies or clears a distinct highlight border for Always-on-Top pinned windows.
    pub fn set_pinned_highlight(&mut self, hwnd: HWND, pinned: bool, pin_colorref: u32) {
        if !is_valid_window(hwnd) {
            return;
        }
        let raw = hwnd.0 as isize;
        if pinned {
            self.pinned_windows.insert(raw, pin_colorref);
            self.tracked_windows.insert(raw);
            set_border_color(hwnd, pin_colorref);
        } else {
            self.pinned_windows.remove(&raw);
            if self.enabled && self.is_eligible_window(hwnd) {
                let color = if self.current_foreground == Some(hwnd) {
                    self.active_colorref
                } else {
                    self.inactive_colorref
                };
                set_border_color(hwnd, color);
            } else {
                set_border_color(hwnd, DWMWA_COLOR_DEFAULT);
                self.tracked_windows.remove(&raw);
            }
        }
    }

    /// Updates active and inactive `COLORREF` (`0x00BBGGRR`) border colors and
    /// reapplies them immediately to tracked windows if enabled.
    pub fn set_colors(&mut self, active_colorref: u32, inactive_colorref: u32) {
        self.active_colorref = active_colorref;
        self.inactive_colorref = inactive_colorref;

        if !self.enabled {
            return;
        }

        self.prune_dead_windows();
        let fg_raw = self.current_foreground.map(|h| h.0 as isize);
        for &raw in &self.tracked_windows {
            let hwnd = HWND(raw as *mut c_void);
            let color = if let Some(&pin_col) = self.pinned_windows.get(&raw) {
                pin_col
            } else if Some(raw) == fg_raw {
                self.active_colorref
            } else {
                self.inactive_colorref
            };
            set_border_color(hwnd, color);
        }
    }

    /// Enables or disables custom window borders.
    /// When disabled (e.g. in Game Mode), restores `DWMWA_COLOR_DEFAULT` on all
    /// tracked windows so borders do not run during gaming.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if !enabled {
            self.restore_all();
        } else {
            let fg = unsafe { GetForegroundWindow() };
            if !fg.0.is_null() {
                self.on_foreground_changed(fg);
            }
        }
    }

    /// Event-driven handler invoked from `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`.
    /// Updates the new foreground window to `active_colorref` and the previous
    /// foreground window to `inactive_colorref`, skipping desktop, shell, excluded,
    /// and `rustbar`'s own windows.
    pub fn on_foreground_changed(&mut self, hwnd: HWND) {
        if !self.enabled {
            return;
        }

        if let Some(prev) = self.current_foreground {
            let prev_raw = prev.0 as isize;
            if prev != hwnd && is_valid_window(prev) {
                let color = self
                    .pinned_windows
                    .get(&prev_raw)
                    .copied()
                    .unwrap_or(self.inactive_colorref);
                set_border_color(prev, color);
            }
        }

        let raw = hwnd.0 as isize;
        if let Some(&pin_col) = self.pinned_windows.get(&raw) {
            if is_valid_window(hwnd) {
                set_border_color(hwnd, pin_col);
                self.current_foreground = Some(hwnd);
            }
        } else if self.is_eligible_window(hwnd) {
            set_border_color(hwnd, self.active_colorref);
            self.tracked_windows.insert(raw);
            self.current_foreground = Some(hwnd);
        } else {
            self.current_foreground = None;
        }

        if self.tracked_windows.len() > 64 {
            self.prune_dead_windows();
        }
    }

    /// Restores `DWMWA_COLOR_DEFAULT` (`0xFFFFFFFF`) on all touched windows.
    pub fn restore_all(&mut self) {
        for raw in self.tracked_windows.drain() {
            let hwnd = HWND(raw as *mut c_void);
            if is_valid_window(hwnd) {
                set_border_color(hwnd, DWMWA_COLOR_DEFAULT);
            }
        }
        for (raw, _) in self.pinned_windows.drain() {
            let hwnd = HWND(raw as *mut c_void);
            if is_valid_window(hwnd) {
                set_border_color(hwnd, DWMWA_COLOR_DEFAULT);
            }
        }
        self.current_foreground = None;
    }

    fn prune_dead_windows(&mut self) {
        self.tracked_windows
            .retain(|&raw| is_valid_window(HWND(raw as *mut c_void)));
        self.pinned_windows
            .retain(|&raw, _| is_valid_window(HWND(raw as *mut c_void)));
    }

    fn is_hwnd_excluded(&self, hwnd: HWND) -> bool {
        if self.exclusions.is_empty() {
            return false;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return false;
        }
        let exe = query_exe_name_lower(pid);
        !exe.is_empty() && self.exclusions.contains(&exe)
    }

    fn is_eligible_window(&self, hwnd: HWND) -> bool {
        if hwnd.0.is_null() || !is_valid_window(hwnd) {
            return false;
        }

        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }

            // Skip rustbar's own windows.
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == self.own_pid {
                return false;
            }

            // Skip excluded executables (e.g. obs64.exe, vlc.exe, mpv.exe).
            if !self.exclusions.is_empty() {
                let exe = query_exe_name_lower(pid);
                if !exe.is_empty() && self.exclusions.contains(&exe) {
                    return false;
                }
            }

            // Skip child windows and tool windows (popups, overlays, trays).
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            if (style & WS_CHILD.0) != 0 {
                return false;
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return false;
            }

            // Skip desktop and Windows shell surfaces.
            let mut class_buf = [0u16; 128];
            let len = GetClassNameW(hwnd, &mut class_buf);
            if len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
                if is_shell_or_desktop_class(&class_name) {
                    return false;
                }
            }
        }

        true
    }
}

impl Drop for BorderManager {
    fn drop(&mut self) {
        self.restore_all();
    }
}

#[inline]
fn is_valid_window(hwnd: HWND) -> bool {
    !hwnd.0.is_null() && unsafe { IsWindow(hwnd).as_bool() }
}

#[inline]
fn set_border_color(hwnd: HWND, colorref: u32) {
    let color = colorref;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        )
    };
}

fn query_exe_name_lower(pid: u32) -> String {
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
        full.rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    }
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
            | "MultitaskingViewFrame"
            | "TaskListThumbnailWnd"
            | "XamlExplorerHostIslandWindow"
    )
}
