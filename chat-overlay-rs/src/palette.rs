use gpui::{App, rgb};
use gpui_component::{Theme, ThemeMode};

// Tiny Knight: parchment, steel-blue armor, and the deep blue visor.
pub const SURFACE: u32 = 0xfaf4e8;
pub const TITLE: u32 = 0xf5e8cf;
pub const PANEL: u32 = 0xfffcf6;
pub const INK: u32 = 0x243b4a;
pub const MUTED: u32 = 0x506775;
pub const BORDER: u32 = 0xcad5d7;
pub const DIVIDER: u32 = 0xebe4d6;
pub const GRIP: u32 = 0x7b929e;
pub const HOVER: u32 = 0xe8eff0;
pub const SELECTED: u32 = 0xd8e6eb;
pub const SENSITIVE_BG: u32 = 0x9fbac8;
pub const REPLACEMENT_BG: u32 = 0xf1d39a;
pub const REPLACEMENT_INK: u32 = 0x533b21;

pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Light, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = rgb(PANEL).into();
    theme.foreground = rgb(INK).into();
    theme.border = rgb(BORDER).into();
    theme.input = rgb(GRIP).into();
    theme.muted = rgb(0xf0e9db).into();
    theme.muted_foreground = rgb(MUTED).into();
    theme.primary = rgb(0x344e60).into();
    theme.primary_hover = rgb(0x426477).into();
    theme.primary_active = rgb(INK).into();
    theme.primary_foreground = rgb(PANEL).into();
    theme.secondary = rgb(0xf1e5cf).into();
    theme.secondary_hover = rgb(0xeaddc4).into();
    theme.secondary_active = rgb(0xe2d3b8).into();
    theme.secondary_foreground = rgb(INK).into();
    theme.ring = rgb(0x4f778a).into();
    theme.selection = rgb(SELECTED).into();
}
