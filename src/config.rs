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
    CatppuccinMocha,
    TokyoNight,
}

impl Default for ThemeKind {
    fn default() -> Self {
        Self::FrostedGlass
    }
}

impl ThemeKind {
    pub const ALL: [Self; 6] = [
        Self::FrostedGlass,
        Self::MinimalistMono,
        Self::TerminalCyber,
        Self::CozyPastel,
        Self::CatppuccinMocha,
        Self::TokyoNight,
    ];

    pub const fn next(self) -> Self {
        match self {
            Self::FrostedGlass => Self::MinimalistMono,
            Self::MinimalistMono => Self::TerminalCyber,
            Self::TerminalCyber => Self::CozyPastel,
            Self::CozyPastel => Self::CatppuccinMocha,
            Self::CatppuccinMocha => Self::TokyoNight,
            Self::TokyoNight => Self::FrostedGlass,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::FrostedGlass => "Frosted Glass",
            Self::MinimalistMono => "Minimalist Mono",
            Self::TerminalCyber => "Terminal Cyber",
            Self::CozyPastel => "Cozy Pastel",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::TokyoNight => "Tokyo Night",
        }
    }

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
            "catppuccin" | "mocha" | "catppuccinmocha" => Some(Self::CatppuccinMocha),
            "tokyo" | "tokyonight" | "night" => Some(Self::TokyoNight),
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

const fn default_target_monitor() -> usize {
    0
}

const fn default_snap_gap() -> u32 {
    8
}

fn default_pinned_folders() -> Vec<String> {
    vec![
        "Downloads".to_string(),
        "Documents".to_string(),
        "Desktop".to_string(),
    ]
}

fn default_widget_note() -> String {
    "Focus • Press Alt+Space".to_string()
}

fn default_border_exclusions() -> Vec<String> {
    vec![
        "obs64.exe".to_string(),
        "vlc.exe".to_string(),
        "mpv.exe".to_string(),
    ]
}

fn default_hotkey_launcher() -> String {
    "Alt+Space".to_string()
}

fn default_hotkey_game_mode() -> String {
    "Alt+Shift+G".to_string()
}

fn default_hotkey_color_picker() -> String {
    "Ctrl+Shift+C".to_string()
}

fn default_hotkey_always_on_top() -> String {
    "Ctrl+Win+T".to_string()
}

fn default_hotkey_clipboard() -> String {
    "Ctrl+Shift+V".to_string()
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
    pub dynamic_bar_mode: bool,
    #[serde(default = "default_target_monitor")]
    pub target_monitor: usize,
    #[serde(default = "default_true")]
    pub widget_visible: bool,
    #[serde(default = "default_true")]
    pub borders_enabled: bool,
    #[serde(default = "default_border_exclusions")]
    pub border_exclusions: Vec<String>,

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
    #[serde(default = "default_true")]
    pub show_network: bool,
    #[serde(default = "default_true")]
    pub show_volume: bool,
    #[serde(default = "default_true")]
    pub show_folders: bool,
    #[serde(default = "default_pinned_folders")]
    pub pinned_folders: Vec<String>,
    #[serde(default = "default_true")]
    pub folder_sort_by_date: bool,
    #[serde(default = "default_true")]
    pub widget_show_net: bool,
    #[serde(default = "default_widget_note")]
    pub widget_note: String,
    #[serde(default = "default_false")]
    pub run_at_startup: bool,

    // Game Mode & HUD
    #[serde(default = "default_true")]
    pub auto_game_mode: bool,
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

    // PowerTools & Hotkeys
    #[serde(default = "default_snap_gap")]
    pub snap_gap: u32,
    #[serde(default = "default_true")]
    pub enable_clipboard_history: bool,
    #[serde(default = "default_true")]
    pub enable_color_picker: bool,
    #[serde(default = "default_true")]
    pub enable_always_on_top: bool,
    #[serde(default = "default_true")]
    pub enable_window_snap: bool,
    #[serde(default = "default_hotkey_launcher")]
    pub hotkey_launcher: String,
    #[serde(default = "default_hotkey_game_mode")]
    pub hotkey_game_mode: String,
    #[serde(default = "default_hotkey_color_picker")]
    pub hotkey_color_picker: String,
    #[serde(default = "default_hotkey_always_on_top")]
    pub hotkey_always_on_top: String,
    #[serde(default = "default_hotkey_clipboard")]
    pub hotkey_clipboard: String,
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
            dynamic_bar_mode: true,
            target_monitor: default_target_monitor(),
            widget_visible: true,
            borders_enabled: true,
            border_exclusions: default_border_exclusions(),

            hide_windows_taskbar: false,
            show_apps: true,
            show_active_title: false,
            clock_24h: false,
            show_clock_seconds: false,
            show_date: true,
            show_cpu: true,
            show_ram: true,
            show_battery: true,
            show_network: true,
            show_volume: true,
            show_folders: true,
            pinned_folders: default_pinned_folders(),
            folder_sort_by_date: true,
            widget_show_net: true,
            widget_note: default_widget_note(),
            run_at_startup: false,

            auto_game_mode: true,
            game_mode_hide_bar: true,
            game_mode_power_boost: true,
            fps_hud_enabled: true,
            hud_corner: HudCorner::TopLeft,
            hud_show_fps: true,
            hud_show_gpu: true,
            hud_show_cpu: true,
            hud_show_ram: true,

            snap_gap: default_snap_gap(),
            enable_clipboard_history: true,
            enable_color_picker: true,
            enable_always_on_top: true,
            enable_window_snap: true,
            hotkey_launcher: default_hotkey_launcher(),
            hotkey_game_mode: default_hotkey_game_mode(),
            hotkey_color_picker: default_hotkey_color_picker(),
            hotkey_always_on_top: default_hotkey_always_on_top(),
            hotkey_clipboard: default_hotkey_clipboard(),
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
        self.snap_gap = self.snap_gap.clamp(0, 32);
    }

    /// Resets all configuration fields back to v3.0 defaults.
    pub fn reset_defaults(&mut self) {
        *self = Self::default();
    }

    /// Serializes the current config into a shareable pretty JSON preset string.
    pub fn export_preset_json(&self) -> String {
        let mut clamped = self.clone();
        clamped.clamp_fields();
        serde_json::to_string_pretty(&clamped).unwrap_or_else(|_| "{}".to_string())
    }

    /// Validates and applies a JSON preset string, clamping all numeric fields safely.
    pub fn import_preset_json(&mut self, raw: &str) -> Result<(), String> {
        let cleaned = raw.trim().trim_start_matches('\u{feff}');
        if cleaned.is_empty() {
            return Err("Preset JSON is empty".to_string());
        }
        let mut parsed =
            serde_json::from_str::<Self>(cleaned).map_err(|e| format!("Invalid preset JSON: {e}"))?;
        parsed.clamp_fields();
        *self = parsed;
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_v2_json_deserializes_with_v3_defaults() {
        let legacy = r#"{
            "theme": "TerminalCyber",
            "position": "BottomSlim",
            "bar_height": 44,
            "widget_visible": false,
            "borders_enabled": true,
            "game_mode_hide_bar": true,
            "fps_hud_enabled": true
        }"#;
        let mut cfg: AppConfig = serde_json::from_str(legacy).expect("legacy JSON should parse");
        cfg.clamp_fields();
        assert_eq!(cfg.theme, ThemeKind::TerminalCyber);
        assert_eq!(cfg.position, BarPosition::BottomSlim);
        assert_eq!(cfg.bar_height, 44);
        assert!(!cfg.widget_visible);
        // Verify v3.0 defaults filled in cleanly
        assert!(cfg.dynamic_bar_mode);
        assert_eq!(cfg.target_monitor, 0);
        assert!(cfg.show_network);
        assert!(cfg.show_volume);
        assert!(cfg.show_folders);
        assert_eq!(cfg.pinned_folders, vec!["Downloads", "Documents", "Desktop"]);
        assert!(cfg.folder_sort_by_date);
        assert!(cfg.auto_game_mode);
        assert_eq!(cfg.snap_gap, 8);
        assert_eq!(cfg.hotkey_launcher, "Alt+Space");
        assert_eq!(cfg.hotkey_clipboard, "Ctrl+Shift+V");
    }

    #[test]
    fn clamp_fields_enforces_bounds() {
        let mut cfg = AppConfig {
            bar_height: 10,
            bar_margin: 99,
            corner_radius: -5.0,
            bg_opacity: 0.05,
            snap_gap: 100,
            ..Default::default()
        };
        cfg.clamp_fields();
        assert_eq!(cfg.bar_height, 32);
        assert_eq!(cfg.bar_margin, 24);
        assert_eq!(cfg.corner_radius, 0.0);
        assert_eq!(cfg.bg_opacity, 0.35);
        assert_eq!(cfg.snap_gap, 32);
    }

    #[test]
    fn preset_export_import_round_trip() {
        let mut orig = AppConfig::default();
        orig.theme = ThemeKind::CatppuccinMocha;
        orig.custom_accent = Some("#cba6f7".to_string());
        orig.snap_gap = 12;
        orig.widget_note = "Deep Work".to_string();

        let json = orig.export_preset_json();
        let mut target = AppConfig::default();
        target.import_preset_json(&json).expect("preset import should succeed");
        assert_eq!(target, orig);

        target.reset_defaults();
        assert_eq!(target, AppConfig::default());
    }

    #[test]
    fn invalid_preset_json_returns_err() {
        let mut cfg = AppConfig::default();
        assert!(cfg.import_preset_json("").is_err());
        assert!(cfg.import_preset_json("{bad json").is_err());
    }

    #[test]
    fn theme_kind_all_and_loose_parse() {
        assert_eq!(ThemeKind::ALL.len(), 6);
        assert_eq!(ThemeKind::from_str_loose("catppuccin"), Some(ThemeKind::CatppuccinMocha));
        assert_eq!(ThemeKind::from_str_loose("mocha"), Some(ThemeKind::CatppuccinMocha));
        assert_eq!(ThemeKind::from_str_loose("tokyo night"), Some(ThemeKind::TokyoNight));
        assert_eq!(ThemeKind::TokyoNight.next(), ThemeKind::FrostedGlass);
    }
}
