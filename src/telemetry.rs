use std::ffi::c_void;
use std::mem::size_of;
use std::time::Instant;

use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{FILETIME, FreeLibrary, HMODULE, HWND};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

#[derive(Debug, Clone, Default)]
pub struct SystemStats {
    pub cpu_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u32,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub active_title: String,
    pub gpu_percent: Option<u32>,
    pub gpu_temp_c: Option<u32>,
    pub fps: Option<u32>,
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
                let max_cap = if info.rateRefresh.uiDenominator > 0 && info.rateRefresh.uiNumerator > 0 {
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
        };
        // Establish initial CPU time baseline so the first sample_basic has a real delta.
        let _ = collector.read_cpu_percent();
        collector
    }

    pub fn sample_basic(&mut self) -> SystemStats {
        let cpu_percent = self.read_cpu_percent();
        let (ram_used_gb, ram_total_gb, ram_percent) = read_memory();
        let (battery_percent, battery_charging) = read_battery();
        let active_title = read_active_window_title();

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
        }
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
