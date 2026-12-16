//! Colours, sizes and fonts of the Teams light and dark themes (Fluent 2 tokens), kept in one place
//! so the look can be tuned against the original without touching layout code.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

static DARK: AtomicBool = AtomicBool::new(false);

/// Whether the dark theme is on (Settings → General → Appearance).
pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

fn pick(light: u32, dark: u32) -> Color32 {
    hex(if is_dark() { dark } else { light })
}

/// `light` or `dark`, for a colour of a single screen's own that the tokens don't cover.
pub fn either(light: Color32, dark: Color32) -> Color32 {
    if is_dark() { dark } else { light }
}

/// Each token is a function of the current theme: `name = light, dark`. The dark values are
/// the Fluent 2 dark ones Teams uses, with its brand ramp one step lighter so text and
/// buttons in the brand colour still read on the dark backgrounds.
macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident = $light:expr, $dark:expr;)*) => {
        $($(#[$doc])* pub fn $name() -> Color32 { pick($light, $dark) })*
    };
}

tokens! {
    brand = 0x5B5FC7, 0x7579EB;
    brand_tint = 0xE8EBFA, 0x333357;
    brand_tint_hover = 0xDCE0FA, 0x3D3E78;

    bg_1 = 0xFFFFFF, 0x292929;
    bg_3 = 0xF5F5F5, 0x1F1F1F;
    bg_4 = 0xF0F0F0, 0x1A1A1A;
    bg_5 = 0xEBEBEB, 0x141414;
    /// The chat list sits between the rail (bg_5) and the conversation (bg_3/bg_1), so the
    /// window steps from darker on the left to lighter on the right.
    list_bg = 0xF0F0F0, 0x1A1A1A;
    list_hover = 0xE6E6E6, 0x262626;
    bg_hover = 0xF5F5F5, 0x333333;
    bg_selected = 0xFFFFFF, 0x2E2E2E;

    fg_1 = 0x242424, 0xFFFFFF;
    fg_2 = 0x424242, 0xD6D6D6;
    fg_3 = 0x616161, 0xADADAD;
    fg_4 = 0x707070, 0x999999;
    fg_on_brand = 0xFFFFFF, 0xFFFFFF;
    fg_error = 0xC50F1F, 0xDC626D;
    bg_error = 0xFDF3F4, 0x3F1011;

    stroke_1 = 0xD1D1D1, 0x666666;
    stroke_2 = 0xE0E0E0, 0x3D3D3D;
}

pub const TITLE_BAR_H: f32 = 48.0;
pub const RAIL_W: f32 = 68.0;
pub const LIST_W: f32 = 320.0;
pub const RADIUS: u8 = 4;
pub const RADIUS_L: u8 = 8;

pub const SEMIBOLD: &str = "semibold";

pub fn body() -> FontId {
    FontId::new(14.0, FontFamily::Proportional)
}
pub fn caption() -> FontId {
    FontId::new(12.0, FontFamily::Proportional)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Segoe UI is what Teams uses; it ships with Windows only, so elsewhere we fall back to
/// Noto Sans (closest metrics among the common Linux fonts) and then egui's own font.
fn first_readable(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = first_readable(&[
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/msttcorefonts/segoeui.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/System/Library/Fonts/SFNS.ttf",
    ]);
    let semibold = first_readable(&[
        "C:\\Windows\\Fonts\\seguisb.ttf",
        "/usr/share/fonts/truetype/msttcorefonts/seguisb.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
        "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
    ]);

    let mut semibold_family: Vec<String> = Vec::new();
    if let Some(bytes) = regular {
        fonts
            .font_data
            .insert("ui-regular".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui-regular".into());
    }
    if let Some(bytes) = semibold {
        fonts
            .font_data
            .insert("ui-semibold".into(), FontData::from_owned(bytes).into());
        semibold_family.push("ui-semibold".into());
    }
    // Noto Sans has no box-drawing characters (│ ├ └, the folder trees people paste); egui's
    // own monospace font does, so it backs up the text fonts.
    if fonts.font_data.contains_key("Hack") {
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        if !prop.iter().any(|f| f == "Hack") {
            prop.push("Hack".into());
        }
    }
    // Keep egui's fonts after ours for glyphs (emoji, symbols) ours lack.
    semibold_family.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold_family);
    ctx.set_fonts(fonts);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
        style.text_styles.insert(egui::TextStyle::Body, body());
        style.text_styles.insert(egui::TextStyle::Button, body());
        style.text_styles.insert(egui::TextStyle::Small, caption());
        style
            .text_styles
            .insert(egui::TextStyle::Heading, strong(20.0));
    });
    apply_visuals(ctx);
}

/// Switches between the light and the dark theme; cheap to call every frame.
pub fn set_dark(ctx: &egui::Context, dark: bool) {
    if DARK.swap(dark, Ordering::Relaxed) != dark {
        apply_visuals(ctx);
    }
}

/// Text selection's background, as the theme has it.
pub fn selection() -> Color32 {
    brand_tint_hover()
}

fn apply_visuals(ctx: &egui::Context) {
    ctx.style_mut(|style| {
        style.visuals = if is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        style.visuals.panel_fill = bg_3();
        style.visuals.window_fill = bg_1();
        style.visuals.extreme_bg_color = bg_1();
        style.visuals.override_text_color = Some(fg_1());
        style.visuals.selection.bg_fill = selection();
        style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, brand());
        style.visuals.hyperlink_color = brand();
        style.visuals.widgets.hovered.bg_fill = bg_hover();
        style.visuals.widgets.hovered.weak_bg_fill = bg_hover();
        style.visuals.text_cursor.stroke = egui::Stroke::new(1.5_f32, fg_1());
        if is_dark() {
            // egui's own dark greys are lighter than Teams'; the light theme keeps
            // egui's defaults for these, as it always has.
            style.visuals.window_stroke = egui::Stroke::new(1.0_f32, stroke_2());
            style.visuals.faint_bg_color = bg_4();
            style.visuals.code_bg_color = bg_4();
            style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, stroke_2());
            style.visuals.widgets.noninteractive.bg_fill = bg_3();
            style.visuals.widgets.inactive.bg_fill = bg_hover();
            style.visuals.widgets.inactive.weak_bg_fill = bg_hover();
            style.visuals.widgets.active.bg_fill = list_hover();
            style.visuals.widgets.active.weak_bg_fill = list_hover();
        }
    });
}

/// Initials avatars: Teams picks one of a fixed set of colour pairs from the name.
const AVATAR_COLOURS: [(u32, u32); 8] = [
    (0xF1BBBC, 0x751D1F),
    (0xF9E2AE, 0x835B00),
    (0xCAEAD8, 0x0C5E2E),
    (0xC7E0F4, 0x0F548C),
    (0xD7D6F2, 0x3A3880),
    (0xEFD9FC, 0x5C2E91),
    (0xF7D5E8, 0x7A1A50),
    (0xE0DEDC, 0x484644),
];

/// The pair is (background, letters); the dark theme swaps them, as Teams does.
pub fn avatar_colours(name: &str) -> (Color32, Color32) {
    let h = name
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33).wrapping_add(b as u32));
    let (bg, fg) = AVATAR_COLOURS[(h as usize) % AVATAR_COLOURS.len()];
    if is_dark() {
        (hex(fg), hex(bg))
    } else {
        (hex(bg), hex(fg))
    }
}

pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| w.chars().next().is_some_and(|c| c.is_alphanumeric()))
        .collect();
    let mut s = String::new();
    if let Some(first) = words.first() {
        s.extend(
            first
                .chars()
                .next()
                .map(|c| c.to_uppercase().next().unwrap_or(c)),
        );
    }
    if words.len() > 1 {
        if let Some(last) = words.last() {
            s.extend(
                last.chars()
                    .next()
                    .map(|c| c.to_uppercase().next().unwrap_or(c)),
            );
        }
    }
    if s.is_empty() { "?".into() } else { s }
}

/// A small "×" close/remove button (Fluent "dismiss" icon; the fonts have no "✕" glyph).
pub fn close_button(ui: &mut egui::Ui, size: f32, colour: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(RADIUS), bg_4());
    }
    let icon = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat((size * 0.6).round()));
    crate::icons::paint(ui, icon, crate::icons::Icon::Dismiss, colour);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The app's mark (same drawing as packaging/com.hawwwran.notteams.svg): two overlapping
/// rounded squares in the brand colours with an "N".
pub fn logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    paint_logo(ui.painter(), rect, 1.0);
    resp
}

/// Paints the mark into `rect` (square) with the given opacity.
pub fn paint_logo(p: &egui::Painter, rect: egui::Rect, opacity: f32) {
    let u = rect.width() / 64.0;
    let at = |x: f32, y: f32| rect.min + egui::vec2(x * u, y * u);
    let radius = egui::CornerRadius::same((10.0 * u).round().min(255.0) as u8);
    let c = |colour: Color32| colour.gamma_multiply(opacity);
    p.rect_filled(
        egui::Rect::from_min_max(at(18.0, 4.0), at(60.0, 46.0)),
        radius,
        c(brand_tint_hover()),
    );
    p.rect_filled(
        egui::Rect::from_min_max(at(4.0, 18.0), at(46.0, 60.0)),
        radius,
        c(brand()),
    );
    // The "N": two bars and a diagonal (the SVG's single path, split into convex parts).
    let none = egui::Stroke::NONE;
    let white = c(fg_on_brand());
    p.add(egui::Shape::convex_polygon(
        vec![
            at(13.0, 27.0),
            at(19.0, 27.0),
            at(19.0, 51.0),
            at(13.0, 51.0),
        ],
        white,
        none,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![
            at(31.0, 27.0),
            at(37.0, 27.0),
            at(37.0, 51.0),
            at(31.0, 51.0),
        ],
        white,
        none,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![
            at(13.0, 27.0),
            at(19.0, 27.0),
            at(37.0, 51.0),
            at(31.0, 51.0),
        ],
        white,
        none,
    ));
}

/// Texture filtering for pictures shown smaller than they are (photos, chat pictures, emoji):
/// linear filtering plus mipmaps, so shrinking them doesn't alias into jagged pixels.
pub const SMOOTH: egui::TextureOptions = egui::TextureOptions {
    magnification: egui::TextureFilter::Linear,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::ClampToEdge,
    mipmap_mode: Some(egui::TextureFilter::Linear),
};
