//! Typing through an input method (ibus on Linux) without losing characters.
//!
//! ibus sends plain keys as ordinary key presses, but a character it produced itself, such as
//! "í" on a Czech layout, arrives as a finished input-method result with no composition before
//! it. egui's text field inserts such a result only when the cursor still sits where the last
//! composition started, so "í" worked at the start of the text and vanished after "n". A
//! result that nothing was being composed for is ordinary typed text, so it becomes that.

use eframe::egui::{Event, ImeEvent};

#[derive(Default)]
pub struct ImeFix {
    composing: bool,
}

impl ImeFix {
    /// Call with every frame's raw input, before egui sees it.
    pub fn apply(&mut self, events: &mut [Event]) {
        for event in events {
            match event {
                Event::Ime(ImeEvent::Preedit(text)) => self.composing = !text.is_empty(),
                Event::Ime(ImeEvent::Disabled) => self.composing = false,
                Event::Ime(ImeEvent::Commit(text)) => {
                    if !self.composing && !text.is_empty() {
                        *event = Event::Text(std::mem::take(text));
                    }
                    self.composing = false;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(text: &str) -> Event {
        Event::Ime(ImeEvent::Commit(text.into()))
    }

    #[test]
    fn result_without_composition_is_typed_text() {
        let mut fix = ImeFix::default();
        let mut events = vec![Event::Text("n".into()), commit("í")];
        fix.apply(&mut events);
        assert_eq!(
            events,
            vec![Event::Text("n".into()), Event::Text("í".into())]
        );
    }

    #[test]
    fn composed_result_stays_for_the_text_field() {
        let mut fix = ImeFix::default();
        let mut first = vec![Event::Ime(ImeEvent::Preedit("´".into()))];
        fix.apply(&mut first);
        let mut second = vec![commit("í")];
        fix.apply(&mut second);
        assert_eq!(second, vec![commit("í")]);
        let mut third = vec![commit("ř")];
        fix.apply(&mut third);
        assert_eq!(third, vec![Event::Text("ř".into())]);
    }

    /// What X11 really sends after a composition: winit clears the preedit (egui-winit makes
    /// that Disabled) before the commit, so the commit becomes text too. egui left the preedit
    /// selected, so the text replaces it.
    #[test]
    fn x11_commit_after_composition_is_typed_text() {
        let mut fix = ImeFix::default();
        fix.apply(&mut [Event::Ime(ImeEvent::Preedit("ni".into()))]);
        let mut events = vec![
            Event::Ime(ImeEvent::Disabled),
            commit("你"),
            Event::Ime(ImeEvent::Disabled),
        ];
        fix.apply(&mut events);
        assert_eq!(events[1], Event::Text("你".into()));
    }
}
