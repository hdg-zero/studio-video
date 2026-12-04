//! The look of the web UI (`crates/chronophone-ui/style/base.css`): dark, dense but airy, one
//! accent colour (the capsules' amber); Space Grotesk for text, JetBrains Mono for code.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::sync::Arc;

/// `--bg`.
pub const BG: Color32 = Color32::from_rgb(0x0b, 0x0e, 0x14);
/// `--panel`.
pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x17, 0x21);
/// `--panel-2`.
pub const PANEL_2: Color32 = Color32::from_rgb(0x18, 0x1e, 0x2a);
/// `--panel-3`.
pub const PANEL_3: Color32 = Color32::from_rgb(0x1f, 0x26, 0x33);
/// `--line`.
pub const LINE: Color32 = Color32::from_rgb(0x25, 0x2d, 0x3c);
/// `--line-2`.
pub const LINE_2: Color32 = Color32::from_rgb(0x32, 0x3b, 0x4d);
/// `--text`.
pub const TEXT: Color32 = Color32::from_rgb(0xeb, 0xe8, 0xe1);
/// `--muted`.
pub const MUTED: Color32 = Color32::from_rgb(0x8d, 0x96, 0xa8);
/// `--accent`.
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0xb3, 0x5c);
/// `--accent-ink`.
pub const ACCENT_INK: Color32 = Color32::from_rgb(0x1b, 0x12, 0x06);
/// `--ok`.
pub const OK: Color32 = Color32::from_rgb(0x5f, 0xd3, 0xa0);
/// `--warn`.
pub const WARN: Color32 = Color32::from_rgb(0xf5, 0xc2, 0x6b);
/// `--bad`.
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
/// `--info`.
pub const INFO: Color32 = Color32::from_rgb(0x8f, 0xb3, 0xff);
/// `--radius`.
pub const RADIUS: u8 = 10;

/// The semibold face, for titles and buttons.
pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

macro_rules! font {
    ($file:literal) => {
        Arc::new(FontData::from_static(include_bytes!(concat!("../../../assets/fonts/", $file))))
    };
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let data = [
        ("space-grotesk", font!("space-grotesk-latin-400-normal.ttf")),
        ("space-grotesk-ext", font!("space-grotesk-latin-ext-400-normal.ttf")),
        ("space-grotesk-600", font!("space-grotesk-latin-600-normal.ttf")),
        ("space-grotesk-ext-600", font!("space-grotesk-latin-ext-600-normal.ttf")),
        ("inter-symbols", font!("inter-symbols-400-normal.otf")),
        ("inter-symbols-600", font!("inter-symbols-600-normal.otf")),
        ("jetbrains-mono", font!("jetbrains-mono-latin-400-normal.ttf")),
        ("jetbrains-mono-ext", font!("jetbrains-mono-latin-ext-400-normal.ttf")),
    ];
    for (name, font) in data {
        fonts.font_data.insert(name.into(), font);
    }
    // the symbols (arrows, ≈, ✓…) come from Inter, the rest of Unicode from egui's own faces
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain =
        |faces: &[&str]| faces.iter().map(|f| (*f).to_owned()).chain(fallback.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, chain(&["space-grotesk", "space-grotesk-ext", "inter-symbols"]));
    fonts.families.insert(strong(), chain(&["space-grotesk-600", "space-grotesk-ext-600", "inter-symbols-600"]));
    let mut mono = vec!["jetbrains-mono".to_owned(), "jetbrains-mono-ext".to_owned(), "inter-symbols".to_owned()];
    mono.extend(fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts
}

/// Installs the fonts and the colours.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(RADIUS);
        v.menu_corner_radius = CornerRadius::same(RADIUS);
        v.extreme_bg_color = PANEL_2;
        v.faint_bg_color = PANEL_2;
        v.text_edit_bg_color = Some(PANEL_2);
        v.hyperlink_color = INFO;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.selection.bg_fill = ACCENT.linear_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        let radius = CornerRadius::same(8);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = PANEL_3;
        w.inactive.weak_bg_fill = PANEL_3;
        w.inactive.bg_stroke = Stroke::new(1.0, LINE_2);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = LINE_2;
        w.hovered.weak_bg_fill = LINE_2;
        w.hovered.bg_stroke = Stroke::new(1.0, MUTED);
        w.hovered.fg_stroke = Stroke::new(1.5, TEXT);
        w.active.bg_fill = LINE_2;
        w.active.weak_bg_fill = LINE_2;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.5, TEXT);
        w.open.bg_fill = PANEL_3;
        w.open.weak_bg_fill = PANEL_3;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = radius;
        }
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style.text_styles.insert(egui::TextStyle::Button, egui::FontId::new(14.0, strong()));
        style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::new(22.0, strong()));
        style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
    });
}

/// A heading of a panel (`h2`, 15 px semibold).
pub fn h2(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).font(egui::FontId::new(15.0, strong()))
}

/// Muted text.
pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(MUTED)
}

/// Muted small text.
pub fn small(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(MUTED).small()
}

/// A paragraph mixing plain and bold runs, wrapped as one text.
pub fn rich(ui: &mut egui::Ui, parts: &[(&str, bool)]) {
    let mut job = egui::text::LayoutJob::default();
    for (text, bold) in parts {
        let font = if *bold { egui::FontId::new(14.0, strong()) } else { egui::FontId::proportional(14.0) };
        job.append(text, 0.0, egui::TextFormat { font_id: font, color: TEXT, ..Default::default() });
    }
    ui.add(egui::Label::new(job).wrap());
}

/// A small round mark of `colour`.
pub fn dot(ui: &mut egui::Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, colour);
}

/// A panel (`.panel`): background, border, rounded corners, padding.
pub fn panel() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(16))
}

/// The main button of a form (`.btn-primary`).
pub fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(ACCENT_INK)).fill(ACCENT)
}
