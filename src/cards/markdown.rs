//! The Markdown subset Microsoft documents for an Adaptive Card TextBlock in
//! Teams: bold `**x**`, italic `_x_`, bulleted lists (`- `), numbered lists
//! (`1. `) and links `[text](url)`. Headings (`# ` to `###### `) are not in
//! that subset, but bots send them and Teams draws them, so their line shows
//! bold without the marks. Tables, images, code, quotes and strikethrough
//! are not supported and stay literal, and so does any marker without its
//! partner. A link target has HTML entities (`&amp;`) and Markdown escapes
//! (`\_`) undone, as Teams does. Pure text in, lines out: no URL is ever
//! fetched here.

/// A run of text with one look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// Only `http`, `https` and `mailto` links are kept.
    pub link: Option<String>,
}

/// What starts a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    #[default]
    None,
    Bullet,
    /// A numbered item, with the number as written.
    Number(u32),
}

/// One line. A blank line (a paragraph break) has no spans and no list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub list: ListKind,
    pub spans: Vec<Span>,
}

impl Line {
    pub fn is_blank(&self) -> bool {
        self.list == ListKind::None && self.spans.is_empty()
    }
}

/// Reads `text` into lines. Every `\n`, `\r` and `\r\n` ends a line; leading
/// and trailing spaces are dropped; runs of blank lines become one, and none
/// is kept at the start or the end.
pub fn parse(text: &str) -> Vec<Line> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<Line> = Vec::new();
    for raw in normalized.split('\n') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            if lines.last().is_some_and(|l| !l.is_blank()) {
                lines.push(Line::default());
            }
            continue;
        }
        let (heading, trimmed) = heading(trimmed);
        let (list, rest) = list_marker(trimmed);
        let mut spans = Vec::new();
        inline(rest, heading, false, None, &mut spans);
        lines.push(Line { list, spans });
    }
    while lines.last().is_some_and(Line::is_blank) {
        lines.pop();
    }
    lines
}

/// The text without markers: links keep their text, lists keep `- ` and
/// `1. `, lines are joined by `\n`.
pub fn plain(text: &str) -> String {
    parse(text)
        .iter()
        .map(|line| {
            let prefix = match line.list {
                ListKind::None => String::new(),
                ListKind::Bullet => "- ".to_owned(),
                ListKind::Number(n) => format!("{n}. "),
            };
            let body: String = line.spans.iter().map(|s| s.text.as_str()).collect();
            prefix + &body
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `### Title`: whether the line is a heading, and its text without the
/// marks. `#hashtag` and a lone `#` are not headings.
fn heading(line: &str) -> (bool, &str) {
    let marks = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&marks)
        && let Some(rest) = line[marks..].strip_prefix(' ')
    {
        let rest = rest.trim();
        if !rest.is_empty() {
            return (true, rest);
        }
    }
    (false, line)
}

/// A link target as Teams reads it: `&amp;` and the other basic HTML
/// entities decoded, and `\` before punctuation dropped.
fn clean_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    let mut rest = url;
    while let Some(c) = rest.chars().next() {
        if c == '\\'
            && let Some(next) = rest[1..].chars().next()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            rest = &rest[1 + next.len_utf8()..];
            continue;
        }
        if c == '&' {
            let decoded = [
                ("&amp;", '&'),
                ("&lt;", '<'),
                ("&gt;", '>'),
                ("&quot;", '"'),
                ("&#39;", '\''),
            ]
            .into_iter()
            .find(|(entity, _)| rest.starts_with(entity));
            if let Some((entity, ch)) = decoded {
                out.push(ch);
                rest = &rest[entity.len()..];
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn list_marker(line: &str) -> (ListKind, &str) {
    if let Some(rest) = line.strip_prefix("- ") {
        let rest = rest.trim_start();
        if !rest.is_empty() {
            return (ListKind::Bullet, rest);
        }
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(rest) = line[digits..].strip_prefix(". ")
    {
        let rest = rest.trim_start();
        if !rest.is_empty()
            && let Ok(n) = line[..digits].parse()
        {
            return (ListKind::Number(n), rest);
        }
    }
    (ListKind::None, line)
}

fn push(out: &mut Vec<Span>, text: &str, bold: bool, italic: bool, link: Option<&str>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.bold == bold
        && last.italic == italic
        && last.link.as_deref() == link
    {
        last.text.push_str(text);
        return;
    }
    out.push(Span {
        text: text.to_owned(),
        bold,
        italic,
        link: link.map(str::to_owned),
    });
}

fn allowed_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("mailto:"));
    rest.is_some_and(|r| !r.is_empty()) && !url.chars().any(|c| c.is_whitespace())
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn inline(s: &str, bold: bool, italic: bool, link: Option<&str>, out: &mut Vec<Span>) {
    let mut literal = String::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let before = s[..i].chars().next_back();
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                let inner = &after[..end];
                if !inner.is_empty()
                    && !inner.starts_with(char::is_whitespace)
                    && !inner.ends_with(char::is_whitespace)
                {
                    push(out, &literal, bold, italic, link);
                    literal.clear();
                    inline(inner, true, italic, link, out);
                    i += 2 + end + 2;
                    continue;
                }
            }
            literal.push_str("**");
            i += 2;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        if c == '_' && !before.is_some_and(word_char) {
            let after = &rest[1..];
            if after.starts_with(|c: char| !c.is_whitespace() && c != '_')
                && let Some(end) = italic_end(after)
            {
                push(out, &literal, bold, italic, link);
                literal.clear();
                inline(&after[..end], bold, true, link, out);
                i += 1 + end + 1;
                continue;
            }
        }
        if c == '['
            && link.is_none()
            && before != Some('!')
            && let Some((len, text, url)) = link_at(rest)
        {
            let url = clean_url(url);
            if allowed_link(&url) {
                push(out, &literal, bold, italic, link);
                literal.clear();
                inline(text, bold, italic, Some(&url), out);
            } else {
                literal.push_str(&rest[..len]);
            }
            i += len;
            continue;
        }
        literal.push(c);
        i += c.len_utf8();
    }
    push(out, &literal, bold, italic, link);
}

/// The byte offset in `after` (the text after an opening `_`) of the closing
/// `_`: not after a space, and not inside a word.
fn italic_end(after: &str) -> Option<usize> {
    for (j, c) in after.char_indices() {
        if c != '_' || j == 0 {
            continue;
        }
        let prev = after[..j].chars().next_back()?;
        let next = after[j + 1..].chars().next();
        if !prev.is_whitespace() && !next.is_some_and(word_char) {
            return Some(j);
        }
    }
    None
}

/// `[text](url)` at the start of `s`: its byte length, text and url.
fn link_at(s: &str) -> Option<(usize, &str, &str)> {
    let close = s.find(']')?;
    let text = &s[1..close];
    let after = s[close + 1..].strip_prefix('(')?;
    let end = after.find(')')?;
    if text.is_empty() || text.contains('[') {
        return None;
    }
    Some((close + 2 + end + 1, text, after[..end].trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, bold: bool, italic: bool, link: Option<&str>) -> Span {
        Span {
            text: text.into(),
            bold,
            italic,
            link: link.map(Into::into),
        }
    }

    fn one(text: &str) -> Vec<Span> {
        let lines = parse(text);
        assert_eq!(lines.len(), 1, "{lines:?}");
        lines[0].spans.clone()
    }

    #[test]
    fn bold_italic_and_link() {
        assert_eq!(
            one("a **b** c"),
            [
                span("a ", false, false, None),
                span("b", true, false, None),
                span(" c", false, false, None)
            ]
        );
        assert_eq!(
            one("an _emphasis_ here"),
            [
                span("an ", false, false, None),
                span("emphasis", false, true, None),
                span(" here", false, false, None)
            ]
        );
        assert_eq!(
            one("see [docs](https://example.com/a?b=1) now"),
            [
                span("see ", false, false, None),
                span("docs", false, false, Some("https://example.com/a?b=1")),
                span(" now", false, false, None)
            ]
        );
        assert_eq!(
            one("[mail](mailto:a@b.test)"),
            [span("mail", false, false, Some("mailto:a@b.test"))]
        );
    }

    #[test]
    fn unmatched_markers_stay_literal() {
        for text in [
            "2 ** 3",
            "2 ** 3 ** 4",
            "**unclosed",
            "_unclosed",
            "snake_case_name",
            "a_b_c and d_e",
            "[text] (https://x.test)",
            "[no close](https://x.test",
            "[](https://x.test)",
            "__",
            "** **",
        ] {
            assert_eq!(one(text), [span(text, false, false, None)], "{text}");
        }
    }

    #[test]
    fn italic_needs_word_boundaries() {
        assert_eq!(
            one("_a_ and snake_case_name"),
            [
                span("a", false, true, None),
                span(" and snake_case_name", false, false, None)
            ]
        );
        assert_eq!(
            one("(_x_)"),
            [
                span("(", false, false, None),
                span("x", false, true, None),
                span(")", false, false, None)
            ]
        );
    }

    #[test]
    fn link_scheme_filter() {
        for text in [
            "[x](javascript:alert(1))",
            "[x](file:///c:/a)",
            "[x](ftp://h/a)",
            "[x](//h/a)",
            "[x](https://)",
            "[x](https://a b)",
        ] {
            let spans = one(text);
            assert!(spans.iter().all(|s| s.link.is_none()), "{text}: {spans:?}");
            assert_eq!(plain(text), text, "{text}");
        }
        assert_eq!(
            one("[x](HTTP://H.test)"),
            [span("x", false, false, Some("HTTP://H.test"))]
        );
    }

    #[test]
    fn nesting() {
        assert_eq!(
            one("**bold _and italic_ end**"),
            [
                span("bold ", true, false, None),
                span("and italic", true, true, None),
                span(" end", true, false, None)
            ]
        );
        assert_eq!(one("_**both**_"), [span("both", true, true, None)]);
        assert_eq!(
            one("**[site](https://x.test)**"),
            [span("site", true, false, Some("https://x.test"))]
        );
        assert_eq!(
            one("[**site**](https://x.test)"),
            [span("site", true, false, Some("https://x.test"))]
        );
    }

    #[test]
    fn lists() {
        let lines = parse("- one\n- two **b**\n1. first\n2. second\n10. tenth\nplain");
        let kinds: Vec<ListKind> = lines.iter().map(|l| l.list).collect();
        assert_eq!(
            kinds,
            [
                ListKind::Bullet,
                ListKind::Bullet,
                ListKind::Number(1),
                ListKind::Number(2),
                ListKind::Number(10),
                ListKind::None
            ]
        );
        assert_eq!(lines[0].spans, [span("one", false, false, None)]);
        assert_eq!(
            lines[1].spans,
            [
                span("two ", false, false, None),
                span("b", true, false, None)
            ]
        );
        // Not lists: no space, no text, a year, a dash in a word.
        for text in ["-no", "- ", "1.5 liters", "a - b", "1.x"] {
            assert_eq!(parse(text)[0].list, ListKind::None, "{text}");
        }
    }

    #[test]
    fn leading_spaces_and_line_breaks() {
        let lines = parse("  a\r\n   b\rc\nd");
        let texts: Vec<&str> = lines.iter().map(|l| l.spans[0].text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "c", "d"]);
        // A double break is one blank line; none at the ends.
        let lines = parse("\n\na\n\n\n\nb\n\n");
        assert_eq!(lines.len(), 3);
        assert!(lines[1].is_blank());
        assert_eq!(plain("a\n\nb"), "a\n\nb");
        assert_eq!(plain("a\nb"), "a\nb");
        assert!(parse("").is_empty());
        assert!(parse(" \n \n").is_empty());
    }

    #[test]
    fn the_real_alert_text() {
        let text = "[Kocharsoft Alertmanager](https://alertmanager.example.com)\n\n  **HostCpuHighIowait**\n\n  **Instance** = ai-srv1 \n**Severity** = Warning";
        let lines = parse(text);
        let shown: Vec<&Line> = lines.iter().filter(|l| !l.is_blank()).collect();
        assert_eq!(shown.len(), 4);
        assert_eq!(
            shown[0].spans,
            [span(
                "Kocharsoft Alertmanager",
                false,
                false,
                Some("https://alertmanager.example.com")
            )]
        );
        assert_eq!(
            shown[1].spans,
            [span("HostCpuHighIowait", true, false, None)]
        );
        assert_eq!(
            shown[2].spans,
            [
                span("Instance", true, false, None),
                span(" = ai-srv1", false, false, None)
            ]
        );
        assert_eq!(
            shown[3].spans,
            [
                span("Severity", true, false, None),
                span(" = Warning", false, false, None)
            ]
        );
        assert_eq!(
            plain(text),
            "Kocharsoft Alertmanager\n\nHostCpuHighIowait\n\nInstance = ai-srv1\nSeverity = Warning"
        );
    }

    #[test]
    fn plain_strips_markers_and_keeps_link_text() {
        assert_eq!(plain("**a** _b_ [c](https://x.test)"), "a b c");
        assert_eq!(plain("- **x**\n2. [y](https://x.test)"), "- x\n2. y");
        assert_eq!(plain("2 ** 3, snake_case"), "2 ** 3, snake_case");
        assert_eq!(plain("# a heading |a|b|"), "a heading |a|b|");
        assert_eq!(plain("#tag |a|b|"), "#tag |a|b|");
    }

    #[test]
    fn headings_are_bold_without_marks() {
        assert_eq!(one("### Important"), [span("Important", true, false, None)]);
        assert_eq!(
            one("# See [docs](https://x.test)"),
            [
                span("See ", true, false, None),
                span("docs", true, false, Some("https://x.test"))
            ]
        );
        assert_eq!(one("#"), [span("#", false, false, None)]);
        assert_eq!(plain("## Title\nbody"), "Title\nbody");
    }

    #[test]
    fn link_targets_decode_entities_and_escapes() {
        assert_eq!(
            one(r"[Error](https://x.sentry.io/i/1/?referrer=teams&amp;notification\_uuid=df7f)"),
            [span(
                "Error",
                false,
                false,
                Some("https://x.sentry.io/i/1/?referrer=teams&notification_uuid=df7f")
            )]
        );
        assert_eq!(clean_url(r"a\b&amp;c&lt;&unknown;"), r"a\b&c<&unknown;");
    }

    #[test]
    fn other_markdown_stays_literal() {
        for text in [
            "#hashtag",
            "####### seven",
            "`code`",
            "> quote",
            "~~gone~~",
            "![img](https://x.test/a.png)",
        ] {
            let spans = one(text);
            let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
            assert!(spans.iter().all(|s| !s.bold && !s.italic), "{text}");
            assert!(spans.iter().all(|s| s.link.is_none()), "{text}");
            assert_eq!(joined, text);
        }
    }
}
