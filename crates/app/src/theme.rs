//! Colours and widget style: dark, quiet controls around white paper.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Stroke, TextStyle, vec2};
use std::sync::Arc;

pub const PAPER: Color32 = Color32::from_rgb(0xFD, 0xFD, 0xFB);
pub const DESK: Color32 = Color32::from_rgb(0xB9, 0xBE, 0xC6);
pub const INK: Color32 = Color32::from_rgb(0x14, 0x16, 0x1A);
pub const RULE: Color32 = Color32::from_rgb(0xD5, 0xD9, 0xDF);
pub const ACCENT: Color32 = Color32::from_rgb(0x1F, 0x6F, 0xEB);
pub const SECOND: Color32 = Color32::from_rgb(0x1B, 0x8A, 0x5A);
const THIRD: Color32 = Color32::from_rgb(0x7B, 0x3F, 0xC4);
const FOURTH: Color32 = Color32::from_rgb(0x96, 0x66, 0x00);
/// The playing position.
pub const RECORDING: Color32 = Color32::from_rgb(0xD0, 0x20, 0x30);
pub const PLAYING: Color32 = Color32::from_rgb(0xE0, 0x5A, 0x1C);
/// For what can't be undone.
/// Notes that can't be played, and those that not everyone can.
pub const BEYOND: Color32 = Color32::from_rgb(0xD0, 0x21, 0x21);
pub const EXTREME: Color32 = Color32::from_rgb(0xB8, 0x72, 0x00);
pub const DANGER: Color32 = Color32::from_rgb(0xC0, 0x36, 0x36);
pub const BAR: Color32 = Color32::from_rgb(0x22, 0x26, 0x2D);
const RAISED: Color32 = Color32::from_rgb(0x32, 0x38, 0x42);
const HOVER: Color32 = Color32::from_rgb(0x40, 0x48, 0x55);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEF, 0xF3);
pub const FAINT: Color32 = Color32::from_rgb(0x9C, 0xA5, 0xB2);

/// Smallest comfortable touch target.
pub const TOUCH: f32 = 44.0;

pub fn voice(v: usize) -> Color32 {
    [ACCENT, SECOND, THIRD, FOURTH][v % 4]
}

pub fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let roman = FontData::from_static(include_bytes!("../../../assets/fonts/OldStandard-400-normal.ttf"));
    fonts.font_data.insert("old-standard".into(), Arc::new(roman));
    // Music fonts centre accidentals on the baseline; text wants them raised.
    let raised = FontTweak { y_offset_factor: -0.3, ..Default::default() };
    let bravura = FontData::from_static(include_bytes!("../../../assets/fonts/Bravura.otf")).tweak(raised);
    fonts.font_data.insert("bravura".into(), Arc::new(bravura));
    // The interface font has no flats or sharps; the music font does.
    let mut title = vec!["old-standard".to_string()];
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        title.extend(family.iter().cloned());
        family.push("bravura".into());
    }
    fonts.families.insert(FontFamily::Name("title".into()), title);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.interact_size = vec2(TOUCH, 36.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.menu_margin = 8.0.into();
        for (style, size) in [(TextStyle::Body, 15.0), (TextStyle::Button, 15.0), (TextStyle::Small, 12.0), (TextStyle::Heading, 20.0)] {
            s.text_styles.insert(style, FontId::proportional(size));
        }
        let v = &mut s.visuals;
        v.panel_fill = BAR;
        v.window_fill = BAR;
        v.window_stroke = Stroke::new(1.0, HOVER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = Color32::from_rgb(0x16, 0x19, 0x1E);
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, RAISED);
        for (w, fill) in [
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, HOVER),
            (&mut v.widgets.open, HOVER),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = CornerRadius::same(8);
            w.expansion = 0.0;
        }
        // Keyboard focus must be visible.
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x5B, 0x66, 0x77));
    });
}
