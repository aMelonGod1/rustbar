use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeKind {
    FrostedGlass,
    MinimalistMono,
    TerminalCyber,
    CozyPastel,
}

impl Default for ThemeKind {
    fn default() -> Self {
        Self::FrostedGlass
    }
}

impl ThemeKind {
    pub const ALL: [Self; 4] = [
        Self::FrostedGlass,
        Self::MinimalistMono,
        Self::TerminalCyber,
        Self::CozyPastel,
    ];

    #[allow(dead_code)]
    pub const fn next(self) -> Self {
        match self {
            Self::FrostedGlass => Self::MinimalistMono,
            Self::MinimalistMono => Self::TerminalCyber,
            Self::TerminalCyber => Self::CozyPastel,
            Self::CozyPastel => Self::FrostedGlass,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::FrostedGlass => "Frosted Glass",
            Self::MinimalistMono => "Minimalist Mono",
            Self::TerminalCyber => "Terminal Cyber",
            Self::CozyPastel => "Cozy Pastel",
        }
    }

    #[allow(dead_code)]
    pub fn from_str_loose(s: &str) -> Option<Self> {
        let normalized: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();

        match normalized.as_str() {
            "frosted" | "glass" | "frostedglass" | "acrylic" => Some(Self::FrostedGlass),
            "mono" | "minimal" | "minimalist" | "minimalistmono" => Some(Self::MinimalistMono),
            "cyber" | "terminal" | "terminalcyber" | "neon" => Some(Self::TerminalCyber),
            "cozy" | "pastel" | "cozypastel" | "warm" => Some(Self::CozyPastel),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarPosition {
    TopPill,
    TopSlim,
    BottomDock,
    BottomSlim,
}

impl Default for BarPosition {
    fn default() -> Self {
        Self::TopPill
    }
}

impl BarPosition {
    pub const ALL: [Self; 4] = [
        Self::TopPill,
        Self::TopSlim,
        Self::BottomDock,
        Self::BottomSlim,
    ];

    #[allow(dead_code)]
    pub const fn next(self) -> Self {
        match self {
            Self::TopPill => Self::TopSlim,
            Self::TopSlim => Self::BottomDock,
            Self::BottomDock => Self::BottomSlim,
            Self::BottomSlim => Self::TopPill,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::TopPill => "Top Pill",
            Self::TopSlim => "Top Slim",
            Self::BottomDock => "Bottom Dock",
            Self::BottomSlim => "Bottom Taskbar",
        }
    }

    #[allow(dead_code)]
    pub fn from_str_loose(s: &str) -> Option<Self> {
        let normalized: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();

        match normalized.as_str() {
            "pill" | "toppill" | "floating" => Some(Self::TopPill),
            "slim" | "topslim" | "top" | "bar" => Some(Self::TopSlim),
            "bottom" | "dock" | "bottomdock" => Some(Self::BottomDock),
            "bottomslim" | "bottomtaskbar" | "taskbar" => Some(Self::BottomSlim),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HudCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Default for HudCorner {
    fn default() -> Self {
        Self::TopLeft
    }
}

impl HudCorner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    #[allow(dead_code)]
    pub const fn next(self) -> Self {
        match self {
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::BottomLeft,
            Self::BottomLeft => Self::BottomRight,
            Self::BottomRight => Self::TopLeft,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top-Left",
            Self::TopRight => "Top-Right",
            Self::BottomLeft => "Bottom-Left",
            Self::BottomRight => "Bottom-Right",
        }
    }

    #[allow(dead_code)]
    pub fn from_str_loose(s: &str) -> Option<Self> {
        let normalized: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();

        match normalized.as_str() {
            "tl" | "topleft" => Some(Self::TopLeft),
            "tr" | "topright" => Some(Self::TopRight),
            "bl" | "bottomleft" => Some(Self::BottomLeft),
            "br" | "bottomright" => Some(Self::BottomRight),
            _ => None,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_false() -> bool {
    false
}

const fn default_bar_height() -> u32 {
    40
}

const fn default_bar_margin() -> u32 {
    10
}

const fn default_corner_radius() -> f32 {
    12.0
}

const fn default_bg_opacity() -> f32 {
    0.86
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    // Core & Appearance
    #[serde(default)]
    pub theme: ThemeKind,
    #[serde(default)]
    pub position: BarPosition,
    #[serde(default = "default_bar_height")]
    pub bar_height: u32,
    #[serde(default = "default_bar_margin")]
    pub bar_margin: u32,
    #[serde(default = "default_corner_radius")]
    pub corner_radius: f32,
    #[serde(default = "default_bg_opacity")]
    pub bg_opacity: f32,
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default = "default_true")]
    pub use_acrylic: bool,
    #[serde(default = "default_true")]
    pub widget_visible: bool,
    #[serde(default = "default_true")]
    pub borders_enabled: bool,

    // Taskbar & Modules
    #[serde(default = "default_false")]
    pub hide_windows_taskbar: bool,
    #[serde(default = "default_true")]
    pub show_apps: bool,
    #[serde(default = "default_false")]
    pub show_active_title: bool,
    #[serde(default = "default_false")]
    pub clock_24h: bool,
    #[serde(default = "default_false")]
    pub show_clock_seconds: bool,
    #[serde(default = "default_true")]
    pub show_date: bool,
    #[serde(default = "default_true")]
    pub show_cpu: bool,
    #[serde(default = "default_true")]
    pub show_ram: bool,
    #[serde(default = "default_true")]
    pub show_battery: bool,
    #[serde(default = "default_false")]
    pub run_at_startup: bool,

    // Game Mode & HUD
    #[serde(default = "default_true")]
    pub game_mode_hide_bar: bool,
    #[serde(default = "default_true")]
    pub game_mode_power_boost: bool,
    #[serde(default = "default_true")]
    pub fps_hud_enabled: bool,
    #[serde(default)]
    pub hud_corner: HudCorner,
    #[serde(default = "default_true")]
    pub hud_show_fps: bool,
    #[serde(default = "default_true")]
    pub hud_show_gpu: bool,
    #[serde(default = "default_true")]
    pub hud_show_cpu: bool,
    #[serde(default = "default_true")]
    pub hud_show_ram: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeKind::FrostedGlass,
            position: BarPosition::TopPill,
            bar_height: default_bar_height(),
            bar_margin: default_bar_margin(),
            corner_radius: default_corner_radius(),
            bg_opacity: default_bg_opacity(),
            custom_accent: None,
            use_acrylic: true,
            widget_visible: true,
            borders_enabled: true,

            hide_windows_taskbar: false,
            show_apps: true,
            show_active_title: false,
            clock_24h: false,
            show_clock_seconds: false,
            show_date: true,
            show_cpu: true,
            show_ram: true,
            show_battery: true,
            run_at_startup: false,

            game_mode_hide_bar: true,
            game_mode_power_boost: true,
            fps_hud_enabled: true,
            hud_corner: HudCorner::TopLeft,
            hud_show_fps: true,
            hud_show_gpu: true,
            hud_show_cpu: true,
            hud_show_ram: true,
        }
    }
}

impl AppConfig {
    /// Clamps numeric customization fields to safe UI bounds.
    pub fn clamp_fields(&mut self) {
        self.bar_height = self.bar_height.clamp(32, 56);
        self.bar_margin = self.bar_margin.clamp(0, 24);
        self.corner_radius = self.corner_radius.clamp(0.0, 24.0);
        self.bg_opacity = self.bg_opacity.clamp(0.35, 1.0);
    }

    /// Returns `%APPDATA%\rustbar\config.json` (falling back to `./rustbar-config.json`).
    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("rustbar").join("config.json");
            }
        }
        PathBuf::from("rustbar-config.json")
    }

    /// Loads config from `%APPDATA%\rustbar\config.json`, creating it with defaults if absent.
    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let cleaned = raw.trim_start_matches('\u{feff}');
                let mut cfg = serde_json::from_str::<Self>(cleaned).unwrap_or_default();
                cfg.clamp_fields();
                cfg
            }
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save();
                cfg
            }
        }
    }

    /// Saves config as pretty UTF-8 JSON without BOM to `%APPDATA%\rustbar\config.json`.
    pub fn save(&self) -> io::Result<()> {
        let mut clamped = self.clone();
        clamped.clamp_fields();

        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(&clamped)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        fs::write(&path, json.as_bytes())
    }
}
