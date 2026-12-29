use std::ffi::c_void;

use windows::core::{s, w, GUID};
use windows::Win32::Foundation::{ERROR_SUCCESS, FreeLibrary, HLOCAL, LocalFree};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

/// Standard Windows "High Performance" power plan GUID:
/// `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`
const HIGH_PERFORMANCE_GUID: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

type PowerGetActiveSchemeFn = unsafe extern "system" fn(*mut c_void, *mut *mut GUID) -> u32;
type PowerSetActiveSchemeFn = unsafe extern "system" fn(*mut c_void, *const GUID) -> u32;

pub struct PowerManager {
    original_scheme: Option<GUID>,
    in_game_mode: bool,
}

impl Default for PowerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerManager {
    pub fn new() -> Self {
        Self {
            original_scheme: None,
            in_game_mode: false,
        }
    }

    /// Reads the current active power scheme via `PowerGetActiveScheme` (saving it once),
    /// then attempts to switch to Windows High Performance
    /// (`8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`) via `PowerSetActiveScheme`.
    ///
    /// Gracefully returns `false` without panicking on Modern Standby (S0ix) systems
    /// where the High Performance GUID is not present.
    pub fn enter_game_mode(&mut self) -> bool {
        if self.in_game_mode {
            return true;
        }

        if self.original_scheme.is_none() {
            if let Some(current) = get_active_power_scheme() {
                self.original_scheme = Some(current);
            }
        }

        // Already on High Performance — mark active without redundant switch.
        if self.original_scheme == Some(HIGH_PERFORMANCE_GUID) {
            self.in_game_mode = true;
            return true;
        }

        if set_active_power_scheme(&HIGH_PERFORMANCE_GUID) {
            self.in_game_mode = true;
            true
        } else {
            false
        }
    }

    /// Restores the saved original power scheme if Game Mode switched it.
    pub fn exit_game_mode(&mut self) {
        if !self.in_game_mode {
            return;
        }

        if let Some(orig) = self.original_scheme {
            let _ = set_active_power_scheme(&orig);
        }
        self.in_game_mode = false;
    }

    #[allow(dead_code)]
    pub fn is_in_game_mode(&self) -> bool {
        self.in_game_mode
    }
}

impl Drop for PowerManager {
    fn drop(&mut self) {
        self.exit_game_mode();
    }
}

fn get_active_power_scheme() -> Option<GUID> {
    unsafe {
        let module = LoadLibraryW(w!("powrprof.dll")).ok()?;
        let proc = GetProcAddress(module, s!("PowerGetActiveScheme"));
        let Some(proc_fn) = proc else {
            let _ = FreeLibrary(module);
            return None;
        };

        let power_get: PowerGetActiveSchemeFn = std::mem::transmute(proc_fn);
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        let status = power_get(std::ptr::null_mut(), &mut active_ptr);
        let _ = FreeLibrary(module);

        if status != ERROR_SUCCESS.0 || active_ptr.is_null() {
            return None;
        }

        let guid = *active_ptr;
        let _ = LocalFree(HLOCAL(active_ptr as *mut c_void));
        Some(guid)
    }
}

fn set_active_power_scheme(guid: &GUID) -> bool {
    unsafe {
        let Ok(module) = LoadLibraryW(w!("powrprof.dll")) else {
            return false;
        };
        let proc = GetProcAddress(module, s!("PowerSetActiveScheme"));
        let Some(proc_fn) = proc else {
            let _ = FreeLibrary(module);
            return false;
        };

        let power_set: PowerSetActiveSchemeFn = std::mem::transmute(proc_fn);
        let status = power_set(std::ptr::null_mut(), guid as *const GUID);
        let _ = FreeLibrary(module);
        status == ERROR_SUCCESS.0
    }
}
