use gpui::{BoxShadow, Hsla, px, rgb};

pub const CREAM: u32 = 0xFFFDF5;
pub const CREAM_WARM: u32 = 0xFFF5DB;
pub const PAPER: u32 = 0xFFFFFF;
pub const INK: u32 = 0x1A1A1A;
pub const INK_MUTED: u32 = 0x4A4A4A;
pub const BERRY: u32 = 0xFF8FAB;
pub const BERRY_DEEP: u32 = 0xFB6F92;
pub const BUTTER: u32 = 0xFFD166;
pub const MINT: u32 = 0x80ED99;
pub const LAVENDER: u32 = 0xBDB2FF;
pub const LAVENDER_SOFT: u32 = 0xE5E0FF;
pub const PEACH: u32 = 0xFFCAD4;
pub const SKY: u32 = 0xA0C4FF;
pub const CORAL_ERR: u32 = 0xFFADAD;

pub const FONT_UI: &str = "Microsoft YaHei UI";
pub const FONT_MONO: &str = "Cascadia Mono";

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn badge_palette(index: usize) -> Hsla {
    const PALETTE: [u32; 6] = [BERRY, BUTTER, PEACH, LAVENDER, SKY, MINT];
    color(PALETTE[index % PALETTE.len()])
}

pub fn shadow_brutal_sm() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(2.), px(2.), color(INK)).blur_radius(px(0.))]
}

pub fn shadow_brutal() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(4.), px(4.), color(INK)).blur_radius(px(0.))]
}

pub fn shadow_brutal_lg() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(6.), px(6.), color(INK)).blur_radius(px(0.))]
}
