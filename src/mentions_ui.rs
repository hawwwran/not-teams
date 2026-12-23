//! The list of people that opens above the message box while an "@name" is typed: the
//! chat's people first (who wrote in it, the other person of a one-to-one chat), then whom
//! the directory finds. Up and Down choose, Enter or Tab picks, Escape closes it.

use eframe::egui::{self, CornerRadius, Key, Modifiers, Sense, Stroke, Vec2};

use crate::media_ui::Media;
use crate::mention::Typing;
use crate::new_chat::DirectorySearch;
use crate::people::Person;
use crate::theme::{self, *};

/// The most people the list shows.
const SHOWN: usize = 8;
const ROW_H: f32 = 40.0;

#[derive(Default)]
pub struct Picker {
    /// The chat whose box an "@name" is being typed in, and that "@name".
    typing: Option<(String, Typing)>,
    /// An "@" the list was closed or picked for: it stays shut until another one is typed.
    done: Option<(String, usize)>,
    selected: usize,
    /// Who the list shows, as worked out this frame.
    people: Vec<Person>,
    /// Where the list was last drawn: a click there takes the focus from the message box,
    /// and the list must stay until the click lands.
    rect: Option<egui::Rect>,
    search: DirectorySearch,
}

/// What a key did to the open list.
pub enum Keyed {
    Nothing,
    /// Escape closed it. egui takes the focus off the message box on Escape before anyone
    /// sees the key, so the box asks for it back.
    Closed,
    Picked(Picked),
}

/// A person picked from the list, for the "@name" they replace.
pub struct Picked {
    pub typing: Typing,
    pub person: Person,
}

impl Picker {
    /// Whether the list is showing for this chat (its keys, Esc included, are the list's).
    pub fn open_for(&self, chat_id: &str) -> bool {
        !self.people.is_empty() && self.typing.as_ref().is_some_and(|(c, _)| c == chat_id)
    }

    /// Before the message box is drawn: takes the keys the list answers while it is open, so
    /// the box doesn't move its cursor or send.
    pub fn keys(&mut self, ui: &egui::Ui, chat_id: &str) -> Keyed {
        if !self.open_for(chat_id) {
            return Keyed::Nothing;
        }
        let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let count = self.people.len();
        if take(Key::ArrowDown) {
            self.selected = (self.selected + 1) % count;
        }
        if take(Key::ArrowUp) {
            self.selected = (self.selected + count - 1) % count;
        }
        if take(Key::Escape) {
            self.close();
            return Keyed::Closed;
        }
        if (take(Key::Enter) || take(Key::Tab))
            && let Some(p) = self.pick(self.selected)
        {
            return Keyed::Picked(p);
        }
        Keyed::Nothing
    }

    /// After the message box is drawn: what is typed at its cursor (`None` when the box isn't
    /// focused) and the chat's own people. Gives a directory search to send once typing pauses.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        chat_id: &str,
        typing: Option<Typing>,
        focused: bool,
        local: &[Person],
    ) -> Option<String> {
        let on_list = self.rect.is_some_and(|r| {
            ctx.input(|i| i.pointer.interact_pos())
                .is_some_and(|p| r.contains(p))
        });
        if !focused && on_list {
            return None; // a click on the list is on its way
        }
        if let Some((c, at)) = &self.done
            && c == chat_id
            && focused
            && typing.as_ref().is_none_or(|t| t.at != *at)
        {
            // Typing moved off the closed "@": a new one may open the list again.
            self.done = None;
        }
        let typing = typing.filter(|t| {
            self.done
                .as_ref()
                .is_none_or(|(c, at)| c != chat_id || *at != t.at)
        });
        let Some(typing) = typing else {
            if self.typing.as_ref().is_some_and(|(c, _)| c == chat_id) || !focused {
                self.typing = None;
                self.people.clear();
            }
            return None;
        };
        if self.typing.as_ref().map(|(_, t)| &t.query) != Some(&typing.query) {
            self.selected = 0;
        }
        let query = typing.query.trim().to_string();
        let search = self.search.tick(ctx, &query);
        let mut people: Vec<Person> = local
            .iter()
            .filter(|p| query.is_empty() || crate::name_match::matches(&query, &[&p.name]))
            .cloned()
            .collect();
        for p in &self.search.found {
            if !people.iter().any(|q| q.mri == p.mri) {
                people.push(p.clone());
            }
        }
        people.truncate(SHOWN);
        self.selected = self.selected.min(people.len().saturating_sub(1));
        self.people = people;
        self.typing = Some((chat_id.to_string(), typing));
        search
    }

    pub fn got_results(&mut self, query: &str, result: &Result<Vec<Person>, String>) {
        self.search.got_results(query, result);
    }

    /// Draws the list above `composer` (the message box's frame) while it is open. Gives the
    /// person clicked.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        media: &mut Media,
        chat_id: &str,
        composer: egui::Rect,
    ) -> Option<Picked> {
        if !self.open_for(chat_id) {
            self.rect = None;
            return None;
        }
        let width = composer.width().min(360.0);
        let mut clicked = None;
        let area = egui::Area::new(egui::Id::new(("mention-picker", chat_id)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(composer.left_top() + Vec2::new(0.0, -4.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg_1())
                    .corner_radius(CornerRadius::same(RADIUS))
                    .stroke(Stroke::new(1.0_f32, stroke_2()))
                    .shadow(egui::Shadow {
                        offset: [0, 4],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(45),
                    })
                    .inner_margin(4)
                    .show(ui, |ui| {
                        ui.set_width(width - 8.0);
                        for (i, p) in self.people.iter().enumerate() {
                            if row(ui, media, p, i == self.selected).clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
            });
        self.rect = Some(area.response.rect);
        clicked.and_then(|i| self.pick(i))
    }

    fn pick(&mut self, i: usize) -> Option<Picked> {
        let person = self.people.get(i)?.clone();
        let (chat, typing) = self.typing.take()?;
        self.done = Some((chat, typing.at));
        self.people.clear();
        self.rect = None;
        Some(Picked { typing, person })
    }

    fn close(&mut self) {
        if let Some((chat, typing)) = self.typing.take() {
            self.done = Some((chat, typing.at));
        }
        self.people.clear();
    }
}

fn row(ui: &mut egui::Ui, media: &mut Media, p: &Person, selected: bool) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    let lit = selected || resp.hovered();
    if lit {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS), bg_4());
    }
    let av = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8.0 + 14.0, rect.center().y),
        Vec2::splat(28.0),
    );
    let ring = if lit { bg_4() } else { bg_1() };
    crate::people_ui::paint_avatar(ui, media, av, &p.name, Some(&p.mri), false, ring);
    let left = rect.left() + 8.0 + 28.0 + 10.0;
    let detail = [p.job_title.as_str(), p.email.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let name_y = if detail.is_empty() {
        rect.center().y
    } else {
        rect.top() + 12.0
    };
    ui.painter().text(
        egui::pos2(left, name_y),
        egui::Align2::LEFT_CENTER,
        &p.name,
        theme::strong(14.0),
        fg_1(),
    );
    if !detail.is_empty() {
        ui.painter().text(
            egui::pos2(left, rect.top() + 28.0),
            egui::Align2::LEFT_CENTER,
            detail,
            theme::caption(),
            fg_3(),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The message box's text laid out with each picked person's "@Name" bold in the brand
/// colour, as a sent mention shows.
pub fn layout(
    ui: &egui::Ui,
    text: &str,
    picked: &[crate::mention::Mention],
    wrap_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let plain = egui::TextFormat::simple(font.clone(), ui.visuals().text_color());
    let marked = egui::TextFormat::simple(theme::strong(font.size), brand());
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for (range, _) in crate::mention::found(text, picked) {
        job.append(&text[at..range.start], 0.0, plain.clone());
        job.append(&text[range.clone()], 0.0, marked.clone());
        at = range.end;
    }
    job.append(&text[at..], 0.0, plain);
    job.wrap.max_width = wrap_width;
    ui.fonts_mut(|f| f.layout_job(job))
}
