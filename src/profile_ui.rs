//! The card a person's picture opens: who they are in the organisation's directory (title,
//! department, office, email, phones, manager), asked for once and kept for the session.

use std::collections::HashMap;

use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Sense, Vec2};

use crate::media_ui::Media;
use crate::people::Profile;
use crate::theme::{self, *};

const CARD_W: f32 = 320.0;

#[derive(Default)]
pub struct Profiles {
    known: HashMap<String, Result<Profile, String>>,
    asked: Vec<String>,
    open: Option<OpenCard>,
}

struct OpenCard {
    mri: String,
    /// The name the chat knows them by, while the directory's isn't here yet.
    name: String,
    at: egui::Pos2,
    /// The frame it was first drawn in: the click that opened it doesn't close it again.
    since_frame: Option<u64>,
}

/// What the card's buttons ask the window for.
pub enum CardAction {
    Chat(crate::people::Person),
}

impl Profiles {
    pub fn open(&mut self, mri: &str, name: &str, at: egui::Pos2) {
        // A lookup that failed (offline, the service busy) is tried again on the next open.
        if self.known.get(mri).is_some_and(|r| r.is_err()) {
            self.known.remove(mri);
        }
        if !self.known.contains_key(mri) && !self.asked.iter().any(|m| m == mri) {
            self.asked.push(mri.to_string());
        }
        self.open = Some(OpenCard {
            mri: mri.to_string(),
            name: name.to_string(),
            at,
            since_frame: None,
        });
    }

    /// Profiles to ask the directory for, each once.
    pub fn take_asked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.asked)
    }

    pub fn received(&mut self, mri: String, result: Result<Profile, String>) {
        self.known.insert(mri, result);
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        media: &mut Media,
        me_mri: &str,
    ) -> Option<CardAction> {
        let card = self.open.as_mut()?;
        let since = *card.since_frame.get_or_insert(ctx.cumulative_frame_nr());
        let card = &*card;
        let (mri, at) = (card.mri.clone(), card.at);
        let looked_up = self.known.get(&mri);
        let name = looked_up
            .and_then(|r| r.as_ref().ok())
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| card.name.clone());
        let mut action = None;
        let mut close = false;
        let mut follow: Option<(String, String)> = None;
        let shown = egui::Area::new(egui::Id::new("profile-card"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                Frame::popup(ui.style())
                    .fill(bg_1())
                    .stroke(egui::Stroke::new(1.0_f32, stroke_2()))
                    .corner_radius(CornerRadius::same(RADIUS_L))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(CARD_W);
                        ui.horizontal(|ui| {
                            crate::people_ui::avatar(
                                ui,
                                media,
                                &name,
                                Some(mri.as_str()),
                                64.0,
                                true,
                                bg_1(),
                            );
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&name)
                                            .font(theme::strong(18.0))
                                            .color(fg_1()),
                                    )
                                    .wrap(),
                                );
                                if let Some(Ok(p)) = looked_up {
                                    if !p.job_title.is_empty() {
                                        ui.label(
                                            RichText::new(&p.job_title)
                                                .font(theme::body())
                                                .color(fg_2()),
                                        );
                                    }
                                    let unit = [p.department.as_str(), p.company.as_str()]
                                        .into_iter()
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                        .join(" · ");
                                    if !unit.is_empty() {
                                        ui.label(
                                            RichText::new(unit)
                                                .font(theme::caption())
                                                .color(fg_3()),
                                        );
                                    }
                                }
                                if let Some(presence) = media.presence.get(&mri) {
                                    let mut status =
                                        crate::people_ui::status_label(presence.availability)
                                            .to_string();
                                    let note = crate::html::to_plain_text(&presence.note);
                                    if !note.trim().is_empty() {
                                        status = format!("{status} · {}", note.trim());
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(status)
                                                .font(theme::caption())
                                                .color(fg_3()),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                        });
                        ui.add_space(10.0);
                        match looked_up {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Looking them up in the directory…")
                                            .font(theme::caption())
                                            .color(fg_3()),
                                    );
                                });
                            }
                            Some(Err(e)) => {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(e).font(theme::caption()).color(fg_3()),
                                    )
                                    .wrap(),
                                );
                            }
                            Some(Ok(p)) => {
                                ui.separator();
                                ui.add_space(4.0);
                                details(ui, p);
                                if let Some((m_mri, m_name, m_title)) = &p.manager {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("Reports to")
                                            .font(theme::caption())
                                            .color(fg_3()),
                                    );
                                    let row = ui
                                        .horizontal(|ui| {
                                            crate::people_ui::avatar(
                                                ui,
                                                media,
                                                m_name,
                                                Some(m_mri.as_str()),
                                                28.0,
                                                false,
                                                bg_1(),
                                            );
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(m_name)
                                                        .font(theme::body())
                                                        .color(fg_1()),
                                                );
                                                if !m_title.is_empty() {
                                                    ui.label(
                                                        RichText::new(m_title)
                                                            .font(theme::caption())
                                                            .color(fg_3()),
                                                    );
                                                }
                                            });
                                        })
                                        .response
                                        .interact(Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(format!("Show {m_name}'s card"));
                                    if row.clicked() {
                                        follow = Some((m_mri.clone(), m_name.clone()));
                                    }
                                }
                            }
                        }
                        if mri != me_mri {
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().button_padding = Vec2::new(12.0, 5.0);
                                let chat = egui::Button::new(
                                    RichText::new("Send message").color(fg_on_brand()),
                                )
                                .fill(brand())
                                .corner_radius(CornerRadius::same(RADIUS));
                                if ui.add(chat).clicked() {
                                    let email = looked_up
                                        .and_then(|r| r.as_ref().ok())
                                        .map(|p| p.email.clone())
                                        .unwrap_or_default();
                                    let job_title = looked_up
                                        .and_then(|r| r.as_ref().ok())
                                        .map(|p| p.job_title.clone())
                                        .unwrap_or_default();
                                    action = Some(CardAction::Chat(crate::people::Person {
                                        mri: mri.clone(),
                                        name: name.clone(),
                                        email,
                                        job_title,
                                    }));
                                    close = true;
                                }
                            });
                        }
                    });
            });
        let clicked_outside = ctx.cumulative_frame_nr() > since
            && ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !shown.response.rect.contains(p))
            });
        if close || clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = None;
        }
        if let Some((m_mri, m_name)) = follow {
            let at = shown.response.rect.min;
            self.open(&m_mri, &m_name, at);
        }
        action
    }
}

/// The contact lines: each one copies itself when clicked.
fn details(ui: &mut egui::Ui, p: &Profile) {
    let mut lines: Vec<(&str, String)> = Vec::new();
    if !p.email.is_empty() {
        lines.push(("Email", p.email.clone()));
    }
    for phone in &p.phones {
        lines.push(("Work phone", phone.clone()));
    }
    if !p.mobile.is_empty() {
        lines.push(("Mobile", p.mobile.clone()));
    }
    if !p.office.is_empty() {
        lines.push(("Office", p.office.clone()));
    }
    if !p.location.is_empty() {
        lines.push(("Location", p.location.clone()));
    }
    egui::Grid::new("profile-details")
        .num_columns(2)
        .spacing(Vec2::new(12.0, 6.0))
        .show(ui, |ui| {
            for (label, text) in lines {
                ui.label(RichText::new(label).font(theme::caption()).color(fg_3()));
                let value = ui
                    .add(
                        egui::Label::new(RichText::new(&text).font(theme::body()).color(fg_1()))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::Copy)
                    .on_hover_text("Click to copy");
                if value.clicked() {
                    crate::clipboard::copy_text(ui.ctx(), &text);
                }
                ui.end_row();
            }
        });
}
