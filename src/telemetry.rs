use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};

use windows::core::{s, w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, BOOL, ERROR_SUCCESS, FILETIME, HMODULE, HWND, LPARAM, RECT,
    RPC_E_CHANGED_MODE, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetCompositionTimingInfo, DwmGetWindowAttribute, DWMWA_CLOAKED, DWM_TIMING_INFO,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, IsZoomed, GWL_EXSTYLE,
    GWL_STYLE, MONITORINFOF_PRIMARY, WS_CHILD, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone, Default)]
pub struct SystemStats {
    pub cpu_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u32,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    #[allow(dead_code)]
    pub active_title: String,
    pub gpu_percent: Option<u32>,
    pub gpu_temp_c: Option<u32>,
    pub fps: Option<u32>,
    pub net_down_bps: u64,
    pub net_up_bps: u64,
    pub volume_percent: Option<u8>,
    pub volume_muted: bool,
    pub cpu_history: Vec<f32>,
    pub disk_free_gb: f32,
    pub disk_used_percent: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
    pub index: usize,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub is_primary: bool,
}

/// Formats a bytes-per-second rate in compact TrafficMonitor style
/// (e.g. `"0K"`, `"420K"`, `"3.4M"`, `"1.2G"`).
pub fn format_net_rate(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    if bps < 1024 * 1024 {
        format!("{}K", bps / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        let mb = bps as f64 / MB;
        if mb >= 100.0 {
            format!("{:.0}M", mb)
        } else {
            format!("{:.1}M", mb)
        }
    } else {
        let _ = KB;
        format!("{:.1}G", bps as f64 / GB)
    }
}

/// Returns a time-of-day greeting for the current Windows user
/// (e.g. `"Good morning, Alex"`).
pub fn time_of_day_greeting() -> String {
    let st = unsafe { GetLocalTime() };
    let user = std::env::var("USERNAME").unwrap_or_default();
    format_greeting(st.wHour, &user)
}

pub(crate) fn format_greeting(hour: u16, user: &str) -> String {
    let salutation = match hour {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=21 => "Good evening",
        _ => "Good night",
    };
    let trimmed = user.trim();
    if trimmed.is_empty() {
        salutation.to_string()
    } else {
        format!("{salutation}, {trimmed}")
    }
}

const CPU_HISTORY_CAP: usize = 28;
const DISK_POLL_INTERVAL: Duration = Duration::from_secs(10);

pub(crate) fn push_cpu_sample(history: &mut VecDeque<f32>, sample: f32) {
    let clamped = if sample.is_finite() {
        sample.clamp(0.0, 100.0)
    } else {
        0.0
    };
    if history.len() >= CPU_HISTORY_CAP {
        history.pop_front();
    }
    history.push_back(clamped);
}

fn read_disk_c_stats() -> (f32, f32) {
    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_avail),
            Some(&mut total_bytes),
            None,
        )
    }
    .is_ok();
    if !ok || total_bytes == 0 {
        return (0.0, 0.0);
    }
    const GB: f32 = 1024.0 * 1024.0 * 1024.0;
    let free_gb = free_avail as f32 / GB;
    let used_bytes = total_bytes.saturating_sub(free_avail);
    let used_pct = ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32;
    (free_gb, used_pct)
}

// --- Pure User-Space Network Speed Tracker (iphlpapi GetIfTable2) ---

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;

struct NetSpeedTracker {
    prev_in: u64,
    prev_out: u64,
    prev_time: Option<Instant>,
    last_down_bps: u64,
    last_up_bps: u64,
}

impl NetSpeedTracker {
    fn new() -> Self {
        let mut tracker = Self {
            prev_in: 0,
            prev_out: 0,
            prev_time: None,
            last_down_bps: 0,
            last_up_bps: 0,
        };
        if let Some((rx, tx)) = read_net_octets() {
            tracker.prev_in = rx;
            tracker.prev_out = tx;
            tracker.prev_time = Some(Instant::now());
        }
        tracker
    }

    fn sample(&mut self) -> (u64, u64) {
        let Some((rx, tx)) = read_net_octets() else {
            return (self.last_down_bps, self.last_up_bps);
        };

        let now = Instant::now();
        if let Some(prev_t) = self.prev_time {
            let dt = now.duration_since(prev_t).as_secs_f64();
            if dt >= 0.25 {
                let down_delta = rx.saturating_sub(self.prev_in);
                let up_delta = tx.saturating_sub(self.prev_out);
                self.last_down_bps = (down_delta as f64 / dt).round() as u64;
                self.last_up_bps = (up_delta as f64 / dt).round() as u64;
                self.prev_in = rx;
                self.prev_out = tx;
                self.prev_time = Some(now);
            }
        } else {
            self.prev_in = rx;
            self.prev_out = tx;
            self.prev_time = Some(now);
        }

        (self.last_down_bps, self.last_up_bps)
    }
}

fn read_net_octets() -> Option<(u64, u64)> {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr) != ERROR_SUCCESS || table_ptr.is_null() {
            return None;
        }

        let table = &*table_ptr;
        let count = table.NumEntries as usize;
        let rows = std::slice::from_raw_parts(table.Table.as_ptr(), count);

        let mut total_in: u64 = 0;
        let mut total_out: u64 = 0;

        for row in rows {
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.Type == IF_TYPE_TUNNEL {
                continue;
            }
            // Skip virtual/software filter miniports without a hardware MAC address.
            if row.PhysicalAddressLength == 0 {
                continue;
            }
            total_in = total_in.saturating_add(row.InOctets);
            total_out = total_out.saturating_add(row.OutOctets);
        }

        FreeMibTable(table_ptr as *const c_void);
        Some((total_in, total_out))
    }
}

// --- Core Audio Master Volume Control (IMMDeviceEnumerator + IAudioEndpointVolume) ---

fn with_endpoint_volume<F, T>(f: F) -> Option<T>
where
    F: FnOnce(&IAudioEndpointVolume) -> Option<T>,
{
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr == S_OK || hr == S_FALSE;
        if !need_uninit && hr != RPC_E_CHANGED_MODE {
            return None;
        }

        let result = (|| {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            f(&endpoint)
        })();

        if need_uninit {
            CoUninitialize();
        }
        result
    }
}

/// Returns `(volume_percent_0_to_100, is_muted)` for the default render audio endpoint.
pub fn get_master_volume() -> Option<(u8, bool)> {
    with_endpoint_volume(|ep| unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().ok()?.as_bool();
        let pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        Some((pct, muted))
    })
}

/// Adjusts the default render audio endpoint volume by `delta_pct` (clamped 0..=100).
/// Unmutes automatically if `delta_pct > 0` while muted. Returns updated `(percent, muted)`.
pub fn adjust_master_volume(delta_pct: i32) -> Option<(u8, bool)> {
    with_endpoint_volume(|ep| unsafe {
        let cur = ep.GetMasterVolumeLevelScalar().ok()?;
        let mut muted = ep.GetMute().ok()?.as_bool();
        let next = (cur + (delta_pct as f32 / 100.0)).clamp(0.0, 1.0);
        ep.SetMasterVolumeLevelScalar(next, std::ptr::null()).ok()?;
        if delta_pct > 0 && muted {
            if ep.SetMute(BOOL(0), std::ptr::null()).is_ok() {
                muted = false;
            }
        }
        let pct = (next * 100.0).round().clamp(0.0, 100.0) as u8;
        Some((pct, muted))
    })
}

/// Toggles mute on the default render audio endpoint. Returns updated `(percent, muted)`.
pub fn toggle_master_mute() -> Option<(u8, bool)> {
    with_endpoint_volume(|ep| unsafe {
        let cur = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().ok()?.as_bool();
        let next_muted = !muted;
        ep.SetMute(BOOL::from(next_muted), std::ptr::null()).ok()?;
        let pct = (cur * 100.0).round().clamp(0.0, 100.0) as u8;
        Some((pct, next_muted))
    })
}

// --- Dynamic Bar & Auto Game Mode Window Inspection ---

struct MaximizedCheckState {
    self_pid: u32,
    found: bool,
}

/// Returns `true` if any visible, non-cloaked top-level application window (excluding
/// desktop/shell and `self_pid`) is currently maximized (`IsZoomed`).
pub fn is_any_window_maximized(self_pid: u32) -> bool {
    let mut state = MaximizedCheckState {
        self_pid,
        found: false,
    };
    let lparam = LPARAM(&mut state as *mut MaximizedCheckState as isize);
    let _ = unsafe { EnumWindows(Some(maximized_enum_proc), lparam) };
    state.found
}

unsafe extern "system" fn maximized_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut MaximizedCheckState);
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || !IsZoomed(hwnd).as_bool() {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == state.self_pid {
        return BOOL(1);
    }

    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    if (style & WS_CHILD.0) != 0 {
        return BOOL(1);
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }

    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    );
    if hr.is_ok() && cloaked != 0 {
        return BOOL(1);
    }

    let mut class_buf = [0u16; 128];
    let class_len = GetClassNameW(hwnd, &mut class_buf);
    if class_len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
        if is_shell_or_desktop_class(&class_name) {
            return BOOL(1);
        }
    }

    state.found = true;
    BOOL(0)
}

/// Returns `true` when a non-shell, non-excluded foreground application covers >= 99%
/// of its monitor's full bounds (Rainmeter-style automatic fullscreen game detection).
pub fn is_fullscreen_game_active(self_pid: u32, exclusions: &[String]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindow(fg).as_bool() || !IsWindowVisible(fg).as_bool() {
            return false;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == self_pid {
            return false;
        }

        let mut class_buf = [0u16; 128];
        let class_len = GetClassNameW(fg, &mut class_buf);
        if class_len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
            if is_shell_or_desktop_class(&class_name) {
                return false;
            }
        }

        let exe = query_exe_name_lower(pid);
        if exe == "explorer.exe" || exe == "searchhost.exe" || exe == "shellexperiencehost.exe" {
            return false;
        }
        if !exe.is_empty()
            && exclusions
                .iter()
                .any(|ex| ex.trim().eq_ignore_ascii_case(&exe))
        {
            return false;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return false;
        }

        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return false;
        }

        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }

        is_rect_fullscreen(
            win_rect.left,
            win_rect.top,
            win_rect.right,
            win_rect.bottom,
            mi.rcMonitor.left,
            mi.rcMonitor.top,
            mi.rcMonitor.right,
            mi.rcMonitor.bottom,
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn is_rect_fullscreen(
    win_l: i32,
    win_t: i32,
    win_r: i32,
    win_b: i32,
    mon_l: i32,
    mon_t: i32,
    mon_r: i32,
    mon_b: i32,
) -> bool {
    let mon_w = (mon_r as i64) - (mon_l as i64);
    let mon_h = (mon_b as i64) - (mon_t as i64);
    let win_w = (win_r as i64) - (win_l as i64);
    let win_h = (win_b as i64) - (win_t as i64);
    if mon_w <= 0 || mon_h <= 0 || win_w <= 0 || win_h <= 0 {
        return false;
    }

    let inter_l = (win_l as i64).max(mon_l as i64);
    let inter_t = (win_t as i64).max(mon_t as i64);
    let inter_r = (win_r as i64).min(mon_r as i64);
    let inter_b = (win_b as i64).min(mon_b as i64);

    let inter_w = (inter_r - inter_l).max(0);
    let inter_h = (inter_b - inter_t).max(0);
    let inter_area = inter_w.saturating_mul(inter_h);
    let mon_area = mon_w.saturating_mul(mon_h);

    inter_area.saturating_mul(100) >= mon_area.saturating_mul(99)
}

/// Enumerates all active display monitors via `EnumDisplayMonitors`.
/// Sorts so the primary monitor is always at index `0`.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    let lparam = LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize);
    let _ = unsafe { EnumDisplayMonitors(HDC::default(), None, Some(monitor_enum_proc), lparam) };

    monitors.sort_by(|a, b| {
        (!a.is_primary)
            .cmp(&(!b.is_primary))
            .then_with(|| a.left.cmp(&b.left))
            .then_with(|| a.top.cmp(&b.top))
    });
    for (idx, m) in monitors.iter_mut().enumerate() {
        m.index = idx;
    }
    monitors
}

unsafe extern "system" fn monitor_enum_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _lprc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let monitors = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        monitors.push(MonitorInfo {
            index: monitors.len(),
            left: mi.rcMonitor.left,
            top: mi.rcMonitor.top,
            right: mi.rcMonitor.right,
            bottom: mi.rcMonitor.bottom,
            work_left: mi.rcWork.left,
            work_top: mi.rcWork.top,
            work_right: mi.rcWork.right,
            work_bottom: mi.rcWork.bottom,
            is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
    }
    BOOL(1)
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
            | "ApplicationManager_DesktopShellWindow"
            | "MultitaskingViewFrame"
            | "TaskListThumbnailWnd"
            | "XamlExplorerHostIslandWindow"
    )
}

// --- Dynamic NVML FFI (zero C build dependencies, zero subprocess spawn) ---

const NVML_SUCCESS: i32 = 0;
const NVML_TEMPERATURE_GPU: u32 = 0;

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type NvmlInitV2Fn = unsafe extern "C" fn() -> i32;
type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
type NvmlDeviceGetHandleByIndexV2Fn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlDeviceGetUtilizationRatesFn =
    unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type NvmlDeviceGetTemperatureFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlClient {
    module: HMODULE,
    device: *mut c_void,
    shutdown: NvmlShutdownFn,
    get_utilization: NvmlDeviceGetUtilizationRatesFn,
    get_temperature: NvmlDeviceGetTemperatureFn,
}

impl NvmlClient {
    fn try_init() -> Option<Self> {
        unsafe {
            let module = LoadLibraryW(w!("nvml.dll"))
                .or_else(|_| LoadLibraryW(w!("C:\\Windows\\System32\\nvml.dll")))
                .ok()?;

            let init_proc = GetProcAddress(module, s!("nvmlInit_v2"));
            let shutdown_proc = GetProcAddress(module, s!("nvmlShutdown"));
            let handle_proc = GetProcAddress(module, s!("nvmlDeviceGetHandleByIndex_v2"));
            let util_proc = GetProcAddress(module, s!("nvmlDeviceGetUtilizationRates"));
            let temp_proc = GetProcAddress(module, s!("nvmlDeviceGetTemperature"));

            let (Some(init_p), Some(shutdown_p), Some(handle_p), Some(util_p), Some(temp_p)) =
                (init_proc, shutdown_proc, handle_proc, util_proc, temp_proc)
            else {
                let _ = FreeLibrary(module);
                return None;
            };

            let init: NvmlInitV2Fn = std::mem::transmute(init_p);
            let shutdown: NvmlShutdownFn = std::mem::transmute(shutdown_p);
            let get_handle: NvmlDeviceGetHandleByIndexV2Fn = std::mem::transmute(handle_p);
            let get_utilization: NvmlDeviceGetUtilizationRatesFn = std::mem::transmute(util_p);
            let get_temperature: NvmlDeviceGetTemperatureFn = std::mem::transmute(temp_p);

            if init() != NVML_SUCCESS {
                let _ = FreeLibrary(module);
                return None;
            }

            let mut device: *mut c_void = std::ptr::null_mut();
            if get_handle(0, &mut device) != NVML_SUCCESS || device.is_null() {
                let _ = shutdown();
                let _ = FreeLibrary(module);
                return None;
            }

            Some(Self {
                module,
                device,
                shutdown,
                get_utilization,
                get_temperature,
            })
        }
    }

    fn sample(&self) -> (Option<u32>, Option<u32>) {
        unsafe {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let gpu_pct = if (self.get_utilization)(self.device, &mut util) == NVML_SUCCESS {
                Some(util.gpu.min(100))
            } else {
                None
            };

            let mut temp: u32 = 0;
            let gpu_temp = if (self.get_temperature)(self.device, NVML_TEMPERATURE_GPU, &mut temp)
                == NVML_SUCCESS
            {
                Some(temp)
            } else {
                None
            };

            (gpu_pct, gpu_temp)
        }
    }
}

impl Drop for NvmlClient {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
            let _ = FreeLibrary(self.module);
        }
    }
}

// --- Win32 PDH GPU Engine fallback (covers AMD iGPU + NVIDIA dGPU) ---

struct PdhGpuMonitor {
    query: isize,
    counter: isize,
    primed: bool,
}

impl PdhGpuMonitor {
    fn try_init() -> Option<Self> {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }

            let mut counter: isize = 0;
            let status = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counter,
            );
            if status != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }

            // First collection primes the rate counter.
            let _ = PdhCollectQueryData(query);

            Some(Self {
                query,
                counter,
                primed: true,
            })
        }
    }

    fn sample(&mut self) -> Option<u32> {
        if !self.primed {
            return None;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }

            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );

            if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return None;
            }

            let mut buffer = vec![0u8; buf_size as usize];
            let items_ptr = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(items_ptr),
            );
            if status != 0 {
                return None;
            }

            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut total: f64 = 0.0;
            for item in items {
                if item.FmtValue.CStatus == 0 {
                    let v = item.FmtValue.Anonymous.doubleValue;
                    if v.is_finite() && v > 0.0 {
                        total += v;
                    }
                }
            }

            Some(total.round().clamp(0.0, 100.0) as u32)
        }
    }
}

impl Drop for PdhGpuMonitor {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.query);
        }
    }
}

// --- DWM Composition FPS Monitor (zero Admin, zero DLL injection) ---

struct DwmFpsTracker {
    prev_frames: Option<u64>,
    prev_time: Option<Instant>,
    last_fps: Option<u32>,
}

impl DwmFpsTracker {
    fn new() -> Self {
        Self {
            prev_frames: None,
            prev_time: None,
            last_fps: None,
        }
    }

    fn sample(&mut self) -> Option<u32> {
        let mut info = DWM_TIMING_INFO {
            cbSize: size_of::<DWM_TIMING_INFO>() as u32,
            ..Default::default()
        };

        let ok = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.is_ok();
        if !ok {
            return self.last_fps;
        }

        let now = Instant::now();
        let frames = if info.cFramesComplete > 0 {
            info.cFramesComplete
        } else {
            info.cFrame
        };

        if let (Some(prev_f), Some(prev_t)) = (self.prev_frames, self.prev_time) {
            let dt = now.duration_since(prev_t).as_secs_f64();
            if dt >= 0.25 {
                let delta = frames.saturating_sub(prev_f);
                let raw_fps = (delta as f64 / dt).round() as u32;
                let max_cap = if info.rateRefresh.uiDenominator > 0 && info.rateRefresh.uiNumerator > 0
                {
                    (info.rateRefresh.uiNumerator / info.rateRefresh.uiDenominator)
                        .saturating_add(5)
                        .max(60)
                } else {
                    500
                };
                self.last_fps = Some(raw_fps.min(max_cap));
                self.prev_frames = Some(frames);
                self.prev_time = Some(now);
            }
        } else {
            self.prev_frames = Some(frames);
            self.prev_time = Some(now);
        }

        self.last_fps
    }
}

// --- TelemetryCollector ---

pub struct TelemetryCollector {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    has_cpu_baseline: bool,
    nvml_attempted: bool,
    nvml: Option<NvmlClient>,
    pdh_attempted: bool,
    pdh: Option<PdhGpuMonitor>,
    fps_tracker: DwmFpsTracker,
    net_tracker: NetSpeedTracker,
    cpu_history: VecDeque<f32>,
    last_disk_poll: Option<Instant>,
    cached_disk_free_gb: f32,
    cached_disk_used_percent: f32,
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut collector = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            has_cpu_baseline: false,
            nvml_attempted: false,
            nvml: None,
            pdh_attempted: false,
            pdh: None,
            fps_tracker: DwmFpsTracker::new(),
            net_tracker: NetSpeedTracker::new(),
            cpu_history: VecDeque::with_capacity(CPU_HISTORY_CAP),
            last_disk_poll: None,
            cached_disk_free_gb: 0.0,
            cached_disk_used_percent: 0.0,
        };
        // Establish initial CPU time baseline so the first sample_basic has a real delta.
        let _ = collector.read_cpu_percent();
        collector
    }

    pub fn sample_basic(&mut self) -> SystemStats {
        let cpu_percent = self.read_cpu_percent();
        push_cpu_sample(&mut self.cpu_history, cpu_percent);
        let (ram_used_gb, ram_total_gb, ram_percent) = read_memory();
        let (battery_percent, battery_charging) = read_battery();
        let active_title = read_active_window_title();
        let (net_down_bps, net_up_bps) = self.net_tracker.sample();
        let (volume_percent, volume_muted) = match get_master_volume() {
            Some((pct, muted)) => (Some(pct), muted),
            None => (None, false),
        };
        let (disk_free_gb, disk_used_percent) = self.read_disk_cached();

        SystemStats {
            cpu_percent,
            ram_used_gb,
            ram_total_gb,
            ram_percent,
            battery_percent,
            battery_charging,
            active_title,
            gpu_percent: None,
            gpu_temp_c: None,
            fps: None,
            net_down_bps,
            net_up_bps,
            volume_percent,
            volume_muted,
            cpu_history: self.cpu_history.iter().copied().collect(),
            disk_free_gb,
            disk_used_percent,
        }
    }

    fn read_disk_cached(&mut self) -> (f32, f32) {
        let now = Instant::now();
        let should_poll = match self.last_disk_poll {
            None => true,
            Some(prev) => now.duration_since(prev) >= DISK_POLL_INTERVAL,
        };
        if should_poll {
            let (free_gb, used_pct) = read_disk_c_stats();
            self.cached_disk_free_gb = free_gb;
            self.cached_disk_used_percent = used_pct;
            self.last_disk_poll = Some(now);
        }
        (self.cached_disk_free_gb, self.cached_disk_used_percent)
    }

    pub fn sample_gaming(&mut self) -> SystemStats {
        let mut stats = self.sample_basic();

        // 1. Primary GPU via dynamic NVML (NVIDIA RTX 5060 Laptop GPU)
        if !self.nvml_attempted {
            self.nvml_attempted = true;
            self.nvml = NvmlClient::try_init();
        }

        let (mut gpu_percent, gpu_temp_c) = if let Some(ref nvml) = self.nvml {
            nvml.sample()
        } else {
            (None, None)
        };

        // 2. Fallback GPU via Win32 PDH when NVML is unavailable or idle (0%) while iGPU is active
        if gpu_percent.is_none() || gpu_percent == Some(0) {
            if !self.pdh_attempted {
                self.pdh_attempted = true;
                self.pdh = PdhGpuMonitor::try_init();
            }
            if let Some(ref mut pdh) = self.pdh {
                if let Some(pdh_pct) = pdh.sample() {
                    if gpu_percent.is_none() || pdh_pct > 0 {
                        gpu_percent = Some(pdh_pct);
                    }
                }
            }
        }

        stats.gpu_percent = gpu_percent;
        stats.gpu_temp_c = gpu_temp_c;
        stats.fps = self.fps_tracker.sample();
        stats
    }

    fn read_cpu_percent(&mut self) -> f32 {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();

        let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
            .is_ok();
        if !ok {
            return 0.0;
        }

        let idle_u = filetime_to_u64(idle);
        let kernel_u = filetime_to_u64(kernel);
        let user_u = filetime_to_u64(user);

        if !self.has_cpu_baseline {
            self.prev_idle = idle_u;
            self.prev_kernel = kernel_u;
            self.prev_user = user_u;
            self.has_cpu_baseline = true;
            return 0.0;
        }

        let idle_delta = idle_u.saturating_sub(self.prev_idle);
        let kernel_delta = kernel_u.saturating_sub(self.prev_kernel);
        let user_delta = user_u.saturating_sub(self.prev_user);

        self.prev_idle = idle_u;
        self.prev_kernel = kernel_u;
        self.prev_user = user_u;

        let total_delta = kernel_delta.saturating_add(user_delta);
        if total_delta == 0 {
            return 0.0;
        }

        let busy_delta = total_delta.saturating_sub(idle_delta);
        ((busy_delta as f32 / total_delta as f32) * 100.0).clamp(0.0, 100.0)
    }
}

#[inline]
fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_memory() -> (f32, f32, u32) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
        const GB: f32 = 1024.0 * 1024.0 * 1024.0;
        let total_gb = mem.ullTotalPhys as f32 / GB;
        let used_bytes = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
        let used_gb = used_bytes as f32 / GB;
        (used_gb, total_gb, mem.dwMemoryLoad)
    } else {
        (0.0, 0.0, 0)
    }
}

fn read_battery() -> (Option<u8>, bool) {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
        let no_battery = (sps.BatteryFlag & 128) != 0;
        let percent = if !no_battery && sps.BatteryLifePercent <= 100 {
            Some(sps.BatteryLifePercent)
        } else {
            None
        };
        let charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8) != 0;
        (percent, charging)
    } else {
        (None, false)
    }
}

fn read_active_window_title() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_net_rate_scales_cleanly() {
        assert_eq!(format_net_rate(0), "0K");
        assert_eq!(format_net_rate(512), "0K");
        assert_eq!(format_net_rate(420 * 1024), "420K");
        assert_eq!(format_net_rate(3_565_158), "3.4M");
        assert_eq!(format_net_rate(1_288_490_188), "1.2G");
    }

    #[test]
    fn is_rect_fullscreen_detects_coverage_threshold() {
        // Exact 1920x1200 match
        assert!(is_rect_fullscreen(0, 0, 1920, 1200, 0, 0, 1920, 1200));
        // Borderless slightly larger than monitor
        assert!(is_rect_fullscreen(-2, -2, 1922, 1202, 0, 0, 1920, 1200));
        // 99.5% coverage
        assert!(is_rect_fullscreen(0, 0, 1920, 1194, 0, 0, 1920, 1200));
        // Windowed with taskbar (~95%) -> NOT fullscreen
        assert!(!is_rect_fullscreen(0, 0, 1920, 1140, 0, 0, 1920, 1200));
        // Small centered window -> NOT fullscreen
        assert!(!is_rect_fullscreen(200, 150, 1400, 900, 0, 0, 1920, 1200));
        // Degenerate zero-size rect
        assert!(!is_rect_fullscreen(0, 0, 0, 0, 0, 0, 1920, 1200));
    }

    #[test]
    fn cpu_history_caps_at_28_samples() {
        let mut history = VecDeque::new();
        for i in 0..40 {
            push_cpu_sample(&mut history, i as f32 * 3.0);
        }
        assert_eq!(history.len(), 28);
        // Oldest remaining sample should be i=12 -> 36.0; newest i=39 -> clamped 100.0
        assert_eq!(history.front().copied(), Some(36.0));
        assert_eq!(history.back().copied(), Some(100.0));
    }

    #[test]
    fn format_greeting_by_hour_works() {
        assert_eq!(format_greeting(8, "Alex"), "Good morning, Alex");
        assert_eq!(format_greeting(14, "Alex"), "Good afternoon, Alex");
        assert_eq!(format_greeting(19, "Alex"), "Good evening, Alex");
        assert_eq!(format_greeting(23, "Alex"), "Good night, Alex");
        assert_eq!(format_greeting(2, "  "), "Good night");
    }
}
