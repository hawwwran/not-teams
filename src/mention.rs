//! @mentions in a message being typed: finding the "@name" being typed at the cursor, putting
//! a picked person in its place, and turning the text into the markup Teams sends.
//!
//! The message box holds plain text, so a picked person shows there as "@Name" and the draft
//! keeps a list of who was picked. On sending, each "@Name" still in the text becomes a
//! mention span (`itemtype="http://schema.skype.com/Mention"`, numbered by `itemid`), listed
//! again in the message's `properties.mentions`; one edited away stays plain text.

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct Mention {
    pub mri: String,
    pub name: String,
}

/// The "@name" being typed: where its "@" is (a character index) and what follows it up to
/// the cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct Typing {
    pub at: usize,
    pub query: String,
}

/// Stand-ins for mentions while the text is escaped; apart from html.rs's emoji marks.
const MARK_START: char = '\u{E010}';
const MARK_END: char = '\u{E011}';

/// The longest name part a mention query reaches back over.
const QUERY_MAX: usize = 40;

/// The "@name" the cursor (a character index) is in, if any: an "@" at the start or after a
/// space, then letters up to the cursor, with at most one space ("@jana no").
pub fn typing_at(text: &str, cursor: usize) -> Option<Typing> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let mut spaces = 0;
    for at in (cursor.saturating_sub(QUERY_MAX + 1)..cursor).rev() {
        match chars[at] {
            '@' => {
                if at > 0 && !chars[at - 1].is_whitespace() {
                    return None; // an address, not a mention
                }
                let query: String = chars[at + 1..cursor].iter().collect();
                if query.starts_with(' ') {
                    return None;
                }
                return Some(Typing { at, query });
            }
            ' ' => {
                spaces += 1;
                if spaces > 1 {
                    return None;
                }
            }
            c if c.is_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// Puts "@Name " in place of what `typing` covers, and gives the character index after it,
/// for the cursor. (Not up to the cursor: a click on the list has taken it away by then.)
pub fn insert(text: &mut String, typing: &Typing, name: &str) -> usize {
    let byte = |i: usize| text.char_indices().nth(i).map_or(text.len(), |(b, _)| b);
    let covered = 1 + typing.query.chars().count();
    let (start, end) = (byte(typing.at), byte(typing.at + covered));
    let put = format!("@{name} ");
    text.replace_range(start..end, &put);
    typing.at + put.chars().count()
}

/// Where each picked person's "@Name" is in `text` (byte ranges), in order.
pub fn found<'a>(text: &str, picked: &'a [Mention]) -> Vec<(std::ops::Range<usize>, &'a Mention)> {
    // Longest names first, so "@Jana Nováková" wins over a picked "@Jana".
    let mut picked: Vec<&Mention> = picked.iter().filter(|m| !m.name.is_empty()).collect();
    picked.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(off) = text[at..].find('@') {
        let start = at + off;
        let after = &text[start + 1..];
        // The whole name, not the start of a longer word ("@Petra" isn't a picked "Petr").
        let whole = |m: &&&Mention| {
            after
                .strip_prefix(m.name.as_str())
                .is_some_and(|rest| !rest.chars().next().is_some_and(char::is_alphanumeric))
        };
        match picked.iter().find(whole) {
            Some(m) => {
                let end = start + 1 + m.name.len();
                out.push((start..end, *m));
                at = end;
            }
            None => at = start + 1,
        }
    }
    out
}

/// The message as Teams' HTML, and its `properties.mentions` (a JSON string): each "@Name" of
/// a picked person becomes their mention.
pub fn markup(text: &str, picked: &[Mention]) -> (String, String) {
    let hits = found(text, picked);
    let mut plain = String::with_capacity(text.len());
    let mut at = 0;
    for (id, (range, _)) in hits.iter().enumerate() {
        plain.push_str(&text[at..range.start]);
        // Marked with characters no message types (private use), replaced once the text is
        // escaped.
        plain.push_str(&format!("{MARK_START}{id}{MARK_END}"));
        at = range.end;
    }
    plain.push_str(&text[at..]);
    let found: Vec<&Mention> = hits.iter().map(|(_, m)| *m).collect();
    let mut html = crate::html::from_plain_text(&plain);
    let mut listed: Vec<Value> = Vec::new();
    for (id, m) in found.iter().enumerate() {
        let name = crate::html::from_plain_text(&m.name);
        let name = name
            .strip_prefix("<p>")
            .and_then(|n| n.strip_suffix("</p>"))
            .unwrap_or(&name);
        html = html.replacen(
            &format!("{MARK_START}{id}{MARK_END}"),
            &format!(
                r#"<span itemtype="http://schema.skype.com/Mention" itemscope itemid="{id}">{name}</span>"#
            ),
            1,
        );
        listed.push(json!({
            "@type": "http://schema.skype.com/Mention",
            "itemid": id,
            "mri": m.mri,
            "mentionType": "person",
            "displayName": m.name,
        }));
    }
    (html, Value::Array(listed).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jana() -> Mention {
        Mention {
            mri: "8:orgid:j".into(),
            name: "Jana Nováková".into(),
        }
    }

    #[test]
    fn the_name_being_typed_is_found_at_the_cursor() {
        let t = "hi @jan";
        assert_eq!(
            typing_at(t, 7),
            Some(Typing {
                at: 3,
                query: "jan".into()
            })
        );
        assert_eq!(typing_at("@", 1).map(|t| t.query), Some(String::new()));
        assert_eq!(
            typing_at("@jana no", 8).map(|t| t.query),
            Some("jana no".into())
        );
        assert_eq!(typing_at("@jana no va", 11), None, "two spaces end it");
        assert_eq!(typing_at("me@example.org", 14), None, "an address");
        assert_eq!(typing_at("hi @jan\nok", 10), None, "a new line ends it");
        assert_eq!(typing_at("@ jan", 5), None);
    }

    #[test]
    fn a_picked_person_replaces_what_was_typed() {
        let mut t = "hi @jan, ok".to_string();
        let typing = typing_at(&t, 7).unwrap();
        let cursor = insert(&mut t, &typing, "Jana Nováková");
        assert_eq!(t, "hi @Jana Nováková , ok");
        assert_eq!(cursor, "hi @Jana Nováková ".chars().count());
    }

    #[test]
    fn picked_names_become_mentions_and_the_rest_stays_text() {
        let (html, listed) = markup("@Jana Nováková & <b>@Petr</b>", &[jana()]);
        assert_eq!(
            html,
            r#"<p><span itemtype="http://schema.skype.com/Mention" itemscope itemid="0">Jana Nováková</span> &amp; &lt;b&gt;@Petr&lt;/b&gt;</p>"#
        );
        let listed: Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(listed[0]["mri"], "8:orgid:j");
        assert_eq!(listed[0]["itemid"], 0);
        assert_eq!(listed[0]["displayName"], "Jana Nováková");
        assert_eq!(listed.as_array().unwrap().len(), 1);
    }

    #[test]
    fn each_mention_of_a_person_is_numbered() {
        let (html, listed) = markup("@Jana Nováková and @Jana Nováková", &[jana(), jana()]);
        assert!(
            html.contains(r#"itemid="0""#) && html.contains(r#"itemid="1""#),
            "{html}"
        );
        let listed: Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_name_edited_away_is_sent_as_typed() {
        let (html, listed) = markup("@Jana Novák", &[jana()]);
        assert_eq!(html, "<p>@Jana Novák</p>");
        assert_eq!(listed, "[]");
    }
}
