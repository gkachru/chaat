//! Adaptive Cards, read for display only. Chaat draws what a card says and
//! offers its links; it never submits a card or fetches its images.

use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;

pub mod markdown;

/// A parsed card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub body: Vec<Element>,
    pub actions: Vec<CardAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    Text {
        text: String,
        size: TextSize,
        bold: bool,
        subtle: bool,
        /// A TextBlock reads the documented Markdown subset
        /// (`markdown`); a RichTextBlock's text is literal.
        markdown: bool,
    },
    Facts(Vec<(String, String)>),
    Container(Vec<Element>),
    Columns(Vec<Column>),
    Image {
        alt: Option<String>,
        url: Option<String>,
        /// The declared width and height in points (`"20px"`, or the
        /// `size` keyword); `None` when the card leaves it to the image.
        width: Option<u16>,
        height: Option<u16>,
    },
    Actions(Vec<CardAction>),
    /// An element Chaat does not draw, by its type name.
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub width: ColumnWidth,
    pub items: Vec<Element>,
}

/// A column's `width`: as wide as its content, a share of what is left
/// (`"stretch"` is a weight of 1, the default), or fixed points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnWidth {
    Auto,
    Weight(u16),
    Pixels(u16),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextSize {
    Small,
    #[default]
    Default,
    Medium,
    Large,
    ExtraLarge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardAction {
    OpenUrl { title: String, url: String },
    Unsupported { title: String },
}

const MAX_INPUT: usize = 256 * 1024;
const MAX_DEPTH: usize = 8;
const MAX_ELEMENTS: usize = 200;

/// Reads a card's JSON. `None` when it is not a card Chaat can read.
pub fn parse(json: &str) -> Option<Card> {
    parse_in(json, &crate::time::local_zone())
}

/// [`parse`] with `{{DATE()}}` and `{{TIME()}}` shown in `tz`.
pub fn parse_in(json: &str, tz: &TimeZone) -> Option<Card> {
    if json.len() > MAX_INPUT {
        return None;
    }
    let value: Value = serde_json::from_str(json).ok()?;
    let root = value.as_object()?;
    let mut reader = Reader { count: 0, tz };
    if is_message_card(&value) {
        return Some(reader.message_card(&value));
    }
    if root.get("type").and_then(Value::as_str) != Some("AdaptiveCard") {
        return None;
    }
    let body = reader.elements(root.get("body"), 1);
    let actions = actions(root.get("actions"));
    Some(Card { body, actions })
}

struct Reader<'a> {
    count: usize,
    tz: &'a TimeZone,
}

impl Reader<'_> {
    fn elements(&mut self, value: Option<&Value>, depth: usize) -> Vec<Element> {
        let Some(list) = value.and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in list {
            if self.count >= MAX_ELEMENTS {
                break;
            }
            self.count += 1;
            out.push(self.element(item, depth));
        }
        out
    }

    fn element(&mut self, value: &Value, depth: usize) -> Element {
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        if depth > MAX_DEPTH {
            return Element::Unsupported("depth".into());
        }
        match kind {
            "TextBlock" => Element::Text {
                text: expand_dates(&str_of(value, "text"), self.tz),
                size: size_of(value),
                bold: value
                    .get("weight")
                    .and_then(Value::as_str)
                    .is_some_and(|w| w.eq_ignore_ascii_case("bolder")),
                subtle: value
                    .get("isSubtle")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                markdown: true,
            },
            "RichTextBlock" => {
                let text = value
                    .get("inlines")
                    .and_then(Value::as_array)
                    .map(|runs| {
                        runs.iter()
                            .map(|run| match run {
                                Value::String(s) => s.clone(),
                                _ => str_of(run, "text"),
                            })
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                Element::Text {
                    text,
                    size: TextSize::Default,
                    bold: false,
                    subtle: false,
                    markdown: false,
                }
            }
            "FactSet" => Element::Facts(
                value
                    .get("facts")
                    .and_then(Value::as_array)
                    .map(|facts| {
                        facts
                            .iter()
                            .map(|f| (str_of(f, "title"), str_of(f, "value")))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "Container" => Element::Container(self.elements(value.get("items"), depth + 1)),
            "ColumnSet" => {
                let mut columns = Vec::new();
                for column in value
                    .get("columns")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if self.count >= MAX_ELEMENTS {
                        break;
                    }
                    if column.get("type").and_then(Value::as_str) != Some("Column") {
                        continue;
                    }
                    self.count += 1;
                    columns.push(Column {
                        width: column_width(column.get("width")),
                        items: self.elements(column.get("items"), depth + 1),
                    });
                }
                Element::Columns(columns)
            }
            "Image" => {
                let (width, height) = image_size(value);
                Element::Image {
                    alt: opt_str(value, "altText"),
                    url: opt_str(value, "url"),
                    width,
                    height,
                }
            }
            "ActionSet" => Element::Actions(actions(value.get("actions"))),
            other => Element::Unsupported(other.to_string()),
        }
    }
}

/// An Office 365 connector card (`MessageCard`), as Jira, Azure DevOps
/// and incoming webhooks post them: `@type` says so, or, without a `type`,
/// it has the shape (sections, or a title or text).
fn is_message_card(value: &Value) -> bool {
    if value.get("@type").and_then(Value::as_str) == Some("MessageCard") {
        return true;
    }
    value.get("type").is_none()
        && (value.get("sections").is_some_and(Value::is_array)
            || value.get("title").is_some_and(Value::is_string)
            || value.get("text").is_some_and(Value::is_string))
}

impl Reader<'_> {
    /// A connector card in the Adaptive Card model: the title, then each
    /// section's title, activity (title, subtitle, text), facts and text,
    /// and its Open URI buttons. Its images are not drawn: they are
    /// avatars and logos, and never fetched.
    fn message_card(&mut self, card: &Value) -> Card {
        let mut body = Vec::new();
        let text = |text: String, size, bold, subtle| Element::Text {
            text,
            size,
            bold,
            subtle,
            markdown: true,
        };
        let push = |reader: &mut Self, body: &mut Vec<Element>, element| {
            if reader.count < MAX_ELEMENTS {
                reader.count += 1;
                body.push(element);
            }
        };
        let field = |value: &Value, key: &str| {
            opt_str(value, key)
                .map(|t| html_to_markdown(&t))
                .filter(|t| !t.is_empty())
        };
        if let Some(title) = field(card, "title") {
            push(self, &mut body, text(title, TextSize::Medium, true, false));
        }
        if let Some(t) = field(card, "text") {
            push(self, &mut body, text(t, TextSize::Default, false, false));
        }
        let mut actions = Vec::new();
        for section in card
            .get("sections")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(t) = field(section, "title") {
                push(self, &mut body, text(t, TextSize::Default, true, false));
            }
            if let Some(t) = field(section, "activityTitle") {
                push(self, &mut body, text(t, TextSize::Default, true, false));
            }
            if let Some(t) = field(section, "activitySubtitle") {
                push(self, &mut body, text(t, TextSize::Small, false, true));
            }
            if let Some(t) = field(section, "activityText") {
                push(self, &mut body, text(t, TextSize::Default, false, false));
            }
            let facts: Vec<(String, String)> = section
                .get("facts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(MAX_ELEMENTS)
                .map(|f| {
                    (
                        html_to_markdown(&str_of(f, "name")),
                        html_to_markdown(&str_of(f, "value")),
                    )
                })
                .filter(|(n, v)| !n.is_empty() || !v.is_empty())
                .collect();
            if !facts.is_empty() {
                push(self, &mut body, Element::Facts(facts));
            }
            if let Some(t) = field(section, "text") {
                push(self, &mut body, text(t, TextSize::Default, false, false));
            }
            actions.extend(message_card_actions(section.get("potentialAction")));
        }
        let mut all = message_card_actions(card.get("potentialAction"));
        all.extend(actions);
        all.truncate(MAX_ELEMENTS);
        Card { body, actions: all }
    }
}

/// A connector card's text is often HTML (`<p>`, `<strong>`, `<em>`, `<a>`,
/// entities), where Teams draws it formatted. This turns it into the
/// Markdown subset the card text is drawn with: bold, italic, web links and
/// line breaks; other tags are dropped and their text kept. Text without
/// tags or entities is returned trimmed, as written.
fn html_to_markdown(text: &str) -> String {
    if !text.contains('<') && !text.contains('&') {
        return text.trim().to_owned();
    }
    let mut out = String::with_capacity(text.len());
    // The open links' targets, so `</a>` closes the right one.
    let mut links: Vec<Option<String>> = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
        {
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase();
            match (name.as_str(), closing) {
                ("strong" | "b", _) => out.push_str("**"),
                ("em" | "i", _) => out.push('_'),
                ("br", _) => out.push('\n'),
                ("p" | "div" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                    out.push('\n')
                }
                ("p" | "div" | "ul" | "ol" | "table", false) if !out.ends_with('\n') => {
                    out.push('\n')
                }
                ("li", false) => {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str("- ");
                }
                ("a", false) => {
                    let href = attribute(tag, "href")
                        .map(|h| decode_entities(&h))
                        .filter(|h| is_web_url(h));
                    if href.is_some() {
                        out.push('[');
                    }
                    links.push(href);
                }
                ("a", true) => {
                    if let Some(Some(href)) = links.pop() {
                        out.push_str("](");
                        out.push_str(href.trim());
                        out.push(')');
                    }
                }
                _ => {}
            }
            continue;
        }
        if c == '&'
            && let Some(end) = rest[..rest.len().min(12)].find(';')
            && let Some(decoded) = entity(&rest[1..end])
        {
            out.push(decoded);
            rest = &rest[end + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    // At most one blank line, no spaces around line ends.
    let mut tidy = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines().map(str::trim) {
        if line.is_empty() {
            blank += 1;
            if blank > 1 || tidy.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        tidy.push_str(line);
        tidy.push('\n');
    }
    tidy.trim().to_owned()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let value = &tag[at..];
    let (quote, value) = match value.chars().next()? {
        q @ ('"' | '\'') => (Some(q), &value[1..]),
        _ => (None, value),
    };
    let end = match quote {
        Some(q) => value.find(q)?,
        None => value.find(char::is_whitespace).unwrap_or(value.len()),
    };
    Some(value[..end].to_owned())
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" | "#39" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|c| !c.is_control() || *c == '\n')
        }
    }
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match rest[..rest.len().min(12)]
            .find(';')
            .and_then(|end| entity(&rest[1..end]).map(|c| (end, c)))
        {
            Some((end, c)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `OpenUri` (its `default` target, else the first) and the older
/// `ViewAction` open a web link; anything else (`HttpPOST`, `ActionCard`)
/// needs Teams.
fn message_card_actions(value: Option<&Value>) -> Vec<CardAction> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .take(MAX_ELEMENTS)
        .map(|action| {
            let title = str_of(action, "name");
            let url = match action.get("@type").and_then(Value::as_str) {
                Some("OpenUri") => {
                    let targets = action.get("targets").and_then(Value::as_array);
                    let pick = targets.and_then(|t| {
                        t.iter()
                            .find(|t| {
                                t.get("os")
                                    .and_then(Value::as_str)
                                    .is_some_and(|os| os.eq_ignore_ascii_case("default"))
                            })
                            .or_else(|| t.first())
                    });
                    pick.and_then(|t| opt_str(t, "uri"))
                }
                Some("ViewAction") => action
                    .get("target")
                    .and_then(Value::as_array)
                    .and_then(|t| t.first())
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                _ => None,
            };
            match url {
                Some(url) if is_web_url(&url) => CardAction::OpenUrl {
                    title,
                    url: url.trim().to_owned(),
                },
                _ => CardAction::Unsupported { title },
            }
        })
        .collect()
}

fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn str_of(value: &Value, key: &str) -> String {
    opt_str(value, key).unwrap_or_default()
}

fn opt_str(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// `"20px"` as 20 points; larger than any card is drawn, or not pixels,
/// is `None`.
fn pixels(value: Option<&Value>) -> Option<u16> {
    let text = value?.as_str()?.trim();
    let number = text.strip_suffix("px")?.trim().parse::<f32>().ok()?;
    (1.0..=2000.0)
        .contains(&number)
        .then(|| number.round() as u16)
}

fn column_width(value: Option<&Value>) -> ColumnWidth {
    match value {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|w| *w > 0.0)
            .map_or(ColumnWidth::Weight(1), |w| {
                ColumnWidth::Weight(w.round().clamp(1.0, 1000.0) as u16)
            }),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.eq_ignore_ascii_case("auto") {
                ColumnWidth::Auto
            } else if let Some(px) = pixels(value) {
                ColumnWidth::Pixels(px)
            } else if let Ok(w) = s.parse::<f32>()
                && w > 0.0
            {
                ColumnWidth::Weight(w.round().clamp(1.0, 1000.0) as u16)
            } else {
                ColumnWidth::Weight(1)
            }
        }
        _ => ColumnWidth::Weight(1),
    }
}

/// An Image's declared size: `width` and `height` in pixels win over the
/// `size` keyword (the Adaptive Cards host defaults: 40, 80 and 160).
fn image_size(value: &Value) -> (Option<u16>, Option<u16>) {
    let width = pixels(value.get("width"));
    let height = pixels(value.get("height"));
    if width.is_some() || height.is_some() {
        return (width, height);
    }
    let side = match value
        .get("size")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("small") => Some(40),
        Some("medium") => Some(80),
        Some("large") => Some(160),
        _ => None,
    };
    (side, side)
}

/// Replaces the documented TextBlock functions `{{DATE(iso, STYLE)}}` and
/// `{{TIME(iso)}}` with the date or time in `tz`. One that does not read
/// stays as written.
fn expand_dates(text: &str, tz: &TimeZone) -> String {
    if !text.contains("{{") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after
            .find("}}")
            .and_then(|end| date_function(&after[..end], tz).map(|s| (end, s)))
        {
            Some((end, shown)) => {
                out.push_str(&shown);
                rest = &after[end + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn date_function(call: &str, tz: &TimeZone) -> Option<String> {
    let call = call.trim();
    let (name, args) = call.split_once('(')?;
    let args = args.strip_suffix(')')?;
    let mut parts = args.split(',').map(str::trim);
    let at = parts
        .next()?
        .parse::<Timestamp>()
        .ok()?
        .to_zoned(tz.clone());
    let style = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let format = match (name.trim(), style.map(str::to_ascii_uppercase).as_deref()) {
        ("TIME", None) => "%H:%M",
        ("DATE", None | Some("COMPACT")) => "%-d %b %Y",
        ("DATE", Some("SHORT")) => "%a %-d %b %Y",
        ("DATE", Some("LONG")) => "%A %-d %B %Y",
        _ => return None,
    };
    Some(at.strftime(format).to_string())
}

fn size_of(value: &Value) -> TextSize {
    match value
        .get("size")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("small") => TextSize::Small,
        Some("medium") => TextSize::Medium,
        Some("large") => TextSize::Large,
        Some("extralarge") => TextSize::ExtraLarge,
        _ => TextSize::Default,
    }
}

fn actions(value: Option<&Value>) -> Vec<CardAction> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().take(MAX_ELEMENTS).map(action).collect())
        .unwrap_or_default()
}

fn action(value: &Value) -> CardAction {
    let title = str_of(value, "title");
    if value.get("type").and_then(Value::as_str) == Some("Action.OpenUrl")
        && let Some(url) = value.get("url").and_then(Value::as_str)
    {
        let url = url.trim();
        if is_web_url(url) {
            return CardAction::OpenUrl {
                title,
                url: url.to_string(),
            };
        }
    }
    CardAction::Unsupported { title }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(body: &str) -> String {
        format!(r#"{{"type":"AdaptiveCard","body":{body}}}"#)
    }

    #[test]
    fn text_example() {
        let c = parse(r#"{"type":"AdaptiveCard","body":[{"type":"TextBlock","text":"Hi","weight":"Bolder","size":"Large"}]}"#).unwrap();
        assert_eq!(
            c,
            Card {
                body: vec![Element::Text {
                    text: "Hi".into(),
                    size: TextSize::Large,
                    bold: true,
                    subtle: false,
                    markdown: true
                }],
                actions: vec![]
            }
        );
    }

    #[test]
    fn facts_and_openurl_example() {
        let c = parse(r#"{"type":"AdaptiveCard","body":[{"type":"FactSet","facts":[{"title":"Owner","value":"Ada"}]}],"actions":[{"type":"Action.OpenUrl","title":"Open","url":"https://x.test"}]}"#).unwrap();
        assert_eq!(
            c.body,
            vec![Element::Facts(vec![("Owner".into(), "Ada".into())])]
        );
        assert_eq!(
            c.actions,
            vec![CardAction::OpenUrl {
                title: "Open".into(),
                url: "https://x.test".into()
            }]
        );
    }

    #[test]
    fn non_card_is_none() {
        assert_eq!(parse("[1]"), None);
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"type":"Other"}"#), None);
        assert_eq!(parse(r#"{"body":[]}"#), None);
    }

    #[test]
    fn depth_capped_at_8() {
        let mut body = String::from(r#"{"type":"TextBlock","text":"x"}"#);
        for _ in 0..9 {
            body = format!(r#"{{"type":"Container","items":[{body}]}}"#);
        }
        let c = parse(&card(&format!("[{body}]"))).unwrap();
        let mut cur = &c.body[0];
        for _ in 0..8 {
            let Element::Container(items) = cur else {
                panic!("expected container")
            };
            cur = &items[0];
        }
        assert_eq!(cur, &Element::Unsupported("depth".into()));
    }

    #[test]
    fn input_is_unsupported() {
        let c = parse(&card(r#"[{"type":"Input.Text","id":"a"}]"#)).unwrap();
        assert_eq!(c.body, vec![Element::Unsupported("Input.Text".into())]);
    }

    #[test]
    fn submit_is_unsupported_action() {
        let c = parse(
            r#"{"type":"AdaptiveCard","actions":[{"type":"Action.Submit","title":"Go"},{"type":"Action.Execute","title":"Run"}]}"#,
        )
        .unwrap();
        assert_eq!(
            c.actions,
            vec![
                CardAction::Unsupported { title: "Go".into() },
                CardAction::Unsupported {
                    title: "Run".into()
                }
            ]
        );
    }

    #[test]
    fn openurl_non_http_is_unsupported() {
        let c = parse(
            r#"{"type":"AdaptiveCard","actions":[{"type":"Action.OpenUrl","title":"X","url":"javascript:alert(1)"},{"type":"Action.OpenUrl","title":"F","url":"file:///c:/a"}]}"#,
        )
        .unwrap();
        assert!(
            c.actions
                .iter()
                .all(|a| matches!(a, CardAction::Unsupported { .. }))
        );
    }

    #[test]
    fn richtextblock_joins_runs() {
        let c = parse(&card(
            r#"[{"type":"RichTextBlock","inlines":[{"type":"TextRun","text":"Hello "},{"type":"TextRun","text":"world"}]}]"#,
        ))
        .unwrap();
        let Element::Text { text, .. } = &c.body[0] else {
            panic!()
        };
        assert_eq!(text, "Hello world");
    }

    #[test]
    fn only_textblock_reads_markdown() {
        let c = parse(&card(
            r#"[{"type":"TextBlock","text":"**a**"},{"type":"RichTextBlock","inlines":[{"type":"TextRun","text":"**a**"}]}]"#,
        ))
        .unwrap();
        let flags: Vec<bool> = c
            .body
            .iter()
            .map(|e| match e {
                Element::Text { markdown, .. } => *markdown,
                _ => panic!(),
            })
            .collect();
        assert_eq!(flags, [true, false]);
    }

    #[test]
    fn columnset_columns() {
        let c = parse(&card(
            r#"[{"type":"ColumnSet","columns":[{"type":"Column","items":[{"type":"TextBlock","text":"a"}]},{"type":"Column","items":[{"type":"TextBlock","text":"b"},{"type":"TextBlock","text":"c"}]}]}]"#,
        ))
        .unwrap();
        let Element::Columns(cols) = &c.body[0] else {
            panic!()
        };
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0].items.len(), 1);
        assert_eq!(cols[1].items.len(), 2);
        assert_eq!(cols[0].width, ColumnWidth::Weight(1));
    }

    #[test]
    fn image_keeps_alt_and_url() {
        let c = parse(&card(
            r#"[{"type":"Image","altText":"logo","url":"https://x.test/a.png"}]"#,
        ))
        .unwrap();
        assert_eq!(
            c.body,
            vec![Element::Image {
                alt: Some("logo".into()),
                url: Some("https://x.test/a.png".into()),
                width: None,
                height: None,
            }]
        );
    }

    #[test]
    fn image_sizes() {
        let c = parse(&card(
            r#"[{"type":"Image","url":"u","height":"20px"},{"type":"Image","size":"Small"},{"type":"Image","width":"30px","size":"large"},{"type":"Image","height":"auto"}]"#,
        ))
        .unwrap();
        let sizes: Vec<_> = c
            .body
            .iter()
            .map(|e| match e {
                Element::Image { width, height, .. } => (*width, *height),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            sizes,
            [
                (None, Some(20)),
                (Some(40), Some(40)),
                (Some(30), None),
                (None, None)
            ]
        );
    }

    #[test]
    fn column_widths() {
        let c = parse(&card(
            r#"[{"type":"ColumnSet","columns":[{"type":"Column","width":"auto"},{"type":"Column","width":"stretch"},{"type":"Column","width":2},{"type":"Column","width":"3"},{"type":"Column","width":"50px"},{"type":"Column"},{"type":"Column","width":"odd"}]}]"#,
        ))
        .unwrap();
        let Element::Columns(cols) = &c.body[0] else {
            panic!()
        };
        let widths: Vec<_> = cols.iter().map(|c| c.width).collect();
        assert_eq!(
            widths,
            [
                ColumnWidth::Auto,
                ColumnWidth::Weight(1),
                ColumnWidth::Weight(2),
                ColumnWidth::Weight(3),
                ColumnWidth::Pixels(50),
                ColumnWidth::Weight(1),
                ColumnWidth::Weight(1),
            ]
        );
    }

    #[test]
    fn connector_card_reads_title_sections_facts_and_links() {
        let json = r#"{"@type":"MessageCard","title":"Issue updated: KM-1","sections":[{"activityTitle":"Ada","activitySubtitle":"just now","activityImage":"https://x.test/a.png","facts":[{"name":"Status:","value":"Open --> Done"},{"name":"","value":""}],"text":"**Important:** see [docs](https://x.test/d)"}],"potentialAction":[{"@type":"OpenUri","name":"View","targets":[{"os":"android","uri":"https://a.test"},{"os":"default","uri":"https://x.test/i"}]},{"@type":"ViewAction","name":"Old","target":["https://x.test/o"]},{"@type":"HttpPOST","name":"Ack"},{"@type":"OpenUri","name":"Bad","targets":[{"os":"default","uri":"javascript:x"}]}]}"#;
        let c = parse(json).unwrap();
        let texts: Vec<(&str, TextSize, bool, bool)> = c
            .body
            .iter()
            .filter_map(|e| match e {
                Element::Text {
                    text,
                    size,
                    bold,
                    subtle,
                    ..
                } => Some((text.as_str(), *size, *bold, *subtle)),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                ("Issue updated: KM-1", TextSize::Medium, true, false),
                ("Ada", TextSize::Default, true, false),
                ("just now", TextSize::Small, false, true),
                (
                    "**Important:** see [docs](https://x.test/d)",
                    TextSize::Default,
                    false,
                    false
                ),
            ]
        );
        assert!(c.body.contains(&Element::Facts(vec![(
            "Status:".into(),
            "Open --> Done".into()
        )])));
        assert!(!c.body.iter().any(|e| matches!(e, Element::Image { .. })));
        assert_eq!(
            c.actions,
            [
                CardAction::OpenUrl {
                    title: "View".into(),
                    url: "https://x.test/i".into()
                },
                CardAction::OpenUrl {
                    title: "Old".into(),
                    url: "https://x.test/o".into()
                },
                CardAction::Unsupported {
                    title: "Ack".into()
                },
                CardAction::Unsupported {
                    title: "Bad".into()
                },
            ]
        );
    }

    #[test]
    fn connector_html_becomes_markdown() {
        assert_eq!(html_to_markdown("<p>Aditya Bhatt</p>"), "Aditya Bhatt");
        assert_eq!(
            html_to_markdown("<p>Integration Testing --&gt; Reopened</p>"),
            "Integration Testing --> Reopened"
        );
        assert_eq!(
            html_to_markdown(
                r#"<p><strong>Important</strong>:&nbsp; <em>You must update. <a href="https://aka.ms/x?a=1&amp;b=2">Learn more</a></em></p>"#
            ),
            "**Important**:  _You must update. [Learn more](https://aka.ms/x?a=1&b=2)_"
        );
        assert_eq!(
            html_to_markdown("<p>one</p><p>two<br>three</p>"),
            "one\ntwo\nthree"
        );
        assert_eq!(
            html_to_markdown("<ul><li>a</li><li>b</li></ul>"),
            "- a\n- b"
        );
        // Links that aren't web links keep only their text.
        assert_eq!(
            html_to_markdown(r#"<a href="javascript:x">click</a>"#),
            "click"
        );
        // Plain text and stray brackets stay as written.
        assert_eq!(html_to_markdown("  a < b & c  "), "a < b & c");
        assert_eq!(html_to_markdown("x &unknown; y"), "x &unknown; y");
        assert_eq!(html_to_markdown("&#x41;&#66;"), "AB");
    }

    #[test]
    fn connector_card_html_fields_and_facts() {
        let c = parse(
            r#"{"@type":"MessageCard","sections":[{"activityTitle":"<p>Ada</p>","facts":[{"name":"Status:","value":"<p>A --&gt; B</p>"}]}]}"#,
        )
        .unwrap();
        assert!(matches!(&c.body[0], Element::Text { text, .. } if text == "Ada"));
        assert_eq!(
            c.body[1],
            Element::Facts(vec![("Status:".into(), "A --> B".into())])
        );
    }

    #[test]
    fn connector_card_without_type_tag() {
        let c = parse(r#"{"summary":"s","sections":[{"activityTitle":"Deployed"}]}"#).unwrap();
        assert_eq!(c.body.len(), 1);
        assert_eq!(parse(r#"{"type":"Other","sections":[]}"#), None);
    }

    #[test]
    fn date_and_time_functions_in_local_time() {
        let tz = TimeZone::fixed(jiff::tz::offset(5));
        let json = card(
            r#"[{"type":"TextBlock","text":"{{DATE(2026-12-10T09:57:22+00:00, SHORT)}} at {{TIME(2026-12-10T09:57:22+00:00)}}"}]"#,
        );
        let Element::Text { text, .. } = &parse_in(&json, &tz).unwrap().body[0] else {
            panic!()
        };
        assert_eq!(text, "Thu 10 Dec 2026 at 14:57");
        let show = |t: &str| expand_dates(t, &tz);
        assert_eq!(show("{{DATE(2026-12-10T22:00:00Z)}}"), "11 Dec 2026");
        assert_eq!(
            show("{{DATE(2026-12-10T09:00:00Z, LONG)}}"),
            "Thursday 10 December 2026"
        );
        assert_eq!(
            show("{{DATE(2026-12-10T09:00:00Z,compact)}}"),
            "10 Dec 2026"
        );
    }

    #[test]
    fn unreadable_date_functions_stay_literal() {
        let tz = TimeZone::UTC;
        for text in [
            "{{DATE(not a date)}}",
            "{{DATE(2026-12-10T09:00:00Z, WEEKLY)}}",
            "{{TIME(2026-12-10T09:00:00Z, SHORT)}}",
            "{{NOW()}}",
            "{{DATE(2026-12-10T09:00:00Z)",
            "{{ {{",
        ] {
            assert_eq!(expand_dates(text, &tz), text);
        }
        assert_eq!(
            expand_dates("a {{x}} {{TIME(2026-12-10T09:00:00Z)}}", &tz),
            "a {{x}} 09:00"
        );
    }

    #[test]
    fn oversize_input_rejected() {
        let big = "a".repeat(MAX_INPUT + 1);
        let json = card(&format!(r#"[{{"type":"TextBlock","text":"{big}"}}]"#));
        assert_eq!(parse(&json), None);
    }

    #[test]
    fn elements_capped_at_200() {
        let items = vec![r#"{"type":"TextBlock","text":"x"}"#; 500].join(",");
        let c = parse(&card(&format!("[{items}]"))).unwrap();
        assert_eq!(c.body.len(), 200);
    }

    #[test]
    fn unknown_type_unsupported_and_actionset() {
        let c = parse(&card(
            r#"[{"type":"Media"},{"type":"ActionSet","actions":[{"type":"Action.OpenUrl","title":"o","url":"http://a.test"}]}]"#,
        ))
        .unwrap();
        assert_eq!(c.body[0], Element::Unsupported("Media".into()));
        assert!(matches!(&c.body[1], Element::Actions(a) if a.len() == 1));
    }
}
