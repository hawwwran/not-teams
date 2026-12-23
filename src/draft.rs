//! A message on its way out: what was typed, the people picked with "@" in it (mention.rs),
//! and the message it quotes, made into the body Teams gets.

use crate::html::Quote;
use crate::mention::Mention;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub text: String,
    pub mentions: Vec<Mention>,
    pub quote: Option<Quoted>,
}

/// A message quoted in a reply, and who wrote it.
#[derive(Debug, Clone, PartialEq)]
pub struct Quoted {
    pub quote: Quote,
    pub author_mri: String,
}

/// How many characters of the quoted message go along, as its preview.
const PREVIEW_MAX: usize = 150;

impl Quoted {
    /// A quote of a message, its plain `text` cut to one line of a preview.
    pub fn new(
        message_id: &str,
        author_mri: &str,
        author: &str,
        time_ms: i64,
        text: &str,
    ) -> Quoted {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut preview: String = line.chars().take(PREVIEW_MAX).collect();
        if preview.len() < line.len() {
            preview.push_str("...");
        }
        Quoted {
            quote: Quote {
                message_id: message_id.to_string(),
                author: author.to_string(),
                time_ms: (time_ms > 0).then_some(time_ms),
                preview,
            },
            author_mri: author_mri.to_string(),
        }
    }
}

impl Draft {
    /// Just text: no mentions, no quote.
    pub fn plain(text: &str) -> Draft {
        Draft {
            text: text.to_string(),
            ..Draft::default()
        }
    }

    /// The message's HTML content and its `properties.mentions` (a JSON string).
    pub fn body(&self) -> (String, String) {
        let (text, mentions) = if self.text.trim().is_empty() {
            (String::new(), "[]".to_string())
        } else {
            crate::mention::markup(&self.text, &self.mentions)
        };
        match &self.quote {
            Some(q) => (
                crate::html::reply_quote(&q.quote, &q.author_mri) + &text,
                mentions,
            ),
            None => (text, mentions),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_message_goes_before_the_text() {
        let draft = Draft {
            text: "yes".into(),
            mentions: Vec::new(),
            quote: Some(Quoted::new(
                "17",
                "8:orgid:a",
                "Jana",
                17,
                "did you\n  look at it?",
            )),
        };
        let (html, mentions) = draft.body();
        let (rest, quotes) = crate::html::with_quotes(&html);
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].preview, "did you look at it?");
        assert_eq!(quotes[0].author, "Jana");
        assert_eq!(crate::html::to_plain_text(&rest), "yes");
        assert_eq!(mentions, "[]");
    }

    #[test]
    fn a_long_message_is_quoted_by_its_start() {
        let long = "word ".repeat(100);
        let q = Quoted::new("1", "", "Jana", 0, &long);
        assert_eq!(q.quote.preview.chars().count(), PREVIEW_MAX + 3);
        assert!(q.quote.preview.ends_with("..."));
        assert_eq!(q.quote.time_ms, None);
    }
}
