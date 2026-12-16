//! Draws an app's card (`cards::Card`) in a message: a poll's question and options, its
//! results as bars, facts, links.

use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};

use crate::cards::{Block, Card};
use crate::theme::{self, *};

const MAX_W: f32 = 420.0;

pub fn show(ui: &mut egui::Ui, card: &Card, max_w: f32) {
    Frame::new()
        .fill(bg_1())
        .stroke(Stroke::new(1.0_f32, stroke_2()))
        .corner_radius(CornerRadius::same(RADIUS_L))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let width = (max_w - 28.0).min(MAX_W);
            ui.set_width(width);
            // Inside a card of mine (on the right), lines still start on the left.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                body(ui, card, width)
            });
        });
}

/// What the card says, line by line.
fn body(ui: &mut egui::Ui, card: &Card, width: f32) {
    ui.spacing_mut().item_spacing.y = 6.0;
    if card.blocks.is_empty() {
        ui.label(
            RichText::new(&card.summary)
                .font(theme::body())
                .color(fg_1()),
        );
    }
    for block in &card.blocks {
        match block {
            Block::Text {
                text,
                strong,
                subtle,
            } => {
                let rich = match (strong, subtle) {
                    (true, _) => RichText::new(text).font(theme::strong(14.0)).color(fg_1()),
                    (false, true) => RichText::new(text).font(theme::caption()).color(fg_3()),
                    (false, false) => RichText::new(text).font(theme::body()).color(fg_1()),
                };
                ui.add(egui::Label::new(rich).wrap().selectable(true));
            }
            Block::Pair { left, right } => {
                // The right side keeps its width; the left wraps in what's left of it.
                let right_w = ui
                    .fonts_mut(|f| f.layout_no_wrap(right.clone(), theme::body(), fg_2()))
                    .size()
                    .x;
                ui.horizontal_top(|ui| {
                    ui.scope(|ui| {
                        ui.set_max_width((width - right_w - 12.0).max(40.0));
                        ui.add(
                            egui::Label::new(
                                RichText::new(left).font(theme::strong(13.0)).color(fg_1()),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        ui.label(RichText::new(right).font(theme::body()).color(fg_2()));
                    });
                });
            }
            Block::Bar(share) => bar(ui, *share, width),
            Block::Choices {
                question,
                options,
                multiple,
            } => {
                if !question.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(question)
                                .font(theme::strong(15.0))
                                .color(fg_1()),
                        )
                        .wrap(),
                    );
                }
                if *multiple {
                    ui.label(
                        RichText::new("Pick any")
                            .font(theme::caption())
                            .color(fg_3()),
                    );
                }
                for option in options {
                    ui.horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        let stroke = Stroke::new(1.5_f32, fg_3());
                        if *multiple {
                            ui.painter().rect_stroke(
                                r.shrink(2.0),
                                CornerRadius::same(2),
                                stroke,
                                egui::StrokeKind::Inside,
                            );
                        } else {
                            ui.painter().circle_stroke(r.center(), 6.0, stroke);
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(option).font(theme::body()).color(fg_1()),
                            )
                            .wrap(),
                        );
                    });
                }
            }
            Block::Link { title, url } => {
                ui.hyperlink_to(RichText::new(title).font(theme::body()).color(brand()), url);
            }
            Block::Action(_) => {}
        }
    }
    if card.asks() {
        ui.add_space(4.0);
        ui.label(
            RichText::new("Answer this in Teams: NotTeams can't send card answers yet.")
                .font(theme::caption())
                .color(fg_3()),
        );
    }
}

fn bar(ui: &mut egui::Ui, share: u8, width: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(3), bg_4());
    if share > 0 {
        let filled = egui::Rect::from_min_size(
            r.min,
            Vec2::new((r.width() * share as f32 / 100.0).max(6.0), r.height()),
        );
        p.rect_filled(filled, CornerRadius::same(3), brand());
    }
}
