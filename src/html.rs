//! Teams message bodies are small HTML fragments (`<p>hi</p>`, `<div>..</div>`, mentions,
//! emoji `<img alt=..>`). For plain-text display we keep the text, turn block ends and
//! `<br>` into new lines, use an image's alt text, and decode entities. Tables are kept apart
//! (`with_tables`), as rows of cells, for showing as a grid.

/// Stands in the text where a table goes; the table itself is in the list beside it.
pub const TABLE_MARK: char = '\u{FFFC}';

/// A table of a message: rows of cell texts; the first row is a header when `header`.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub rows: Vec<Vec<String>>,
    pub header: bool,
}

/// A message quoted in a reply (Teams' `<blockquote itemtype="http://schema.skype.com/Reply">`).
#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    /// The quoted message's id.
    pub message_id: String,
    pub author: String,
    pub time_ms: Option<i64>,
    /// The start of the quoted message, as Teams sends it.
    pub preview: String,
}

/// The message's HTML without its reply quotes, and the quotes.
pub fn with_quotes(html: &str) -> (String, Vec<Quote>) {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut quotes = Vec::new();
    let mut at = 0;
    while let Some(off) = lower[at..].find("<blockquote") {
        let start = at + off;
        let Some(end_off) = lower[start..].find("</blockquote>") else {
            break;
        };
        let end = start + end_off + "</blockquote>".len();
        let block = &html[start..end];
        let open_end = block.find('>').unwrap_or(0);
        if !block[..open_end].contains("schema.skype.com/Reply") {
            out.push_str(&html[at..end]);
            at = end;
            continue;
        }
        out.push_str(&html[at..start]);
        let inner = |prop: &str| {
            let key = format!("itemprop=\"{prop}\"");
            let i = block.find(&key)?;
            let open = i + block[i..].find('>')? + 1;
            let close = open + block[open..].find("</")?;
            Some((
                block[..i].rfind('<').map(|t| &block[t..open]).unwrap_or(""),
                to_plain_text(&block[open..close]),
            ))
        };
        let (time_tag, _) = inner("time").unwrap_or_default();
        quotes.push(Quote {
            message_id: attribute(&block[..open_end], "itemid").unwrap_or_default(),
            author: inner("mri").map(|(_, t)| t).unwrap_or_default(),
            time_ms: attribute(time_tag, "itemid").and_then(|v| v.parse().ok()),
            preview: inner("preview").map(|(_, t)| t).unwrap_or_default(),
        });
        at = end;
    }
    out.push_str(&html[at..]);
    (out, quotes)
}

/// The message's text with each table replaced by `TABLE_MARK` on its own line, and the tables.
pub fn with_tables(html: &str) -> (String, Vec<Table>) {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<table") {
        return (convert(html, true), Vec::new());
    }
    let mut text_html = String::with_capacity(html.len());
    let mut tables = Vec::new();
    let mut at = 0;
    while let Some(off) = lower[at..].find("<table") {
        let start = at + off;
        let Some(end_off) = lower[start..].find("</table>") else {
            break;
        };
        let end = start + end_off + "</table>".len();
        text_html.push_str(&html[at..start]);
        text_html.push_str(&format!("<p>{TABLE_MARK}</p>"));
        tables.push(parse_table(&html[start..end]));
        at = end;
    }
    text_html.push_str(&html[at..]);
    (convert(&text_html, true), tables)
}

fn parse_table(html: &str) -> Table {
    let lower = html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut header = false;
    let mut at = 0;
    while let Some(off) = lower[at..].find("<tr") {
        let start = at + off;
        let end = lower[start..]
            .find("</tr>")
            .map(|e| start + e)
            .unwrap_or(html.len());
        let row_lower = &lower[start..end];
        let mut cells = Vec::new();
        let mut c_at = 0;
        loop {
            let td = row_lower[c_at..].find("<td");
            let th = row_lower[c_at..].find("<th");
            let (off, is_th) = match (td, th) {
                (Some(a), Some(b)) if b < a => (b, true),
                (Some(a), _) => (a, false),
                (None, Some(b)) => (b, true),
                (None, None) => break,
            };
            let cell_start = c_at + off;
            let Some(open_end) = row_lower[cell_start..]
                .find('>')
                .map(|e| cell_start + e + 1)
            else {
                break;
            };
            let close = if is_th { "</th>" } else { "</td>" };
            let cell_end = row_lower[open_end..]
                .find(close)
                .map(|e| open_end + e)
                .unwrap_or(row_lower.len());
            if is_th && rows.is_empty() {
                header = true;
            }
            cells.push(to_plain_text(&html[start + open_end..start + cell_end]).replace('\n', " "));
            c_at = (cell_end + close.len()).min(row_lower.len());
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
        at = end.max(start + 3);
    }
    Table { rows, header }
}

pub fn to_plain_text(html: &str) -> String {
    convert(html, false)
}

/// Teams emoji kept as pictures: `EMOJI_START` id `EMOJI_ALT` character `EMOJI_END` stand in
/// the text where each was, for drawing with Teams' own colour picture.
pub const EMOJI_START: char = '\u{E000}';
pub const EMOJI_ALT: char = '\u{E001}';
pub const EMOJI_END: char = '\u{E002}';

/// A piece of a message's text: words, a Teams emoji (its id and its character), or an emoji
/// written as characters that has a bundled picture (see emoji.rs).
#[derive(Debug, Clone, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    Emoji { id: &'a str, alt: &'a str },
    Char(&'a str),
}

/// Splits text made by `with_tables` into words and emoji.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(EMOJI_START) {
        if start > 0 {
            push_words(&mut out, &rest[..start]);
        }
        let after = &rest[start + EMOJI_START.len_utf8()..];
        let Some(end) = after.find(EMOJI_END) else {
            rest = after;
            continue;
        };
        let inner = &after[..end];
        let (id, alt) = inner.split_once(EMOJI_ALT).unwrap_or((inner, ""));
        out.push(Piece::Emoji { id, alt });
        rest = &after[end + EMOJI_END.len_utf8()..];
    }
    if !rest.is_empty() {
        push_words(&mut out, rest);
    }
    out
}

/// Pushes `text` as words, with the emoji characters in it as their own pieces.
fn push_words<'a>(out: &mut Vec<Piece<'a>>, mut text: &'a str) {
    while let Some(found) = crate::emoji::find(text) {
        if found.start > 0 {
            out.push(Piece::Text(&text[..found.start]));
        }
        out.push(Piece::Char(&text[found.clone()]));
        text = &text[found.end..];
    }
    if !text.is_empty() {
        out.push(Piece::Text(text));
    }
}

/// A link in a message: its words as they read in the text, and where it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub text: String,
    pub url: String,
}

/// Whether a link may be opened from a message: web pages and email only.
fn openable(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

/// The `<a href>` links of a message's HTML, in order.
pub fn links(html: &str) -> Vec<Link> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(off) = lower[at..].find("<a ") {
        let start = at + off;
        let Some(tag_end) = lower[start..].find('>').map(|e| start + e) else {
            break;
        };
        let Some(close) = lower[tag_end..].find("</a>").map(|e| tag_end + e) else {
            break;
        };
        let url = attribute(&html[start + 1..tag_end], "href")
            .map(|h| convert(&h, false))
            .unwrap_or_default();
        let text = to_plain_text(&html[tag_end + 1..close]);
        if openable(&url) && !text.is_empty() {
            out.push(Link { text, url });
        }
        at = close + 4;
    }
    out
}

/// The names a message mentions (`<span itemtype="http://schema.skype.com/Mention">`), in
/// order. Teams' own client marks each word of a name as a mention of its own.
pub fn mentions(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(off) = lower[at..].find("<span") {
        let start = at + off;
        let Some(tag_end) = lower[start..].find('>').map(|e| start + e) else {
            break;
        };
        at = tag_end + 1;
        if !lower[start..tag_end].contains("schema.skype.com/mention") {
            continue;
        }
        let Some(close) = lower[tag_end..].find("</span>").map(|e| tag_end + e) else {
            break;
        };
        let name = to_plain_text(&html[tag_end + 1..close]);
        if !name.trim().is_empty() {
            out.push(name.trim().to_string());
        }
        at = close + 7;
    }
    out
}

/// A run of a message's text: plain words, a link's words and where it goes, or a mentioned
/// name.
#[derive(Debug, Clone, PartialEq)]
pub enum Span<'a> {
    Text(&'a str),
    Link { text: &'a str, url: String },
    Mention(&'a str),
}

/// Where a link or a mention is in a message's text: a byte range and where it goes (nowhere
/// for a mention).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkAt {
    pub start: usize,
    pub end: usize,
    pub url: String,
    pub mention: bool,
}

/// The links and mentions of a whole message's text: its own links (`links`, found by their
/// words, in order and only as whole words), web addresses written out in it, and the names
/// it mentions (`mentions`, found the same way as its links).
pub fn find_links(text: &str, links: &[Link], mentions: &[String]) -> Vec<LinkAt> {
    let mut found: Vec<LinkAt> = Vec::new();
    let word_edge = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    };
    let mut from = 0;
    for l in links {
        let mut search = from;
        while let Some(off) = text[search..].find(l.text.as_str()) {
            let start = search + off;
            let end = start + l.text.len();
            let after = text[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
            if !word_edge(start) && !after {
                found.push(LinkAt {
                    start,
                    end,
                    url: l.url.clone(),
                    mention: false,
                });
                from = end;
                break;
            }
            search = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
    }
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    while let Some(start) = ["https://", "http://"]
        .iter()
        .filter_map(|p| lower[at..].find(p))
        .min()
        .map(|o| at + o)
    {
        let rest = &text[start..];
        let mut end = start
            + rest
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
                .unwrap_or(rest.len());
        // Sentence punctuation after an address isn't part of it; a closing bracket is only
        // when the address opened one.
        while let Some(c) = text[start..end].chars().last() {
            let unopened = matches!(c, ')' | ']')
                && !text[start..end].contains(if c == ')' { '(' } else { '[' });
            if matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '}') || unopened {
                end -= c.len_utf8();
            } else {
                break;
            }
        }
        if end > start + 8 && !found.iter().any(|f| start < f.end && end > f.start) {
            found.push(LinkAt {
                start,
                end,
                url: text[start..end].to_string(),
                mention: false,
            });
        }
        at = end.max(start + 1);
        while !text.is_char_boundary(at) {
            at += 1;
        }
    }
    let mut from = 0;
    for name in mentions {
        let mut search = from;
        while let Some(off) = text[search..].find(name.as_str()) {
            let start = search + off;
            let end = start + name.len();
            let after = text[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
            let taken = found.iter().any(|f| start < f.end && end > f.start);
            if !word_edge(start) && !after && !taken {
                found.push(LinkAt {
                    start,
                    end,
                    url: String::new(),
                    mention: true,
                });
                from = end;
                break;
            }
            search = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
    }
    found.sort_by_key(|f| f.start);
    found
}

/// Splits `part`, a piece of `whole` (a line of it, the words between two emoji), at the links
/// `find_links` found in `whole`.
pub fn spans_in<'a>(whole: &str, part: &'a str, found: &[LinkAt]) -> Vec<Span<'a>> {
    let base = (part.as_ptr() as usize)
        .checked_sub(whole.as_ptr() as usize)
        .filter(|b| b + part.len() <= whole.len());
    let Some(base) = base else {
        return vec![Span::Text(part)];
    };
    let mut out = Vec::new();
    let mut at = 0;
    for f in found {
        // A link that crosses into the part, or out of it, is cut to the part.
        let start = f.start.max(base).saturating_sub(base).max(at);
        let end = f.end.min(base + part.len()).saturating_sub(base);
        if end <= start || !part.is_char_boundary(start) || !part.is_char_boundary(end) {
            continue;
        }
        if start > at {
            out.push(Span::Text(&part[at..start]));
        }
        out.push(if f.mention {
            Span::Mention(&part[start..end])
        } else {
            Span::Link {
                text: &part[start..end],
                url: f.url.clone(),
            }
        });
        at = end;
    }
    if at < part.len() {
        out.push(Span::Text(&part[at..]));
    }
    out
}

/// `text` split at its links (see `find_links`).
#[cfg(test)]
pub fn link_spans<'a>(text: &'a str, links: &[Link]) -> Vec<Span<'a>> {
    spans_in(text, text, &find_links(text, links, &[]))
}

/// A one-line preview's text with Teams emoji kept as pictures (see `pieces`).
pub fn preview_text(html: &str) -> String {
    convert(html, true)
}

/// The text as plain characters: emoji as themselves, tables as "[table]" (for previews,
/// notifications and editing).
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for p in pieces(text) {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Emoji { alt, .. } | Piece::Char(alt) => out.push_str(alt),
        }
    }
    out.replace(TABLE_MARK, "[table]")
}

fn convert(html: &str, rich: bool) -> String {
    let mut out = String::with_capacity(html.len());
    let mut chars = html.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '<' => {
                let rest = &html[i..];
                // An unclosed tag runs to the end; `end` stays on a char boundary either way.
                let end = rest.find('>').map(|e| i + e).unwrap_or(html.len());
                let tag = &html[i + 1..end];
                handle_tag(tag, &mut out, rich);
                while let Some(&(j, _)) = chars.peek() {
                    if j > end {
                        break;
                    }
                    chars.next();
                }
            }
            '&' => {
                // Entities are short ASCII names; look for the ';' among the next few chars,
                // never slicing by byte count, as text after '&' may be multi-byte (č, ě...).
                let rest = &html[i..];
                let semi = rest
                    .char_indices()
                    .take(10)
                    .find(|&(_, ch)| ch == ';')
                    .map(|(k, _)| k);
                if let Some(semi) = semi
                    && let Some(decoded) = decode_entity(&rest[1..semi])
                {
                    out.push(decoded);
                    while chars.peek().is_some_and(|&(j, _)| j <= i + semi) {
                        chars.next();
                    }
                    continue;
                }
                out.push('&');
            }
            '\r' | '\n' => {
                if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                    out.push(' ');
                }
            }
            _ => out.push(c),
        }
    }
    let collapsed: Vec<&str> = out.lines().map(|l| l.trim_matches([' ', '\t'])).collect();
    // A line of nothing but non-breaking spaces is an empty line.
    let collapsed: Vec<&str> = collapsed
        .into_iter()
        .map(|l| {
            if l.chars().all(|c| c == '\u{A0}') {
                ""
            } else {
                l
            }
        })
        .collect();
    let mut text = collapsed.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    // Emoji variation selectors have no glyph in our fonts and would show as boxes.
    text.retain(|c| c != '\u{FE0F}' && c != '\u{FE0E}');
    text.trim_matches(|c: char| c.is_whitespace() && c != '\u{A0}')
        .to_string()
}

fn handle_tag(tag: &str, out: &mut String, rich: bool) {
    let lower = tag.trim().to_ascii_lowercase();
    let name: String = lower
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let closing = lower.starts_with('/');
    match name.as_str() {
        "br" => out.push('\n'),
        "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "blockquote" if closing => {
            if !out.ends_with('\n') {
                out.push('\n');
            }
        }
        "li" if !closing => out.push_str("• "),
        "img" => {
            let emoji_id =
                attribute(tag, "itemid").filter(|_| rich && tag.contains("schema.skype.com/Emoji"));
            match (emoji_id, attribute(tag, "alt")) {
                (Some(id), alt)
                    if id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
                {
                    out.push(EMOJI_START);
                    out.push_str(&id);
                    out.push(EMOJI_ALT);
                    out.push_str(&alt.unwrap_or_default());
                    out.push(EMOJI_END);
                }
                (_, Some(alt)) => out.push_str(&alt),
                _ => {}
            }
        }
        _ => {}
    }
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let start = lower.find(&format!("{name}=\""))? + name.len() + 2;
    let len = tag[start..].find('"')?;
    Some(tag[start..start + len].to_string())
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        // Kept as a non-breaking space: lines indented with them (text trees) stay indented.
        "nbsp" => Some('\u{A0}'),
        _ => {
            let num = entity.strip_prefix('#')?;
            let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse().ok()?
            };
            char::from_u32(code)
        }
    }
}

/// The outgoing side: plain text typed by the person, as the HTML body Teams sends.
pub fn from_plain_text(text: &str) -> String {
    format!("<p>{}</p>", escape(text).replace('\n', "<br>"))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A quote of another message, put before a reply's text, as Teams' clients write it (and
/// `with_quotes` reads it back).
pub fn reply_quote(q: &Quote, author_mri: &str) -> String {
    let time = q.time_ms.map(|t| t.to_string()).unwrap_or_default();
    format!(
        r#"<blockquote itemscope itemtype="http://schema.skype.com/Reply" itemid="{id}"><strong itemprop="mri" itemid="{mri}">{author}</strong><span itemprop="time" itemid="{time}"></span><p itemprop="preview">{preview}</p></blockquote>"#,
        id = escape(&q.message_id),
        mri = escape(author_mri),
        author = escape(&q.author),
        preview = escape(&q.preview),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_quotes_come_apart() {
        let html = r#"<blockquote itemscope itemtype="http://schema.skype.com/Reply" itemid="1795610337167"><strong itemprop="mri" itemid="8:orgid:b">Zuzana V</strong><span itemprop="time" itemid="1795610337167"></span><p itemprop="preview">Hele a tohle jsi nekde resil?</p></blockquote>
<p>Aha, ja uz asi vim</p>"#;
        let (rest, quotes) = with_quotes(html);
        assert_eq!(
            quotes,
            vec![Quote {
                message_id: "1795610337167".into(),
                author: "Zuzana V".into(),
                time_ms: Some(1795610337167),
                preview: "Hele a tohle jsi nekde resil?".into()
            }]
        );
        assert_eq!(to_plain_text(&rest), "Aha, ja uz asi vim");
        let plain = "<blockquote>just a quote</blockquote>";
        assert_eq!(
            with_quotes(plain),
            (plain.to_string(), Vec::new()),
            "other blockquotes stay"
        );
    }

    #[test]
    fn a_reply_quote_reads_back_as_written() {
        let q = Quote {
            message_id: "1795610337167".into(),
            author: "Zuzana <V>".into(),
            time_ms: Some(1795610337167),
            preview: "a & b \"c\"".into(),
        };
        let html = format!("{}<p>ok</p>", reply_quote(&q, "8:orgid:b"));
        let (rest, quotes) = with_quotes(&html);
        assert_eq!(quotes, vec![q]);
        assert_eq!(to_plain_text(&rest), "ok");
    }

    #[test]
    fn teams_emoji_stay_pictures_in_messages() {
        let html = r#"<p>benche&nbsp;<span><img itemtype="http://schema.skype.com/Emoji" itemid="grinningfacewithsmilingeyes" src="x" alt="😄"></span> ok</p>"#;
        let (text, _) = with_tables(html);
        let p = pieces(&text);
        assert_eq!(p[0], Piece::Text("benche\u{A0}"));
        assert_eq!(
            p[1],
            Piece::Emoji {
                id: "grinningfacewithsmilingeyes",
                alt: "😄"
            }
        );
        assert_eq!(
            pieces("ok 🍎 yes"),
            vec![Piece::Text("ok "), Piece::Char("🍎"), Piece::Text(" yes")]
        );
        assert_eq!(plain(&text), "benche\u{A0}😄 ok");
        assert_eq!(
            to_plain_text(html),
            "benche\u{A0}😄 ok",
            "previews keep the character"
        );
    }

    #[test]
    fn tables_come_apart_and_trees_keep_their_indent() {
        let html = "<p>raptor/<br>\n│&nbsp;&nbsp; ├── raptor-parent</p><table><thead><tr><th>Name</th><th>URL</th></tr></thead><tbody><tr><td>a</td><td><a href=\"x\"><code>https://x</code></a></td></tr></tbody></table><p>after</p>";
        let (text, tables) = with_tables(html);
        assert_eq!(tables.len(), 1);
        assert!(tables[0].header);
        assert_eq!(
            tables[0].rows,
            vec![
                vec!["Name".to_string(), "URL".into()],
                vec!["a".into(), "https://x".into()]
            ]
        );
        assert!(text.contains("│\u{A0}\u{A0} ├── raptor-parent"), "{text:?}");
        assert!(text.contains(TABLE_MARK) && text.ends_with("after"));
        assert_eq!(
            to_plain_text("<p>&nbsp;&nbsp;indented</p>"),
            "\u{A0}\u{A0}indented"
        );
    }

    #[test]
    fn paragraphs_and_entities() {
        assert_eq!(to_plain_text("<p>a &amp; b</p><p>c</p>"), "a & b\nc");
        assert_eq!(to_plain_text("<div>x<br>y</div>"), "x\ny");
        assert_eq!(
            to_plain_text("<p>hi <img alt=\"😀\" src=\"x\"></p>"),
            "hi 😀"
        );
    }

    #[test]
    fn multibyte_text_near_entities_and_tags() {
        assert_eq!(
            to_plain_text("<p>&nbsp; dvěma &quot;x&quot;</p>"),
            "\u{A0} dvěma \"x\""
        );
        assert_eq!(to_plain_text("a & čěšř ž;"), "a & čěšř ž;");
        assert_eq!(to_plain_text("ok <b"), "ok");
        assert_eq!(to_plain_text("ž<"), "ž");
    }

    #[test]
    fn round_trip() {
        assert_eq!(to_plain_text(&from_plain_text("1 < 2\nok")), "1 < 2\nok");
    }

    #[test]
    fn a_message_keeps_its_links_and_their_words() {
        let html = r#"<p>See <a href="https://example.org/a?x=1&amp;y=2" title="x">the plan</a> and <a href="javascript:alert(1)">this</a>.</p>"#;
        let found = links(html);
        assert_eq!(
            found,
            vec![Link {
                text: "the plan".into(),
                url: "https://example.org/a?x=1&y=2".into()
            }]
        );
        let text = to_plain_text(html);
        assert_eq!(
            link_spans(&text, &found),
            vec![
                Span::Text("See "),
                Span::Link {
                    text: "the plan",
                    url: "https://example.org/a?x=1&y=2".into()
                },
                Span::Text(" and this.")
            ]
        );
    }

    #[test]
    fn written_out_addresses_are_links_without_the_punctuation_after_them() {
        let text = "Docs at https://example.org/wiki/Foo_(bar). Or (https://example.org/x), ok?";
        assert_eq!(
            link_spans(text, &[]),
            vec![
                Span::Text("Docs at "),
                Span::Link {
                    text: "https://example.org/wiki/Foo_(bar)",
                    url: "https://example.org/wiki/Foo_(bar)".into()
                },
                Span::Text(". Or ("),
                Span::Link {
                    text: "https://example.org/x",
                    url: "https://example.org/x".into()
                },
                Span::Text("), ok?"),
            ]
        );
        assert_eq!(
            link_spans("čau https://", &[]),
            vec![Span::Text("čau https://")]
        );
    }

    #[test]
    fn mentioned_names_are_found_in_the_text() {
        let html = r#"<p>Hi <span itemtype="http://schema.skype.com/Mention" itemscope itemid="0">Jana</span>&nbsp;<span itemtype="http://schema.skype.com/Mention" itemscope itemid="1">Nováková</span>, Janak says hi</p>"#;
        let names = mentions(html);
        assert_eq!(names, vec!["Jana".to_string(), "Nováková".to_string()]);
        let text = to_plain_text(html);
        let spans = spans_in(&text, &text, &find_links(&text, &[], &names));
        assert_eq!(
            spans,
            vec![
                Span::Text("Hi "),
                Span::Mention("Jana"),
                Span::Text("\u{A0}"),
                Span::Mention("Nováková"),
                Span::Text(", Janak says hi"),
            ]
        );
    }

    #[test]
    fn links_are_found_once_in_the_whole_text_and_only_as_whole_words() {
        let links = vec![
            Link {
                text: "here".into(),
                url: "https://example.org/a".into(),
            },
            Link {
                text: "here".into(),
                url: "https://example.org/b".into(),
            },
        ];
        let text = "Tell me where it is: here\nAnd the other one: here";
        let found = find_links(text, &links, &[]);
        let (first, second) = text.split_once('\n').unwrap();
        assert_eq!(
            spans_in(text, first, &found),
            vec![
                Span::Text("Tell me where it is: "),
                Span::Link {
                    text: "here",
                    url: "https://example.org/a".into()
                }
            ]
        );
        assert_eq!(
            spans_in(text, second, &found),
            vec![
                Span::Text("And the other one: "),
                Span::Link {
                    text: "here",
                    url: "https://example.org/b".into()
                }
            ]
        );
    }
}
