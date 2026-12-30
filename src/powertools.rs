//! Pure-Rust PowerTools utilities:
//! - Always-on-Top window manager (auto-restores all pinned windows on Drop)
//! - FancyZones-style window snapping with DWM frame compensation
//! - Screen pixel color sampler (`sample_cursor_color` + `format_hex`)
//! - Global hotkey string parser (`"Alt+Space"`, `"Ctrl+Shift+C"`, etc.)

use std::collections::HashSet;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, GetPixel, MonitorFromWindow, ReleaseDC, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_BACK, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsZoomed, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_MAXIMIZE,
    SW_RESTORE, WS_EX_TOPMOST,
};

/// Tracks windows pinned Always-on-Top by rustbar and guarantees they are
/// unpinned on exit (`Drop`) so no window is ever left stuck topmost.
#[derive(Debug, Default)]
pub struct AlwaysOnTopManager {
    pinned: HashSet<isize>,
}

impl AlwaysOnTopManager {
    pub fn new() -> Self {
        Self {
            pinned: HashSet::new(),
        }
    }

    /// Toggles `WS_EX_TOPMOST` on the current foreground window.
    ///
    /// Returns `Some((hwnd, window_title, now_pinned))` on success, or `None`
    /// if the foreground window is desktop/shell/rustbar itself.
    pub fn toggle_foreground(&mut self) -> Option<(HWND, String, bool)> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if !is_manageable_window(hwnd) {
                return None;
            }
            let title = read_window_title(hwnd);
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let currently_top = (ex_style & (WS_EX_TOPMOST.0 as i32)) != 0;
            let now_pinned = !currently_top;

            let insert_after = if now_pinned {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            if SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
            .is_err()
            {
                return None;
            }

            let key = hwnd.0 as isize;
            if now_pinned {
                self.pinned.insert(key);
            } else {
                self.pinned.remove(&key);
            }

            Some((hwnd, title, now_pinned))
        }
    }

    /// Returns `true` if `hwnd` is currently tracked as pinned Always-on-Top.
    #[allow(dead_code)]
    pub fn is_pinned(&self, hwnd: HWND) -> bool {
        self.pinned.contains(&(hwnd.0 as isize))
    }

    /// Unpins every still-valid window that rustbar previously pinned.
    pub fn restore_all(&mut self) {
        let keys: Vec<isize> = self.pinned.drain().collect();
        unsafe {
            for raw in keys {
                let hwnd = HWND(raw as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
}

impl Drop for AlwaysOnTopManager {
    fn drop(&mut self) {
        self.restore_all();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    CenterFocus,
    Maximize,
}

impl SnapZone {
    pub fn label(self) -> &'static str {
        match self {
            SnapZone::LeftHalf => "Left Half",
            SnapZone::RightHalf => "Right Half",
            SnapZone::TopHalf => "Top Half",
            SnapZone::BottomHalf => "Bottom Half",
            SnapZone::TopLeft => "Top Left",
            SnapZone::TopRight => "Top Right",
            SnapZone::BottomLeft => "Bottom Left",
            SnapZone::BottomRight => "Bottom Right",
            SnapZone::CenterFocus => "Center Focus",
            SnapZone::Maximize => "Maximize",
        }
    }
}

/// Pure geometry helper returning `(x, y, width, height)` for a `SnapZone`
/// within the given work area and pixel `gap`.
pub fn compute_snap_rect(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    gap: i32,
    zone: SnapZone,
) -> (i32, i32, i32, i32) {
    let g = gap.clamp(0, 64);
    let total_w = (work_right - work_left).max(200);
    let total_h = (work_bottom - work_top).max(200);

    let usable_w = (total_w - 2 * g).max(160);
    let usable_h = (total_h - 2 * g).max(160);
    let x0 = work_left + g;
    let y0 = work_top + g;

    let half_w = ((usable_w - g) / 2).max(100);
    let right_x = x0 + half_w + g;
    let right_w = (usable_w - half_w - g).max(100);

    let half_h = ((usable_h - g) / 2).max(100);
    let bottom_y = y0 + half_h + g;
    let bottom_h = (usable_h - half_h - g).max(100);

    match zone {
        SnapZone::LeftHalf => (x0, y0, half_w, usable_h),
        SnapZone::RightHalf => (right_x, y0, right_w, usable_h),
        SnapZone::TopHalf => (x0, y0, usable_w, half_h),
        SnapZone::BottomHalf => (x0, bottom_y, usable_w, bottom_h),
        SnapZone::TopLeft => (x0, y0, half_w, half_h),
        SnapZone::TopRight => (right_x, y0, right_w, half_h),
        SnapZone::BottomLeft => (x0, bottom_y, half_w, bottom_h),
        SnapZone::BottomRight => (right_x, bottom_y, right_w, bottom_h),
        SnapZone::CenterFocus => {
            let cw = ((usable_w as f32) * 0.74).round() as i32;
            let ch = ((usable_h as f32) * 0.84).round() as i32;
            let cx = work_left + (total_w - cw) / 2;
            let cy = work_top + (total_h - ch) / 2;
            (cx, cy, cw.max(200), ch.max(200))
        }
        SnapZone::Maximize => (x0, y0, usable_w, usable_h),
    }
}

/// Snaps the current foreground window into `zone`, reserving `top_reserve` and
/// `bottom_reserve` pixels inside its monitor's work area.
///
/// Returns `Some(window_title)` on success.
pub fn snap_foreground_window(
    zone: SnapZone,
    gap: i32,
    top_reserve: i32,
    bottom_reserve: i32,
) -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if !is_manageable_window(hwnd) {
            return None;
        }
        let title = read_window_title(hwnd);

        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return None;
        }

        let work_left = mi.rcWork.left;
        let work_top = mi.rcWork.top + top_reserve.max(0);
        let work_right = mi.rcWork.right;
        let work_bottom = (mi.rcWork.bottom - bottom_reserve.max(0)).max(work_top + 200);

        if zone == SnapZone::Maximize && gap == 0 && top_reserve == 0 && bottom_reserve == 0 {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            return Some(title);
        }

        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let (tx, ty, tw, th) =
            compute_snap_rect(work_left, work_top, work_right, work_bottom, gap, zone);

        // Compensate for Windows 11 invisible DWM resize borders so snapped
        // edges align crisply to the requested gap.
        let (pad_l, pad_t, pad_r, pad_b) = dwm_invisible_border_insets(hwnd);
        let adj_x = tx - pad_l;
        let adj_y = ty - pad_t;
        let adj_w = (tw + pad_l + pad_r).max(160);
        let adj_h = (th + pad_t + pad_b).max(160);

        SetWindowPos(
            hwnd,
            HWND::default(),
            adj_x,
            adj_y,
            adj_w,
            adj_h,
            SWP_NOACTIVATE,
        )
        .ok()?;

        Some(title)
    }
}

unsafe fn dwm_invisible_border_insets(hwnd: HWND) -> (i32, i32, i32, i32) {
    let mut win_rect = RECT::default();
    let mut ext_rect = RECT::default();
    if GetWindowRect(hwnd, &mut win_rect).is_err() {
        return (0, 0, 0, 0);
    }
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut ext_rect as *mut RECT).cast(),
        std::mem::size_of::<RECT>() as u32,
    );
    if hr.is_err() {
        return (0, 0, 0, 0);
    }
    let pad_l = (ext_rect.left - win_rect.left).clamp(0, 24);
    let pad_t = (ext_rect.top - win_rect.top).clamp(0, 24);
    let pad_r = (win_rect.right - ext_rect.right).clamp(0, 24);
    let pad_b = (win_rect.bottom - ext_rect.bottom).clamp(0, 24);
    (pad_l, pad_t, pad_r, pad_b)
}

/// Samples the exact screen pixel color under the current mouse cursor.
///
/// Returns `Some((x, y, r, g, b))`.
pub fn sample_cursor_color() -> Option<(i32, i32, u8, u8, u8)> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;

        let hdc = GetDC(HWND::default());
        if hdc.is_invalid() {
            return None;
        }
        let color: COLORREF = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(HWND::default(), hdc);

        if color.0 == 0xFFFF_FFFF {
            return None;
        }
        let r = (color.0 & 0xFF) as u8;
        let g = ((color.0 >> 8) & 0xFF) as u8;
        let b = ((color.0 >> 16) & 0xFF) as u8;
        Some((pt.x, pt.y, r, g, b))
    }
}

/// Formats an RGB color as lowercase `#rrggbb`.
pub fn format_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

/// Parses a human-readable hotkey spec such as `"Alt+Space"`, `"Ctrl+Shift+C"`,
/// `"Ctrl+Win+T"`, `"Alt+Shift+G"`, or `"Ctrl+Shift+V"` into `(modifiers, vk)`
/// suitable for Win32 `RegisterHotKey` (includes `MOD_NOREPEAT`).
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut mods: u32 = MOD_NOREPEAT.0;
    let mut vk: Option<u32> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim().to_ascii_lowercase();
        if part.is_empty() {
            return None;
        }
        match part.as_str() {
            "alt" | "option" => mods |= MOD_ALT.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" => mods |= MOD_WIN.0,
            other => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(parse_vk(other)?);
            }
        }
    }

    let key = vk?;
    // Require at least one real modifier (not just MOD_NOREPEAT) so we never
    // hijack a bare typing key globally.
    if (mods & !MOD_NOREPEAT.0) == 0 {
        return None;
    }
    Some((mods, key))
}

fn parse_vk(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return Some(b.to_ascii_uppercase() as u32);
        }
        if b.is_ascii_digit() {
            return Some(b as u32);
        }
    }
    match key {
        "space" => Some(VK_SPACE.0 as u32),
        "tab" => Some(VK_TAB.0 as u32),
        "enter" | "return" => Some(VK_RETURN.0 as u32),
        "esc" | "escape" => Some(VK_ESCAPE.0 as u32),
        "backspace" | "back" => Some(VK_BACK.0 as u32),
        "delete" | "del" => Some(VK_DELETE.0 as u32),
        "insert" | "ins" => Some(VK_INSERT.0 as u32),
        "home" => Some(VK_HOME.0 as u32),
        "end" => Some(VK_END.0 as u32),
        "pageup" | "pgup" => Some(VK_PRIOR.0 as u32),
        "pagedown" | "pgdn" => Some(VK_NEXT.0 as u32),
        "left" => Some(VK_LEFT.0 as u32),
        "right" => Some(VK_RIGHT.0 as u32),
        "up" => Some(VK_UP.0 as u32),
        "down" => Some(VK_DOWN.0 as u32),
        s if s.starts_with('f') && s.len() <= 3 => {
            let n: u32 = s[1..].parse().ok()?;
            if (1..=24).contains(&n) {
                Some((VK_F1.0 as u32) + (n - 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

unsafe fn is_manageable_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == GetCurrentProcessId() {
        return false;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls) as usize;
    if len > 0 {
        let name = String::from_utf16_lossy(&cls[..len]);
        if matches!(
            name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }
    true
}

unsafe fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut buf) as usize;
    if len == 0 {
        "Window".to_string()
    } else {
        String::from_utf16_lossy(&buf[..len])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_snap_rects_with_gaps() {
        let (x, y, w, h) = compute_snap_rect(0, 0, 1920, 1080, 10, SnapZone::LeftHalf);
        assert_eq!((x, y, w, h), (10, 10, 945, 1060));

        let (rx, ry, rw, rh) = compute_snap_rect(0, 0, 1920, 1080, 10, SnapZone::RightHalf);
        assert_eq!(rx, x + w + 10);
        assert_eq!(ry, 10);
        assert_eq!(rw, 945);
        assert_eq!(rh, 1060);

        let (mx, my, mw, mh) = compute_snap_rect(0, 0, 1920, 1080, 8, SnapZone::Maximize);
        assert_eq!((mx, my, mw, mh), (8, 8, 1904, 1064));

        let (cx, cy, cw, ch) = compute_snap_rect(0, 0, 1920, 1080, 8, SnapZone::CenterFocus);
        assert!(cx > 100 && cy > 50);
        assert!(cw > 1000 && cw < 1900);
        assert!(ch > 700 && ch < 1060);
    }

    #[test]
    fn parses_standard_hotkeys() {
        let (m, vk) = parse_hotkey("Alt+Space").unwrap();
        assert_eq!(m, MOD_ALT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, VK_SPACE.0 as u32);

        let (m, vk) = parse_hotkey("Ctrl+Shift+C").unwrap();
        assert_eq!(m, MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, b'C' as u32);

        let (m, vk) = parse_hotkey("Ctrl+Win+T").unwrap();
        assert_eq!(m, MOD_CONTROL.0 | MOD_WIN.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, b'T' as u32);

        let (m, vk) = parse_hotkey("Alt+Shift+G").unwrap();
        assert_eq!(m, MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, b'G' as u32);

        let (m, vk) = parse_hotkey("Ctrl+Shift+V").unwrap();
        assert_eq!(m, MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, b'V' as u32);

        let (m, vk) = parse_hotkey("Alt+Win+Left").unwrap();
        assert_eq!(m, MOD_ALT.0 | MOD_WIN.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, VK_LEFT.0 as u32);

        // Reject bare key or invalid syntax
        assert!(parse_hotkey("Space").is_none());
        assert!(parse_hotkey("").is_none());
        assert!(parse_hotkey("Ctrl+UnknownKey").is_none());
    }

    #[test]
    fn formats_hex_color() {
        assert_eq!(format_hex(203, 166, 247), "#cba6f7");
        assert_eq!(format_hex(0, 15, 255), "#000fff");
    }
}
