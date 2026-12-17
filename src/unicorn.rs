//! Unicorn mode (Settings → General → Appearance), a playful look for the main window: a
//! rainbow top bar, a pastel wash over the window and emoji friends
//! in its empty corners, sparkles that trail the pointer and burst from every click, and a
//! unicorn that gallops across the window on a rainbow when a message is sent. Nothing here
//! takes input. The window repaints for the animations only while one plays, so an idle
//! window stays as light as without it.
//!
//! With the dark theme it turns into its night side: the rainbow goes to dried blood, rust and
//! bile, blood drips from the top bar, the window's edges darken, embers rise behind the
//! pointer and clicks spatter blood, the friends are skulls, bats and ghosts, a pair of eyes
//! in the rail follows the pointer (blinking every few seconds, the one repaint an idle
//! window gets here), and a red-eyed nightmare glides across the window.

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Stroke, Vec2};

use crate::emoji::Icons;
use crate::theme;

/// UNICORN: unicorn mode for this run only (never saved), for screenshots of it.
pub fn forced() -> bool {
    crate::brand::env("UNICORN").is_some()
}

/// Coral, peach, lemon, mint, sky, periwinkle, lavender, pink.
const RAINBOW: [(u8, u8, u8); 8] = [
    (255, 138, 128),
    (255, 196, 140),
    (255, 236, 140),
    (170, 240, 170),
    (140, 225, 255),
    (160, 180, 255),
    (205, 170, 255),
    (255, 160, 215),
];
/// The rainbow after dark: dried blood, rust, embers, bile, mould, bruise, nightshade, wine.
const NIGHT: [(u8, u8, u8); 8] = [
    (110, 8, 14),
    (150, 45, 20),
    (190, 85, 15),
    (120, 130, 35),
    (55, 85, 55),
    (75, 30, 95),
    (45, 15, 60),
    (135, 10, 45),
];

/// How strongly the top bar and the wash show the rainbow (0-255).
const BAR_ALPHA: u8 = 190;
const WASH_ALPHA: u8 = 24;
const FRIEND_SIZE: f32 = 26.0;
/// Rainbow letters for headings: deeper than the pastels, so they read on white.
const INK: [Color32; 7] = [
    Color32::from_rgb(232, 69, 107),
    Color32::from_rgb(240, 130, 40),
    Color32::from_rgb(214, 160, 20),
    Color32::from_rgb(59, 170, 92),
    Color32::from_rgb(31, 160, 196),
    Color32::from_rgb(79, 107, 237),
    Color32::from_rgb(155, 89, 208),
];
/// The night's letters, light enough to read on the dark theme: blood, ember, bile, a ghostly
/// green, bone, bruise, wine.
const NIGHT_INK: [Color32; 7] = [
    Color32::from_rgb(214, 40, 57),
    Color32::from_rgb(230, 110, 40),
    Color32::from_rgb(180, 190, 60),
    Color32::from_rgb(120, 180, 130),
    Color32::from_rgb(200, 190, 160),
    Color32::from_rgb(170, 110, 220),
    Color32::from_rgb(200, 50, 120),
];
/// Text selection in unicorn mode, by day and by night.
const SELECTION: Color32 = Color32::from_rgb(255, 196, 230);
const NIGHT_SELECTION: Color32 = Color32::from_rgb(100, 12, 30);
const BLOOD: Color32 = Color32::from_rgb(120, 6, 16);

/// A sparkle lives this long, in seconds.
const SPARKLE_LIFE: f64 = 0.8;
/// A new pointer sparkle every this many pixels of movement.
const TRAIL_STEP: f32 = 14.0;
const MAX_SPARKLES: usize = 120;
const BURST: usize = 12;
/// How long the unicorn takes to cross the window, in seconds; the nightmare takes its time.
const GALLOP_SECS: f64 = 2.4;
const NIGHTMARE_SECS: f64 = 3.6;
const GALLOP_SIZE: f32 = 44.0;
/// The rail's eyes blink once every this many seconds, for this long.
const BLINK_EVERY: f64 = 6.5;
const BLINK: f64 = 0.18;

/// Whether unicorn mode shows its night side: the dark theme is on.
fn night() -> bool {
    theme::is_dark()
}

fn palette() -> &'static [(u8, u8, u8); 8] {
    if night() { &NIGHT } else { &RAINBOW }
}

/// A left-to-right rainbow over `rect`, each colour leaning one step to the right at the
/// bottom, so the bands run diagonally.
fn rainbow(rect: Rect, alpha: u8) -> Mesh {
    let colours = palette();
    let colour = |i: usize| {
        let (r, g, b) = colours[i.min(colours.len() - 1)];
        Color32::from_rgba_unmultiplied(r, g, b, alpha)
    };
    let mut mesh = Mesh::default();
    let columns = colours.len() - 1;
    for i in 0..=columns {
        let x = rect.left() + rect.width() * i as f32 / columns as f32;
        mesh.colored_vertex(Pos2::new(x, rect.top()), colour(i));
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), colour(i + 1));
    }
    for i in 0..columns as u32 {
        let (top, bottom, next_top, next_bottom) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(top, bottom, next_top);
        mesh.add_triangle(next_top, bottom, next_bottom);
    }
    mesh
}

/// The top bar's background; paint it before the bar's contents. At night blood drips from
/// its lower edge over whatever is below.
pub fn top_bar(painter: &Painter, bar: Rect) {
    painter.add(rainbow(bar, BAR_ALPHA));
    if night() {
        // egui paints a layer that isn't an area after all the areas of its order, so on a
        // Background layer the drips come right after the panels and under every window,
        // dialog and popup.
        let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("unicorn-drips"));
        drips(&painter.ctx().layer_painter(layer), bar);
    }
}

fn foreground(name: &'static str) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, egui::Id::new(name))
}

/// Blood hanging from `bar`'s lower edge, each drip at its own spot and length every frame;
/// none over the rail, whose badges sit right under the bar.
fn drips(painter: &Painter, bar: Rect) {
    const STEP: f32 = 46.0;
    let y = bar.bottom() - 1.0;
    let mut x = bar.left() + theme::RAIL_W + 12.0;
    let mut k = 0u32;
    while x < bar.right() - 10.0 {
        let h = hash(&format!("drip{k}"));
        if !h.is_multiple_of(3) {
            let at = x + (h >> 4) as f32 % STEP * 0.8;
            let width = 2.5 + ((h >> 10) % 4) as f32 * 0.7;
            let length = 5.0 + ((h >> 14) % 11) as f32;
            let end = Pos2::new(at, y + length);
            painter.line_segment([Pos2::new(at, y), end], Stroke::new(width, BLOOD));
            painter.circle_filled(end, width * 0.75, BLOOD);
        }
        x += STEP;
        k += 1;
    }
}

/// Over the whole window, above everything else, leaving text readable: by day a pastel
/// tint, by night a faint red with the edges sinking into the dark.
fn wash(ctx: &egui::Context) {
    let painter = ctx.layer_painter(foreground("unicorn-wash"));
    let screen = ctx.content_rect();
    if !night() {
        painter.add(rainbow(screen, WASH_ALPHA));
        return;
    }
    painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(110, 0, 10, 10));
    let dark = Color32::from_black_alpha(75);
    let inner = screen.shrink2(screen.size() * 0.2);
    let mut mesh = Mesh::default();
    for (outer, inner) in [
        (screen.left_top(), inner.left_top()),
        (screen.right_top(), inner.right_top()),
        (screen.right_bottom(), inner.right_bottom()),
        (screen.left_bottom(), inner.left_bottom()),
    ] {
        mesh.colored_vertex(outer, dark);
        mesh.colored_vertex(inner, Color32::TRANSPARENT);
    }
    for i in 0..4u32 {
        let (o, n) = (2 * i, 2 * ((i + 1) % 4));
        mesh.add_triangle(o, o + 1, n);
        mesh.add_triangle(n, o + 1, n + 1);
    }
    painter.add(mesh);
}

fn rgb(i: usize) -> Color32 {
    let colours = palette();
    let (r, g, b) = colours[i % colours.len()];
    Color32::from_rgb(r, g, b)
}

/// A four-pointed sparkle: two thin diamonds crossed (each convex, as egui fills).
fn sparkle(painter: &Painter, at: Pos2, size: f32, colour: Color32) {
    let long = size;
    let thin = size * 0.28;
    for (w, h) in [(thin, long), (long, thin)] {
        let points = vec![
            at + Vec2::new(0.0, -h),
            at + Vec2::new(w, 0.0),
            at + Vec2::new(0.0, h),
            at + Vec2::new(-w, 0.0),
        ];
        painter.add(egui::Shape::convex_polygon(points, colour, Stroke::NONE));
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mote {
    Sparkle,
    /// Rises from the pointer, glowing and then going to ash.
    Ember,
    /// Spatters from a click and falls.
    Blood,
}

struct Sparkle {
    at: Pos2,
    velocity: Vec2,
    born: f64,
    size: f32,
    colour: usize,
    mote: Mote,
}

impl Sparkle {
    fn position(&self, age: f32) -> Pos2 {
        let fall = if self.mote == Mote::Blood { 520.0 } else { 0.0 };
        self.at + self.velocity * age + Vec2::new(0.0, 0.5 * fall * age * age)
    }

    fn paint(&self, painter: &Painter, now: f64) {
        let age = (now - self.born) as f32;
        let left = 1.0 - age / SPARKLE_LIFE as f32;
        let at = self.position(age);
        match self.mote {
            Mote::Sparkle => sparkle(
                painter,
                at,
                self.size * (0.5 + 0.5 * left),
                rgb(self.colour).gamma_multiply(left),
            ),
            Mote::Ember => {
                let hot = Color32::from_rgb(255, 120 + (self.colour as u8 % 4) * 25, 30);
                let colour = Color32::from_gray(90).lerp_to_gamma(hot, left * left);
                painter.circle_filled(
                    at,
                    self.size * 0.35 * (0.4 + 0.6 * left),
                    colour.gamma_multiply(left.sqrt()),
                );
            }
            Mote::Blood => {
                painter.circle_filled(at, self.size * 0.45, BLOOD.gamma_multiply(0.4 + 0.6 * left));
            }
        }
    }
}

/// The animated part, kept across frames by the window.
#[derive(Default)]
pub struct Unicorn {
    sparkles: Vec<Sparkle>,
    last_spawn: Option<Pos2>,
    gallop_from: Option<f64>,
    gallop_wanted: bool,
    was_on: bool,
    /// The text selection has unicorn mode's colour.
    styled: bool,
    seed: u32,
    colour: usize,
}

impl Unicorn {
    /// Sends the unicorn across the window on its next frame (a message was just sent).
    pub fn celebrate(&mut self) {
        self.gallop_wanted = true;
    }

    /// A number in 0..1, different each call (xorshift; nothing here needs real randomness).
    fn random(&mut self) -> f32 {
        let mut x = self.seed.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x % 10_000) as f32 / 10_000.0
    }

    fn spawn(&mut self, at: Pos2, now: f64, speed: f32, mote: Mote) {
        let angle = self.random() * std::f32::consts::TAU;
        let drift = match mote {
            Mote::Sparkle => Vec2::new(0.0, 18.0),
            Mote::Ember => Vec2::new(0.0, -40.0),
            Mote::Blood => Vec2::new(0.0, -90.0),
        };
        let velocity = Vec2::angled(angle) * speed * (0.4 + self.random()) + drift;
        let size = 4.0 + self.random() * 5.0;
        self.colour = (self.colour + 1) % RAINBOW.len();
        self.sparkles.push(Sparkle {
            at,
            velocity,
            born: now,
            size,
            colour: self.colour,
            mote,
        });
        if self.sparkles.len() > MAX_SPARKLES {
            self.sparkles.remove(0);
        }
    }

    /// Call once a frame with whether unicorn mode is on, before the panels (which ask
    /// `on`); paints above everything else.
    pub fn frame(&mut self, ctx: &egui::Context, on: bool, icons: &mut Icons) {
        ctx.data_mut(|d| d.insert_temp(on_id(), on));
        self.style(ctx, on);
        if !on {
            self.sparkles.clear();
            self.gallop_from = None;
            self.gallop_wanted = false;
            self.was_on = false;
            return;
        }
        let now = ctx.input(|i| i.time);
        if !self.was_on {
            // Turning it on is worth a gallop too.
            self.was_on = true;
            self.gallop_wanted = true;
            self.seed = (now * 1000.0) as u32 | 1;
        }
        if std::mem::take(&mut self.gallop_wanted) {
            self.gallop_from = Some(now);
        }
        let night = night();
        let crossing = if night { NIGHTMARE_SECS } else { GALLOP_SECS };
        wash(ctx);

        let (pointer, clicked, moving) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.any_click(),
                i.pointer.is_moving(),
            )
        });
        if let Some(at) = pointer {
            if clicked {
                for _ in 0..BURST {
                    self.spawn(
                        at,
                        now,
                        if night { 90.0 } else { 120.0 },
                        if night { Mote::Blood } else { Mote::Sparkle },
                    );
                }
            } else if moving
                && self
                    .last_spawn
                    .is_none_or(|last| last.distance(at) >= TRAIL_STEP)
            {
                self.spawn(
                    at,
                    now,
                    25.0,
                    if night { Mote::Ember } else { Mote::Sparkle },
                );
                self.last_spawn = Some(at);
            }
        }
        self.sparkles.retain(|s| now - s.born < SPARKLE_LIFE);

        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("unicorn-sparkles"),
        ));
        for s in &self.sparkles {
            s.paint(&painter, now);
        }
        if let Some(from) = self.gallop_from {
            let t = (now - from) / crossing;
            if t >= 1.0 {
                self.gallop_from = None;
            } else if night {
                nightmare(&painter, ctx, icons, t as f32);
            } else {
                gallop(&painter, ctx, icons, t as f32);
            }
        }
        if !self.sparkles.is_empty() || self.gallop_from.is_some() {
            ctx.request_repaint();
        }
    }

    /// Unicorn mode's text selection while on; the theme's own colour back when turned off.
    /// Checked every frame, as the theme puts its own back when it switches.
    fn style(&mut self, ctx: &egui::Context, on: bool) {
        if on || self.styled {
            let wanted = if on { selection() } else { theme::selection() };
            if ctx.style().visuals.selection.bg_fill != wanted {
                ctx.style_mut(|s| s.visuals.selection.bg_fill = wanted);
            }
        }
        self.styled = on;
    }
}

fn selection() -> Color32 {
    if night() { NIGHT_SELECTION } else { SELECTION }
}

/// The unicorn `t` (0..1) of the way across the window, right to left as it faces, hopping,
/// with a striped rainbow streaming behind it.
fn gallop(painter: &Painter, ctx: &egui::Context, icons: &mut Icons, t: f32) {
    let screen = ctx.content_rect();
    let start = screen.right() + GALLOP_SIZE;
    let end = screen.left() - GALLOP_SIZE - 260.0;
    let base = screen.top() + 140.0;
    let at = |t: f32| {
        let x = start + (end - start) * t;
        let hop = (t * std::f32::consts::PI * 9.0).sin().abs() * 18.0;
        Pos2::new(x, base - hop)
    };
    // The rainbow: one stripe per colour, following where the unicorn has been.
    let stripe = 4.0;
    let trail_secs = 0.5;
    let steps = 40;
    let behind = Vec2::new(GALLOP_SIZE * 0.3, 8.0);
    for k in 0..steps {
        let t0 = t - trail_secs * k as f32 / steps as f32 / GALLOP_SECS as f32;
        let t1 = t - trail_secs * (k + 1) as f32 / steps as f32 / GALLOP_SECS as f32;
        if t1 < 0.0 {
            break;
        }
        let fade = 1.0 - k as f32 / steps as f32;
        let (p0, p1) = (at(t0) + behind, at(t1) + behind);
        for band in 0..6 {
            let dy = Vec2::new(0.0, (band as f32 - 2.5) * stripe);
            painter.line_segment(
                [p0 + dy, p1 + dy],
                Stroke::new(stripe + 0.5, rgb(band).gamma_multiply(fade * 0.9)),
            );
        }
    }
    if let Some(texture) = icons.named(ctx, "unicorn") {
        let rect = Rect::from_center_size(at(t), Vec2::splat(GALLOP_SIZE));
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// The night's unicorn: it glides rather than hops, trailing smoke and blood instead of a
/// rainbow.
fn nightmare(painter: &Painter, ctx: &egui::Context, icons: &mut Icons, t: f32) {
    let screen = ctx.content_rect();
    let start = screen.right() + GALLOP_SIZE;
    let end = screen.left() - GALLOP_SIZE - 260.0;
    let base = screen.top() + 150.0;
    let at = |t: f32| {
        let x = start + (end - start) * t;
        Pos2::new(x, base - (t * std::f32::consts::PI * 3.0).sin() * 8.0)
    };
    let stripe = 5.0;
    let steps = 40;
    let behind = Vec2::new(GALLOP_SIZE * 0.3, 10.0);
    let smoke = [
        Color32::from_gray(18),
        BLOOD,
        Color32::from_gray(40),
        Color32::from_rgb(70, 0, 12),
        Color32::from_gray(12),
    ];
    for k in 0..steps {
        let t0 = t - 0.6 * k as f32 / steps as f32 / NIGHTMARE_SECS as f32;
        let t1 = t - 0.6 * (k + 1) as f32 / steps as f32 / NIGHTMARE_SECS as f32;
        if t1 < 0.0 {
            break;
        }
        let fade = 1.0 - k as f32 / steps as f32;
        // The smoke spreads and wavers as it falls behind.
        let spread = 1.0 + k as f32 / steps as f32 * 1.5;
        let waver = Vec2::new(0.0, (k as f32 * 0.7 + t * 12.0).sin() * 3.0 * spread);
        let (p0, p1) = (at(t0) + behind + waver, at(t1) + behind + waver);
        for (band, colour) in smoke.iter().enumerate() {
            let dy = Vec2::new(0.0, (band as f32 - 2.0) * stripe * spread);
            painter.line_segment(
                [p0 + dy, p1 + dy],
                Stroke::new(stripe * spread, colour.gamma_multiply(fade * 0.8)),
            );
        }
    }
    if let Some(texture) = icons.named(ctx, "nightmare") {
        let rect = Rect::from_center_size(at(t), Vec2::splat(GALLOP_SIZE * 1.15));
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn on_id() -> egui::Id {
    egui::Id::new("unicorn-on")
}

/// Whether unicorn mode is on this frame, for the parts of the window that dress up for it.
pub fn on(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(on_id())).unwrap_or(false)
}

/// FNV-1a: the same text always picks the same colour or spot.
fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// A tint for a surface from the palette: by day a pastel, `amount` (0..1) of the way to
/// white; by night a bruise, that far into the dark theme's own surface `night_base`.
fn tint(i: usize, amount: f32, night_base: Color32) -> Color32 {
    let colours = palette();
    let (r, g, b) = colours[i % colours.len()];
    let toward = if night() { night_base } else { Color32::WHITE };
    let mix = |c: u8, to: u8| (c as f32 + (to as f32 - c as f32) * amount) as u8;
    Color32::from_rgb(mix(r, toward.r()), mix(g, toward.g()), mix(b, toward.b()))
}

/// My message's bubble: each one its own pastel (or bruise), picked by its id, so a run of
/// messages shows the rainbow. `None` when unicorn mode is off.
pub fn my_bubble(ctx: &egui::Context, message_id: &str) -> Option<Color32> {
    on(ctx).then(|| tint(hash(message_id) as usize, 0.55, theme::bg_1()))
}

/// The chat list's selected row: a pastel pink, or by night a dark wine. `None` when
/// unicorn mode is off.
pub fn selected_row(ctx: &egui::Context) -> Option<Color32> {
    on(ctx).then(|| tint(RAINBOW.len() - 1, 0.6, theme::list_bg()))
}

/// A top-to-bottom rainbow over a side panel (the rail, the chat list): `alpha` sets how bold.
pub fn side_panel(painter: &Painter, rect: Rect, alpha: u8) {
    let colours = palette();
    let mut mesh = Mesh::default();
    let rows = colours.len() - 1;
    for (i, &(r, g, b)) in colours.iter().enumerate() {
        let y = rect.top() + rect.height() * i as f32 / rows as f32;
        let colour = Color32::from_rgba_unmultiplied(r, g, b, alpha);
        mesh.colored_vertex(Pos2::new(rect.left(), y), colour);
        mesh.colored_vertex(Pos2::new(rect.right(), y), colour);
    }
    for i in 0..rows as u32 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(c, b, d);
    }
    painter.add(mesh);
}

/// Width of the rainbow lines between the top bar, the rail and the chat list.
pub const DIVIDER: f32 = 3.0;

/// A rainbow line from `from` to `to` along a panel's own edge, painted on the panel itself
/// (so a window opened over it covers it); keep it `DIVIDER / 2` inside the panel, or the
/// neighbouring panel paints over half of it.
pub fn divider(painter: &Painter, from: Pos2, to: Pos2) {
    let along = to - from;
    let across = along.normalized().rot90() * (DIVIDER / 2.0);
    let mut mesh = Mesh::default();
    let stops = RAINBOW.len() - 1;
    for i in 0..=stops {
        let at = from + along * (i as f32 / stops as f32);
        mesh.colored_vertex(at - across, rgb(i));
        mesh.colored_vertex(at + across, rgb(i));
    }
    for i in 0..stops as u32 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(c, b, d);
    }
    painter.add(mesh);
}

fn inks() -> &'static [Color32; 7] {
    if night() { &NIGHT_INK } else { &INK }
}

/// A bold rainbow colour for something named `key` (a rail button, a filter chip), the same
/// one every frame. `None` when unicorn mode is off.
pub fn ink(ctx: &egui::Context, key: &str) -> Option<Color32> {
    on(ctx).then(|| inks()[hash(key) as usize % INK.len()])
}

/// A ring round a chat's round picture in the list, its colour picked by the chat's id.
pub fn avatar_ring(painter: &Painter, ctx: &egui::Context, avatar: Rect, chat_id: &str) {
    if let Some(colour) = ink(ctx, chat_id) {
        painter.circle_stroke(
            avatar.center(),
            avatar.width() / 2.0 + 2.0,
            Stroke::new(2.0_f32, colour),
        );
    }
}

/// A heading in rainbow letters while unicorn mode is on, in `colour` otherwise. By night the
/// letters are cut out of different notes: each its own colour and size, in no order.
pub fn heading(
    ui: &mut egui::Ui,
    text: &str,
    font: egui::FontId,
    colour: Color32,
) -> egui::Response {
    if !on(ui.ctx()) {
        return ui.label(egui::RichText::new(text).font(font).color(colour));
    }
    let night = night();
    let mut job = egui::text::LayoutJob::default();
    for (i, c) in text.chars().enumerate() {
        let (colour, size) = if night {
            let h = hash(&format!("{text}{i}"));
            (
                NIGHT_INK[h as usize % NIGHT_INK.len()],
                font.size * (0.85 + ((h >> 8) % 30) as f32 / 100.0),
            )
        } else {
            (INK[i % INK.len()], font.size)
        };
        let mut format =
            egui::TextFormat::simple(egui::FontId::new(size, font.family.clone()), colour);
        if night {
            format.valign = egui::Align::Center;
        }
        job.append(&c.to_string(), 0.0, format);
    }
    ui.label(job)
}

/// A rainbow running round `rect`'s rounded border, drawn over a frame's own stroke.
pub fn outline(painter: &Painter, rect: Rect, radius: f32) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corner = |c: Pos2, from: f32| {
        (0..=6)
            .map(move |k| c + Vec2::angled(from + k as f32 / 6.0 * std::f32::consts::FRAC_PI_2) * r)
    };
    let pi = std::f32::consts::PI;
    let points: Vec<Pos2> = corner(Pos2::new(rect.right() - r, rect.top() + r), -pi / 2.0)
        .chain(corner(Pos2::new(rect.right() - r, rect.bottom() - r), 0.0))
        .chain(corner(
            Pos2::new(rect.left() + r, rect.bottom() - r),
            pi / 2.0,
        ))
        .chain(corner(Pos2::new(rect.left() + r, rect.top() + r), pi))
        .collect();
    let n = points.len();
    for i in 0..n {
        // Colours run left to right along the top and back along the bottom.
        let along =
            (points[i].x - rect.left()) / rect.width().max(1.0) * (RAINBOW.len() - 1) as f32;
        let (lo, hi) = (
            along.floor() as usize,
            (along.ceil() as usize).min(RAINBOW.len() - 1),
        );
        let colour = rgb(lo).lerp_to_gamma(rgb(hi), along.fract());
        painter.line_segment(
            [points[i], points[(i + 1) % n]],
            Stroke::new(2.0_f32, colour),
        );
    }
}

/// Three scratches, as if something clawed at the wall.
fn claw_marks(painter: &Painter, at: Pos2, size: f32, colour: Color32) {
    for k in 0..3 {
        let dx = (k as f32 - 1.0) * size * 0.35;
        let from = at + Vec2::new(dx - size * 0.3, -size * 0.6 + k as f32 * 1.5);
        let mid = at + Vec2::new(dx, 0.0);
        let to = at + Vec2::new(dx + size * 0.15, size * 0.6 - k as f32);
        painter.line_segment([from, mid], Stroke::new(1.8_f32, colour));
        painter.line_segment([mid, to], Stroke::new(1.2_f32, colour.gamma_multiply(0.7)));
    }
}

/// Faint friends and sparkles (by night claw marks) scattered behind the messages, at the same
/// spots every frame (each grid cell picks its own from a hash), so nothing flickers or moves.
pub fn wallpaper(ui: &egui::Ui, icons: &mut Icons) {
    if !on(ui.ctx()) {
        return;
    }
    const CELL: f32 = 150.0;
    const NAMES: [&str; 6] = ["unicorn", "rainbow", "sparkles", "cat", "rocket", "trex"];
    const NIGHT_NAMES: [&str; 9] = [
        "skull",
        "bat",
        "spider",
        "spider_web",
        "coffin",
        "eye",
        "broken_heart",
        "wilted_flower",
        "black_cat",
    ];
    let night = night();
    let area = ui.max_rect();
    let painter = ui.painter_at(area);
    let (cols, rows) = (
        (area.width() / CELL).ceil() as i32,
        (area.height() / CELL).ceil() as i32,
    );
    for row in 0..rows {
        for col in 0..cols {
            let h = hash(&format!("{col},{row}"));
            let jitter = Vec2::new((h % 90) as f32, ((h >> 8) % 90) as f32);
            let at =
                area.min + Vec2::new(col as f32 * CELL + 30.0, row as f32 * CELL + 30.0) + jitter;
            if (h >> 16).is_multiple_of(3) {
                let size = 6.0 + ((h >> 20) % 6) as f32;
                if night {
                    claw_marks(
                        &painter,
                        at,
                        size * 2.0,
                        Color32::from_rgb(150, 20, 30).gamma_multiply(0.35),
                    );
                } else {
                    sparkle(
                        &painter,
                        at,
                        size,
                        tint((h >> 4) as usize, 0.35, Color32::BLACK).gamma_multiply(0.6),
                    );
                }
            } else {
                let name = if night {
                    NIGHT_NAMES[(h >> 12) as usize % NIGHT_NAMES.len()]
                } else {
                    NAMES[(h >> 12) as usize % NAMES.len()]
                };
                if let Some(texture) = icons.named(ui.ctx(), name) {
                    let size = 24.0 + ((h >> 24) % 12) as f32;
                    let rect = Rect::from_center_size(at, Vec2::splat(size));
                    painter.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE.gamma_multiply(if night { 0.2 } else { 0.16 }),
                    );
                }
            }
        }
    }
}

fn friend(
    painter: &Painter,
    ctx: &egui::Context,
    icons: &mut Icons,
    name: &'static str,
    center: Pos2,
) {
    if let Some(texture) = icons.named(ctx, name) {
        let rect = Rect::from_center_size(center, Vec2::splat(FRIEND_SIZE));
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// A unicorn with sparkles in the top bar's free space right of the search box, and a
/// rainbow in the one left of it (by night a skull with a bat, and the moon); a friend is
/// left out where there's no room for it.
pub fn top_bar_friends(
    painter: &Painter,
    ctx: &egui::Context,
    icons: &mut Icons,
    left_free: egui::Rangef,
    right_free: egui::Rangef,
    y: f32,
) {
    let (left, pair, single) = if night() {
        ("crescent_moon", "bat", "skull")
    } else {
        ("rainbow", "sparkles", "unicorn")
    };
    let room = FRIEND_SIZE + 12.0;
    if left_free.span() >= room {
        friend(painter, ctx, icons, left, Pos2::new(left_free.center(), y));
    }
    if right_free.span() >= 2.0 * room {
        friend(
            painter,
            ctx,
            icons,
            pair,
            Pos2::new(right_free.center() - room / 2.0, y),
        );
        friend(
            painter,
            ctx,
            icons,
            single,
            Pos2::new(right_free.center() + room / 2.0, y),
        );
    } else if right_free.span() >= room {
        friend(
            painter,
            ctx,
            icons,
            single,
            Pos2::new(right_free.center(), y),
        );
    }
}

/// A rocket, a dino and a cat at the bottom of the side rail, below its last button
/// (`used_bottom`), as many as fit. By night: eyes watching from the dark, a ghost and a candle.
pub fn rail_friends(
    painter: &Painter,
    ctx: &egui::Context,
    icons: &mut Icons,
    rail: Rect,
    used_bottom: f32,
) {
    let night = night();
    let step = FRIEND_SIZE + 14.0;
    let mut y = rail.bottom() - step / 2.0 - 6.0;
    let names = if night {
        ["eyes", "ghost", "candle"]
    } else {
        ["cat", "trex", "rocket"]
    };
    for name in names {
        if y - step / 2.0 < used_bottom + 8.0 {
            break;
        }
        let at = Pos2::new(rail.center().x, y);
        if night && name == "eyes" {
            watching_eyes(painter, ctx, at);
        } else {
            friend(painter, ctx, icons, name, at);
        }
        y -= step;
    }
}

/// How open the eyes are (0..1) `now` seconds in: shut for a moment every `BLINK_EVERY`.
fn eyes_open(now: f64) -> f32 {
    let phase = now % BLINK_EVERY;
    if phase < BLINK {
        (phase / BLINK * 2.0 - 1.0).abs() as f32
    } else {
        1.0
    }
}

/// A pair of yellowed eyes whose red irises follow the pointer.
fn watching_eyes(painter: &Painter, ctx: &egui::Context, center: Pos2) {
    let (now, pointer) = ctx.input(|i| (i.time, i.pointer.hover_pos()));
    let open = eyes_open(now);
    let phase = now % BLINK_EVERY;
    if phase < BLINK {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(BLINK_EVERY - phase));
    }
    for dx in [-11.0, 11.0] {
        let c = center + Vec2::new(dx, 0.0);
        let radius = Vec2::new(9.0, 5.5 * open);
        if radius.y < 0.8 {
            painter.line_segment(
                [c - Vec2::new(9.0, 0.0), c + Vec2::new(9.0, 0.0)],
                Stroke::new(1.2_f32, Color32::from_gray(70)),
            );
            continue;
        }
        // A red glow round each, as if lit from inside.
        painter.add(egui::Shape::ellipse_filled(
            c,
            radius + Vec2::splat(3.0),
            Color32::from_rgba_unmultiplied(170, 0, 20, 45),
        ));
        painter.add(egui::Shape::ellipse_filled(
            c,
            radius,
            Color32::from_rgb(222, 210, 150),
        ));
        let look = pointer.map_or(Vec2::ZERO, |p| {
            let towards = p - c;
            towards.normalized() * (towards.length() / 80.0).min(1.0) * 4.5
        });
        let iris = c + Vec2::new(look.x, look.y * open * 0.6);
        let r = 4.0_f32.min(radius.y);
        painter.circle_filled(iris, r, Color32::from_rgb(160, 12, 24));
        painter.circle_filled(iris, r * 0.45, Color32::BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(time: f64, events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events,
            ..Default::default()
        }
    }

    fn click(at: Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    #[test]
    fn a_click_bursts_and_the_sparkles_fade_away() {
        let ctx = egui::Context::default();
        let mut icons = Icons::default();
        let mut unicorn = Unicorn::default();
        let original = ctx.style().visuals.selection.bg_fill;
        let mut run = |unicorn: &mut Unicorn, time, events, on| {
            let _ = ctx.run(input(time, events), |ctx| {
                unicorn.frame(ctx, on, &mut icons)
            });
        };
        run(&mut unicorn, 0.0, Vec::new(), true);
        assert!(
            unicorn.gallop_from.is_some(),
            "turning it on sends the unicorn galloping"
        );
        run(&mut unicorn, 0.1, click(Pos2::new(200.0, 200.0)), true);
        assert!(unicorn.sparkles.len() >= BURST);
        run(&mut unicorn, 0.1 + SPARKLE_LIFE + 0.1, Vec::new(), true);
        assert!(unicorn.sparkles.is_empty());
        assert_eq!(ctx.style().visuals.selection.bg_fill, SELECTION);
        run(&mut unicorn, 5.0, Vec::new(), false);
        assert_ne!(ctx.style().visuals.selection.bg_fill, SELECTION);
        assert_ne!(original, SELECTION);
    }

    #[test]
    fn my_bubbles_get_a_steady_pastel_only_in_unicorn_mode() {
        let ctx = egui::Context::default();
        let mut icons = Icons::default();
        let mut unicorn = Unicorn::default();
        let _ = ctx.run(input(0.0, Vec::new()), |ctx| {
            unicorn.frame(ctx, false, &mut icons)
        });
        assert_eq!(my_bubble(&ctx, "m1"), None);
        let _ = ctx.run(input(0.1, Vec::new()), |ctx| {
            unicorn.frame(ctx, true, &mut icons)
        });
        let first = my_bubble(&ctx, "m1");
        assert!(first.is_some());
        assert_eq!(
            my_bubble(&ctx, "m1"),
            first,
            "the same message keeps its colour"
        );
    }

    #[test]
    fn random_numbers_stay_in_range() {
        let mut unicorn = Unicorn {
            seed: 42,
            ..Default::default()
        };
        assert!(
            (0..1000)
                .map(|_| unicorn.random())
                .all(|x| (0.0..1.0).contains(&x))
        );
    }

    #[test]
    fn embers_rise_and_blood_falls() {
        let mut unicorn = Unicorn {
            seed: 7,
            ..Default::default()
        };
        let at = Pos2::new(100.0, 100.0);
        unicorn.spawn(at, 0.0, 0.0, Mote::Ember);
        unicorn.spawn(at, 0.0, 0.0, Mote::Blood);
        let late = SPARKLE_LIFE as f32 * 0.9;
        assert!(unicorn.sparkles[0].position(late).y < at.y);
        assert!(unicorn.sparkles[1].position(late).y > at.y);
    }

    #[test]
    fn the_eyes_blink_briefly_and_stay_open_otherwise() {
        assert_eq!(eyes_open(1.0), 1.0);
        assert!(eyes_open(BLINK_EVERY + BLINK / 2.0) < 0.1);
        assert_eq!(eyes_open(BLINK_EVERY + BLINK + 0.01), 1.0);
    }
}
