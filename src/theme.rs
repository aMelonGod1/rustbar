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
            bg: rgba(15, 17, 24, 0.88),
            surface: rgba(26, 30, 42, 0.90),
            border: rgba(255, 255, 255, 0.11),
            text: rgba(243, 245, 250, 1.0),
            text_muted: rgba(139, 147, 167, 1.0),
            accent: rgba(56, 189, 248, 1.0),
            accent_alt: rgba(129, 140, 248, 1.0),
            good: rgba(52, 211, 153, 1.0),
            warn: rgba(251, 191, 36, 1.0),
            danger: rgba(248, 113, 113, 1.0),
            font_family: "Segoe UI Variable Text",
            corner_radius: 12.0,
            use_acrylic: true,
            dwm_border_colorref: colorref(56, 189, 248),
            dwm_inactive_colorref: colorref(38, 44, 58),
        },
        ThemeKind::MinimalistMono => ThemeColors {
            bg: rgba(14, 14, 17, 0.94),
            surface: rgba(24, 24, 28, 0.95),
            border: rgba(255, 255, 255, 0.12),
            text: rgba(244, 244, 246, 1.0),
            text_muted: rgba(152, 152, 164, 1.0),
            accent: rgba(228, 228, 231, 1.0),
            accent_alt: rgba(113, 113, 122, 1.0),
            good: rgba(134, 239, 172, 1.0),
            warn: rgba(253, 224, 71, 1.0),
            danger: rgba(252, 165, 165, 1.0),
            font_family: "Segoe UI Variable Text",
            corner_radius: 10.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(228, 228, 231),
            dwm_inactive_colorref: colorref(44, 44, 50),
        },
        ThemeKind::TerminalCyber => ThemeColors {
            bg: rgba(9, 12, 19, 0.94),
            surface: rgba(16, 23, 36, 0.95),
            border: rgba(0, 240, 255, 0.34),
            text: rgba(226, 246, 255, 1.0),
            text_muted: rgba(118, 156, 174, 1.0),
            accent: rgba(0, 240, 255, 1.0),
            accent_alt: rgba(255, 42, 133, 1.0),
            good: rgba(0, 255, 159, 1.0),
            warn: rgba(255, 209, 102, 1.0),
            danger: rgba(255, 59, 92, 1.0),
            font_family: "Cascadia Mono",
            corner_radius: 6.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(0, 240, 255),
            dwm_inactive_colorref: colorref(24, 44, 62),
        },
        ThemeKind::CozyPastel => ThemeColors {
            bg: rgba(29, 25, 40, 0.92),
            surface: rgba(43, 38, 58, 0.93),
            border: rgba(236, 220, 255, 0.14),
            text: rgba(246, 239, 228, 1.0),
            text_muted: rgba(166, 154, 186, 1.0),
            accent: rgba(245, 169, 127, 1.0),
            accent_alt: rgba(198, 160, 246, 1.0),
            good: rgba(166, 218, 149, 1.0),
            warn: rgba(238, 212, 159, 1.0),
            danger: rgba(237, 135, 150, 1.0),
            font_family: "Segoe UI Variable Text",
            corner_radius: 14.0,
            use_acrylic: false,
            dwm_border_colorref: colorref(245, 169, 127),
            dwm_inactive_colorref: colorref(64, 56, 86),
        },
        ThemeKind::CatppuccinMocha => ThemeColors {
            bg: rgba(24, 24, 37, 0.92),
            surface: rgba(42, 43, 60, 0.93),
            border: rgba(205, 214, 244, 0.12),
            text: rgba(205, 214, 244, 1.0),
            text_muted: rgba(147, 153, 178, 1.0),
            accent: rgba(203, 166, 247, 1.0),
            accent_alt: rgba(137, 180, 250, 1.0),
            good: rgba(166, 227, 161, 1.0),
            warn: rgba(249, 226, 175, 1.0),
            danger: rgba(243, 139, 168, 1.0),
            font_family: "Segoe UI Variable Text",
            corner_radius: 12.0,
            use_acrylic: true,
            dwm_border_colorref: colorref(203, 166, 247),
            dwm_inactive_colorref: colorref(60, 62, 82),
        },
        ThemeKind::TokyoNight => ThemeColors {
            bg: rgba(22, 24, 34, 0.92),
            surface: rgba(34, 38, 56, 0.93),
            border: rgba(192, 202, 245, 0.12),
            text: rgba(192, 202, 245, 1.0),
            text_muted: rgba(120, 124, 153, 1.0),
            accent: rgba(122, 162, 247, 1.0),
            accent_alt: rgba(187, 154, 247, 1.0),
            good: rgba(158, 206, 106, 1.0),
            warn: rgba(224, 175, 104, 1.0),
            danger: rgba(247, 118, 142, 1.0),
            font_family: "Segoe UI Variable Text",
            corner_radius: 10.0,
            use_acrylic: true,
            dwm_border_colorref: colorref(122, 162, 247),
            dwm_inactive_colorref: colorref(54, 60, 88),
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

/// TranslucentTB-style dynamic bar palette:
/// - When `cfg.dynamic_bar_mode` is true and `!any_maximized`, smoothly reduces `bg.a`
///   to ultra-clean glass (`(cfg.bg_opacity * 0.42).clamp(0.18, 0.55)`) with a subtle border.
/// - When `cfg.dynamic_bar_mode` is true and `any_maximized`, raises `bg.a` to high-contrast
///   `cfg.bg_opacity.max(0.92)`.
/// - Otherwise returns `theme_for_config(cfg)`.
pub fn theme_for_config_dynamic(cfg: &AppConfig, any_maximized: bool) -> ThemeColors {
    let mut colors = theme_for_config(cfg);
    if !cfg.dynamic_bar_mode {
        return colors;
    }

    if any_maximized {
        colors.bg.a = cfg.bg_opacity.max(0.92).min(1.0);
        colors.surface.a = (colors.bg.a + 0.04).min(1.0);
    } else {
        let glass_a = (cfg.bg_opacity * 0.42).clamp(0.18, 0.55);
        colors.bg.a = glass_a;
        colors.surface.a = (glass_a + 0.14).clamp(0.28, 0.70);
        colors.border.a = (colors.border.a * 0.85).clamp(0.10, 0.45);
    }

    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_color_handles_valid_and_invalid() {
        assert_eq!(parse_hex_color("#cba6f7"), Some((0xcb, 0xa6, 0xf7)));
        assert_eq!(parse_hex_color("7aa2f7"), Some((0x7a, 0xa2, 0xf7)));
        assert_eq!(parse_hex_color("  #00F0FF "), Some((0x00, 0xf0, 0xff)));
        assert_eq!(parse_hex_color("#fff"), None);
        assert_eq!(parse_hex_color("zzzzzz"), None);
        assert_eq!(parse_hex_color(""), None);
    }

    #[test]
    fn theme_for_config_dynamic_adjusts_alpha() {
        let mut cfg = AppConfig::default();
        cfg.theme = ThemeKind::CatppuccinMocha;
        cfg.bg_opacity = 0.86;
        cfg.dynamic_bar_mode = true;

        let desktop = theme_for_config_dynamic(&cfg, false);
        assert!(desktop.bg.a >= 0.18 && desktop.bg.a <= 0.55);

        let maxed = theme_for_config_dynamic(&cfg, true);
        assert!(maxed.bg.a >= 0.92 && maxed.bg.a <= 1.0);

        cfg.dynamic_bar_mode = false;
        let static_theme = theme_for_config_dynamic(&cfg, false);
        assert!((static_theme.bg.a - 0.86).abs() < 0.001);
    }

    #[test]
    fn new_signature_themes_have_expected_accents() {
        let cat = theme_for(ThemeKind::CatppuccinMocha);
        assert_eq!(cat.dwm_border_colorref, colorref(203, 166, 247));

        let tokyo = theme_for(ThemeKind::TokyoNight);
        assert_eq!(tokyo.dwm_border_colorref, colorref(122, 162, 247));
    }
}
