//! Cards that apps post in chats and channels (`RichText/Media_Card` messages), such as Forms
//! polls and their results, read into a few plain blocks this app can draw.
//!
//! The card comes base64-encoded in the message's `<Swift b64="...">`: a JSON object with
//! `attachments`, each an Adaptive Card (`application/vnd.microsoft.card.adaptive`) or a hero
//! card. Votes and other card actions go through the app's bot, which this client doesn't
//! call; such buttons are named but can't be pressed here.

use base64::Engine;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text {
        text: String,
        strong: bool,
        subtle: bool,
    },
    /// Words on the left and on the right of one line: a poll option and its share, a fact.
    Pair {
        left: String,
        right: String,
    },
    /// A share from 0 to 100, drawn as a bar (Forms sends a picture of one).
    Bar(u8),
    /// A question to pick from: a poll's options.
    Choices {
        question: String,
        options: Vec<String>,
        multiple: bool,
    },
    Link {
        title: String,
        url: String,
    },
    /// A button that needs the app behind the card (a vote).
    Action(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Card {
    /// The app's one-line description ("Jana sent a poll"), when it gives one.
    pub summary: String,
    pub blocks: Vec<Block>,
}

impl Card {
    /// Whether it asks the reader to pick: then it says to answer in Teams.
    pub fn asks(&self) -> bool {
        self.blocks
            .iter()
            .any(|b| matches!(b, Block::Choices { .. } | Block::Action(_)))
    }
}

/// The card in a `RichText/Media_Card` message's content, if it can be read.
pub fn from_content(content: &str) -> Option<Card> {
    let start = content.find("b64=\"")? + 5;
    let end = start + content[start..].find('"')?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content[start..end].trim())
        .ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let mut card = Card {
        summary: text_of(&v["summary"]),
        blocks: Vec::new(),
    };
    for a in v["attachments"].as_array().into_iter().flatten() {
        let content = &a["content"];
        match a["contentType"].as_str().unwrap_or_default() {
            "application/vnd.microsoft.card.hero" | "application/vnd.microsoft.card.thumbnail" => {
                hero(content, &mut card.blocks)
            }
            _ => {
                walk_all(&content["body"], &mut card.blocks);
                actions(&content["actions"], &mut card.blocks);
            }
        }
    }
    (!card.blocks.is_empty() || !card.summary.is_empty()).then_some(card)
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn walk_all(items: &Value, out: &mut Vec<Block>) {
    for item in items.as_array().into_iter().flatten() {
        walk(item, out);
    }
}

fn walk(v: &Value, out: &mut Vec<Block>) {
    if v["isVisible"] == Value::Bool(false) {
        return;
    }
    match v["type"].as_str().unwrap_or_default() {
        "TextBlock" => {
            let text = text_of(&v["text"]);
            if !text.is_empty() {
                let strong = v["weight"] == "bolder"
                    || matches!(v["size"].as_str(), Some("large" | "extraLarge"));
                out.push(Block::Text {
                    text,
                    strong,
                    subtle: v["isSubtle"] == Value::Bool(true),
                });
            }
        }
        "RichTextBlock" => {
            let text: String = v["inlines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| i.as_str().or_else(|| i["text"].as_str()))
                .collect();
            if !text.trim().is_empty() {
                out.push(Block::Text {
                    text: text.trim().to_string(),
                    strong: false,
                    subtle: false,
                });
            }
        }
        "ColumnSet" => {
            // Columns of nothing but text read as one line; anything else, column by column.
            let columns = v["columns"].as_array().cloned().unwrap_or_default();
            let only_text = columns.iter().all(|c| {
                c["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|i| i["type"] == "TextBlock")
            });
            if only_text {
                let texts: Vec<String> = columns
                    .iter()
                    .map(|c| {
                        c["items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|i| i["isVisible"] != Value::Bool(false))
                            .map(|i| text_of(&i["text"]))
                            .filter(|t| !t.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .filter(|t| !t.is_empty())
                    .collect();
                match texts.as_slice() {
                    [] => {}
                    [left, right] => out.push(Block::Pair {
                        left: left.clone(),
                        right: right.clone(),
                    }),
                    _ => {
                        let mut column = Vec::new();
                        for c in &columns {
                            walk_all(&c["items"], &mut column);
                        }
                        out.extend(column);
                    }
                }
            } else {
                for c in &columns {
                    walk_all(&c["items"], out);
                }
            }
        }
        "Container" | "Column" => walk_all(&v["items"], out),
        "FactSet" => {
            for f in v["facts"].as_array().into_iter().flatten() {
                out.push(Block::Pair {
                    left: text_of(&f["title"]),
                    right: text_of(&f["value"]),
                });
            }
        }
        "Image" => {
            if let Some(share) = share_bar(v["url"].as_str().unwrap_or_default()) {
                out.push(Block::Bar(share));
            }
        }
        "Input.ChoiceSet" => {
            let question = Some(text_of(&v["label"]))
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| text_of(&v["placeholder"]));
            let options = v["choices"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| text_of(&c["title"]))
                .filter(|t| !t.is_empty())
                .collect();
            out.push(Block::Choices {
                question,
                options,
                multiple: v["isMultiSelect"] == Value::Bool(true),
            });
        }
        "ActionSet" => actions(&v["actions"], out),
        _ => {}
    }
}

fn actions(list: &Value, out: &mut Vec<Block>) {
    for a in list.as_array().into_iter().flatten() {
        let title = text_of(&a["title"]);
        match a["type"].as_str().unwrap_or_default() {
            "Action.OpenUrl" | "openUrl" => {
                let url = text_of(a.get("url").unwrap_or(&a["value"]));
                if url.starts_with("https://") {
                    out.push(Block::Link {
                        title: if title.is_empty() { url.clone() } else { title },
                        url,
                    });
                }
            }
            _ if !title.is_empty() => out.push(Block::Action(title)),
            _ => {}
        }
    }
}

fn hero(v: &Value, out: &mut Vec<Block>) {
    for (key, strong, subtle) in [
        ("title", true, false),
        ("subtitle", false, true),
        ("text", false, false),
    ] {
        let text = text_of(&v[key]);
        if !text.is_empty() {
            out.push(Block::Text {
                text,
                strong,
                subtle,
            });
        }
    }
    actions(&v["buttons"], out);
}

/// Forms draws a poll result's bar as a picture named after its share:
/// `teams-percentagebar-purple-017.png` is 17 %.
fn share_bar(url: &str) -> Option<u8> {
    let name = url.rsplit(['/', '%']).next()?;
    let digits = name.strip_suffix(".png")?.rsplit('-').next()?;
    if !url.contains("percentagebar") {
        return None;
    }
    digits.parse::<u8>().ok().map(|p| p.min(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message_with(card: &Value) -> String {
        let b64 = base64::engine::general_purpose::STANDARD.encode(card.to_string());
        format!(
            r#"<URIObject type="SWIFT.1">Card - access it on <a href="https://go.skype.com/cards.unsupported">x</a>. <Title>Card</Title><Swift b64="{b64}"></Swift></URIObject>"#
        )
    }

    #[test]
    fn a_forms_poll_reads_as_its_question_and_options() {
        let poll = serde_json::json!({
            "summary": "Jana sent a poll",
            "attachments": [{"contentType": "application/vnd.microsoft.card.adaptive", "content": {"type": "AdaptiveCard", "body": [
                {"type": "ColumnSet", "columns": [{"type": "Column", "items": [
                    {"type": "TextBlock", "text": "Poll: Names recorded ; Results shared", "isSubtle": true},
                    {"type": "TextBlock", "text": "Choice", "isVisible": false}]}]},
                {"type": "Container", "items": [{"type": "Input.ChoiceSet", "id": "choice", "label": "Which day?", "isMultiSelect": true,
                    "choices": [{"title": "Tuesday", "value": "0"}, {"title": "Wednesday", "value": "1"}]}]}
            ], "actions": [{"type": "Action.Submit", "title": "Submit Vote"}]}}]
        });
        let card = from_content(&message_with(&poll)).unwrap();
        assert_eq!(card.summary, "Jana sent a poll");
        assert_eq!(
            card.blocks,
            vec![
                Block::Text {
                    text: "Poll: Names recorded ; Results shared".into(),
                    strong: false,
                    subtle: true
                },
                Block::Choices {
                    question: "Which day?".into(),
                    options: vec!["Tuesday".into(), "Wednesday".into()],
                    multiple: true
                },
                Block::Action("Submit Vote".into()),
            ]
        );
        assert!(card.asks());
    }

    #[test]
    fn poll_results_read_as_options_with_their_shares() {
        let results = serde_json::json!({"attachments": [{"content": {"type": "AdaptiveCard", "body": [{"type": "Container", "items": [
            {"type": "ColumnSet", "columns": [
                {"type": "Column", "items": [{"type": "TextBlock", "text": "Tuesday", "weight": "bolder"}]},
                {"type": "Column", "items": [{"type": "TextBlock", "text": "17% (5)"}]}]},
            {"type": "Image", "url": "https://eu-prod.asyncgw.teams.microsoft.com/urlp/v1/url/content?url=https%3a%2f%2fforms.office.com%2fimages%2fbot%2fteams-percentagebar-purple-017.png"}
        ]}]}}]});
        let card = from_content(&message_with(&results)).unwrap();
        assert_eq!(
            card.blocks,
            vec![
                Block::Pair {
                    left: "Tuesday".into(),
                    right: "17% (5)".into()
                },
                Block::Bar(17)
            ]
        );
        assert!(!card.asks());
    }

    #[test]
    fn content_without_a_card_reads_as_none() {
        assert_eq!(from_content("<p>hello</p>"), None);
        assert_eq!(from_content(r#"<Swift b64="not base64!"></Swift>"#), None);
    }
}
