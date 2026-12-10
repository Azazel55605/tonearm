//! Design tokens for native (Rust-drawn) surfaces such as tray icons,
//! notifications or a future native UI.
//!
//! Generated from ui/packages/design/tokens.json by scripts/build-tokens.ts. Do not edit.

/// An sRGB colour with straight (non-premultiplied) alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel (255 = opaque).
    pub a: u8,
}

impl Rgba {
    /// Creates a colour.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// `#141312`
pub const COLOR_BASE_PLINTH: Rgba = Rgba::new(20, 19, 18, 255);
/// `#0d0c0b`
pub const COLOR_BASE_PLINTH_DEEP: Rgba = Rgba::new(13, 12, 11, 255);
/// `#1c1a18`
pub const COLOR_BASE_PLINTH_RAISED: Rgba = Rgba::new(28, 26, 24, 255);
/// `rgba(0, 0, 0, 0.22)`
pub const COLOR_BASE_WELL: Rgba = Rgba::new(0, 0, 0, 56);
/// `#f0ebe4`
pub const COLOR_TEXT_PRIMARY: Rgba = Rgba::new(240, 235, 228, 255);
/// `#bab2a8`
pub const COLOR_TEXT_SECONDARY: Rgba = Rgba::new(186, 178, 168, 255);
/// `#aca49c`
pub const COLOR_TEXT_TERTIARY: Rgba = Rgba::new(172, 164, 156, 255);
/// `#6b655f`
pub const COLOR_TEXT_DISABLED: Rgba = Rgba::new(107, 101, 95, 255);
/// `#ffffff`
pub const COLOR_TEXT_MAX: Rgba = Rgba::new(255, 255, 255, 255);
/// `#a3c2de`
pub const COLOR_ACCENT_DEFAULT: Rgba = Rgba::new(163, 194, 222, 255);
/// `#c6d9eb`
pub const COLOR_ACCENT_STRONG: Rgba = Rgba::new(198, 217, 235, 255);
/// `#0f161d`
pub const COLOR_ACCENT_ON: Rgba = Rgba::new(15, 22, 29, 255);
/// `rgba(163, 194, 222, 0.14)`
pub const COLOR_ACCENT_WASH: Rgba = Rgba::new(163, 194, 222, 36);
/// `#7dd39f`
pub const COLOR_STATUS_BIT_PERFECT: Rgba = Rgba::new(125, 211, 159, 255);
/// `#aea79f`
pub const COLOR_STATUS_UNKNOWN: Rgba = Rgba::new(174, 167, 159, 255);
/// `#eca94e`
pub const COLOR_STATUS_MODIFIED: Rgba = Rgba::new(236, 169, 78, 255);
/// `#f6857a`
pub const COLOR_STATUS_PROBLEM: Rgba = Rgba::new(246, 133, 122, 255);
/// `#7cc7e0`
pub const COLOR_RECEIVER_PLAYING: Rgba = Rgba::new(124, 199, 224, 255);
/// `#a9d27e`
pub const COLOR_RECEIVER_AVAILABLE: Rgba = Rgba::new(169, 210, 126, 255);
/// `#e9b562`
pub const COLOR_RECEIVER_BUSY: Rgba = Rgba::new(233, 181, 98, 255);
/// `#ef9488`
pub const COLOR_RECEIVER_OFFLINE: Rgba = Rgba::new(239, 148, 136, 255);
/// `#aea79f`
pub const COLOR_RECEIVER_UNKNOWN: Rgba = Rgba::new(174, 167, 159, 255);
/// `rgba(255, 246, 236, 0.08)`
pub const COLOR_LINE_HAIRLINE: Rgba = Rgba::new(255, 246, 236, 20);
/// `rgba(255, 246, 236, 0.16)`
pub const COLOR_LINE_STRONG: Rgba = Rgba::new(255, 246, 236, 41);
/// `rgba(0, 0, 0, 0.8)`
pub const COLOR_SHADOW_STRONG: Rgba = Rgba::new(0, 0, 0, 204);
/// `rgba(0, 0, 0, 0.5)`
pub const COLOR_SHADOW_SOFT: Rgba = Rgba::new(0, 0, 0, 128);
/// `rgba(8, 7, 6, 0.55)`
pub const COLOR_SCRIM: Rgba = Rgba::new(8, 7, 6, 140);
/// `rgba(26, 23, 21, 0.72)`
pub const GLASS_TINT_THIN: Rgba = Rgba::new(26, 23, 21, 184);
/// `rgba(24, 22, 20, 0.76)`
pub const GLASS_TINT_REGULAR: Rgba = Rgba::new(24, 22, 20, 194);
/// `rgba(20, 18, 17, 0.82)`
pub const GLASS_TINT_THICK: Rgba = Rgba::new(20, 18, 17, 209);
/// `rgba(255, 255, 255, 0.04)`
pub const GLASS_GRAIN_HIGHLIGHT: Rgba = Rgba::new(255, 255, 255, 10);
/// `rgba(255, 246, 236, 0.10)`
pub const GLASS_EDGE: Rgba = Rgba::new(255, 246, 236, 26);
/// `rgba(255, 250, 244, 0.30)`
pub const GLASS_SPECULAR: Rgba = Rgba::new(255, 250, 244, 77);
/// `rgba(255, 250, 244, 0.035)`
pub const GLASS_SHEEN: Rgba = Rgba::new(255, 250, 244, 9);
/// `rgba(255, 250, 244, 0.07)`
pub const GLASS_INNER_LIGHT: Rgba = Rgba::new(255, 250, 244, 18);
/// `rgba(255, 250, 244, 0.55)`
pub const GLASS_RIM_BRIGHT: Rgba = Rgba::new(255, 250, 244, 140);
/// `rgba(255, 250, 244, 0.16)`
pub const GLASS_RIM_DIM: Rgba = Rgba::new(255, 250, 244, 41);
/// `#1c1a18`
pub const ART_DOMINANT: Rgba = Rgba::new(28, 26, 24, 255);
/// `#8a7f74`
pub const ART_VIBRANT: Rgba = Rgba::new(138, 127, 116, 255);
/// `rgba(13, 12, 11, 0.56)`
pub const IMMERSIVE_SCRIM: Rgba = Rgba::new(13, 12, 11, 143);
/// `composited`
pub const GLASS_SOLID_THIN: Rgba = Rgba::new(24, 22, 20, 255);
/// `composited`
pub const GLASS_SOLID_REGULAR: Rgba = Rgba::new(23, 21, 20, 255);
/// `composited`
pub const GLASS_SOLID_THICK: Rgba = Rgba::new(20, 18, 17, 255);
/// `4px`
pub const SPACE_1: f32 = 4.0;
/// `8px`
pub const SPACE_2: f32 = 8.0;
/// `12px`
pub const SPACE_3: f32 = 12.0;
/// `16px`
pub const SPACE_4: f32 = 16.0;
/// `20px`
pub const SPACE_5: f32 = 20.0;
/// `24px`
pub const SPACE_6: f32 = 24.0;
/// `32px`
pub const SPACE_8: f32 = 32.0;
/// `40px`
pub const SPACE_10: f32 = 40.0;
/// `48px`
pub const SPACE_12: f32 = 48.0;
/// `64px`
pub const SPACE_16: f32 = 64.0;
/// `80px`
pub const SPACE_20: f32 = 80.0;
/// `6px`
pub const RADIUS_XS: f32 = 6.0;
/// `10px`
pub const RADIUS_SM: f32 = 10.0;
/// `16px`
pub const RADIUS_MD: f32 = 16.0;
/// `24px`
pub const RADIUS_LG: f32 = 24.0;
/// `32px`
pub const RADIUS_XL: f32 = 32.0;
/// `999px`
pub const RADIUS_PILL: f32 = 999.0;
/// `264px`
pub const LAYOUT_SIDEBAR: f32 = 264.0;
/// `88px`
pub const LAYOUT_PLAYER_BAR: f32 = 88.0;
/// `64px`
pub const LAYOUT_MINI_PLAYER: f32 = 64.0;
/// `64px`
pub const LAYOUT_TAB_BAR: f32 = 64.0;
/// `44px`
pub const LAYOUT_TOUCH_TARGET: f32 = 44.0;
/// `1440px`
pub const LAYOUT_CONTENT_MAX: f32 = 1440.0;
