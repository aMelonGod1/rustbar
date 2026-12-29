use crate::config::{AppConfig, ThemeKind};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub bg: D2D1_COLOR_F,
    pub surface: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_alt: D2D1_COLOR_F,
    pub good: D2D1_COLOR_F,
    pub warn: D2D1_COLOR_F,
    pub danger: D2D1_COLOR_F,
    pub font_family: &'static str,
    pub corner_radius: f32,
    pub use_acrylic: bool,
    /// Active window border color in Win32 COLORREF (`0x00BBGGRR`) format for `DWMWA_BORDER_COLOR`.
    pub dwm_border_colorref: u32,
    /// Inactive window border color in Win32 COLORREF (`0x00BBGGRR`) format for `DWMWA_BORDER_COLOR`.
    pub dwm_inactive_colorref: u32,
}

/// Curated accent color swatches for the Settings UI color picker (`""` = Theme Default).
pub const ACCENT_SWATCHES: &[(&str, &str)] = &[
    ("Theme Default", ""),
    ("Sky", "#38bdf8"),
    ("Lavender", "#cba6f7"),
    ("Neon Cyan", "#00f0ff"),
    ("Peach", "#f5a97f"),
    ("Emerald", "#34d399"),
    ("Rose", "#fb7185"),
    ("Amber", "#fbbf24"),
    ("Silver", "#e4e4e7"),
];

/// Constructs a `D2D1_COLOR_F` from 8-bit RGB channels and an alpha in `0.0..=1.0`.
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

/// Packs 8-bit RGB channels into Win32 COLORREF (`0x00BBGGRR`) format.
pub const fn colorref(r: u8, g: u8, b: u8) -> u32 {
    ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

/// Parses a `#RRGGBB` or `RRGGBB` hex string into `(r, g, b)`.
pub fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let trimmed = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if trimmed.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Returns the full color palette and DWM styling for the given `ThemeKind`.
pub fn theme_for(kind: ThemeKind) -> ThemeColors {
    match kind {
        ThemeKind::FrostedGlass => ThemeColors {
            bg: rgba(16, 20, 30, 0.88),
            surface: rgba(30, 38, 56, 0.86),
            border: rgba(148, 184, 232, 0.28),
            text: rgba(241, 245, 249, 1.0),
            text_muted: rgba(148, 163, 184, 1.0),
            accent: rgba(56, 189, 248, 1.0),
            accent_alt: rgba(129, 140, 248, 1.0),
            good: rgba(52, 211, 153, 1.0),
            warn: rgba(251, 191, 36, 1.0),
            danger: rgba(248, 113, 113, 1.0),
            font_family: "Segoe UI",
            corner_radius: 12.0,
            use_acrylic: true,
            dwm_border_colorref: colorref(56, 189, 248),
            dwm_inactive_colorref: colorref(45, 55, 72),
        },
        ThemeKind::MinimalistMono => ThemeColors {
            bg: rgba(14, 14, 16, 0.96),
            surface: rgba(26, 26, 30, 0.96),
            border: rgba(63, 63, 70, 0.85),
            text: rgba(244, 244, 245, 1.0),
            text_muted: rgba(161, 161, 170, 1.0),
            accent: rgba(228, 228, 231, 1.0),
            accent_alt: rgba(113, 113, 122, 1.0),
            good: rgba(134, 239, 172, 1.0),
            warn: rgba(253, 224, 71, 1.0),
            danger: rgba(252, 165, 165, 1.0),
            font_family: "Segoe UI",
            corner_radius: 8.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(228, 228, 231),
            dwm_inactive_colorref: colorref(50, 50, 56),
        },
        ThemeKind::TerminalCyber => ThemeColors {
            bg: rgba(7, 11, 18, 0.96),
            surface: rgba(14, 23, 38, 0.96),
            border: rgba(0, 240, 255, 0.50),
            text: rgba(224, 248, 255, 1.0),
            text_muted: rgba(107, 158, 176, 1.0),
            accent: rgba(0, 240, 255, 1.0),
            accent_alt: rgba(255, 42, 133, 1.0),
            good: rgba(0, 255, 159, 1.0),
            warn: rgba(255, 209, 102, 1.0),
            danger: rgba(255, 59, 92, 1.0),
            font_family: "Consolas",
            corner_radius: 4.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(0, 240, 255),
            dwm_inactive_colorref: colorref(24, 48, 66),
        },
        ThemeKind::CozyPastel => ThemeColors {
            bg: rgba(34, 30, 46, 0.95),
            surface: rgba(49, 43, 66, 0.95),
            border: rgba(180, 160, 214, 0.36),
            text: rgba(246, 239, 228, 1.0),
            text_muted: rgba(178, 166, 199, 1.0),
            accent: rgba(245, 169, 127, 1.0),
            accent_alt: rgba(198, 160, 246, 1.0),
            good: rgba(166, 218, 149, 1.0),
            warn: rgba(238, 212, 159, 1.0),
            danger: rgba(237, 135, 150, 1.0),
            font_family: "Segoe UI",
            corner_radius: 14.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(245, 169, 127),
            dwm_inactive_colorref: colorref(77, 68, 102),
        },
    }
}

/// Builds a `ThemeColors` starting from `theme_for(cfg.theme)` and applying user
/// overrides (`bg_opacity`, `corner_radius`, `use_acrylic`, `custom_accent`).
pub fn theme_for_config(cfg: &AppConfig) -> ThemeColors {
    let mut colors = theme_for(cfg.theme);
    let opacity = cfg.bg_opacity.clamp(0.35, 1.0);
    colors.bg.a = opacity;
    colors.surface.a = (opacity + 0.05).clamp(0.40, 1.0);
    colors.corner_radius = cfg.corner_radius.clamp(0.0, 24.0);
    colors.use_acrylic = cfg.use_acrylic;

    if let Some(ref hex) = cfg.custom_accent {
        if let Some((r, g, b)) = parse_hex_color(hex) {
            colors.accent = rgba(r, g, b, 1.0);
            colors.dwm_border_colorref = colorref(r, g, b);
        }
    }

    colors
}
