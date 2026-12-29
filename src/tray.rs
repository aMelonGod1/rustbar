use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

use crate::bar::{
    CMD_CYCLE_POSITION, CMD_CYCLE_THEME, CMD_OPEN_SETTINGS, CMD_QUIT, CMD_TOGGLE_BORDERS,
    CMD_TOGGLE_GAME_MODE, CMD_TOGGLE_HIDE_TASKBAR, CMD_TOGGLE_LAUNCHER, CMD_TOGGLE_WIDGET,
};
use crate::config::AppConfig;

pub const WM_TRAYICON: u32 = WM_APP + 20;
const TRAY_UID: u32 = 1;

pub struct TrayIcon {
    hwnd: HWND,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            ..Default::default()
        };

        unsafe {
            if let Ok(icon) = LoadIconW(None, IDI_APPLICATION) {
                nid.hIcon = icon;
            }
        }

        let tip = "rustbar — All-in-One Desktop Bar";
        for (i, ch) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
            nid.szTip[i] = ch;
        }

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, added }
    }

    pub fn show_context_menu(&self, config: &AppConfig, game_mode: bool) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };

            let settings_lbl = to_wide("Settings...");
            let open_launcher = to_wide("Open Launcher  (Alt+Space)");
            let theme_lbl = to_wide(&format!("Theme: {}", config.theme.label()));
            let pos_lbl = to_wide(&format!("Position: {}", config.position.label()));
            let hide_tb_lbl = to_wide("Hide Windows Taskbar");
            let widget_lbl = to_wide("Desktop Widget");
            let borders_lbl = to_wide("Window Borders");
            let game_lbl = to_wide("Game Mode  (Alt+Shift+G)");
            let exit_lbl = to_wide("Exit rustbar");

            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_OPEN_SETTINGS,
                PCWSTR(settings_lbl.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TOGGLE_LAUNCHER,
                PCWSTR(open_launcher.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_CYCLE_THEME,
                PCWSTR(theme_lbl.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_CYCLE_POSITION,
                PCWSTR(pos_lbl.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            let tb_flags = if config.hide_windows_taskbar {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                tb_flags,
                CMD_TOGGLE_HIDE_TASKBAR,
                PCWSTR(hide_tb_lbl.as_ptr()),
            );

            let widget_flags = if config.widget_visible {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                widget_flags,
                CMD_TOGGLE_WIDGET,
                PCWSTR(widget_lbl.as_ptr()),
            );

            let borders_flags = if config.borders_enabled {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                borders_flags,
                CMD_TOGGLE_BORDERS,
                PCWSTR(borders_lbl.as_ptr()),
            );

            let game_flags = if game_mode {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                game_flags,
                CMD_TOGGLE_GAME_MODE,
                PCWSTR(game_lbl.as_ptr()),
            );

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(exit_lbl.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }

    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.added = false;
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
