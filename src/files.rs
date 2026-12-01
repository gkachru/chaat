//! The Files section's pure logic: what kind a file is, and which shared
//! files show for a search, a type chip, a scope and a sort. No interface or
//! app state here; `ui::files` draws the result.

use std::cmp::Ordering;

use crate::model::{ConversationId, SharedFile};

/// A file's type, from its extension only (nothing is fetched).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Document,
    Pdf,
    Spreadsheet,
    Presentation,
    Image,
    Media,
    Archive,
    Other,
}

impl Kind {
    /// Every kind, in chip order.
    pub const ALL: [Kind; 8] = [
        Kind::Document,
        Kind::Pdf,
        Kind::Spreadsheet,
        Kind::Presentation,
        Kind::Image,
        Kind::Media,
        Kind::Archive,
        Kind::Other,
    ];

    /// The kind of a file name, by its last extension, case-insensitive.
    pub fn of(name: &str) -> Kind {
        match Look::of(name) {
            Look::Document => Kind::Document,
            Look::Pdf => Kind::Pdf,
            Look::Spreadsheet => Kind::Spreadsheet,
            Look::Presentation => Kind::Presentation,
            Look::Image => Kind::Image,
            Look::Video | Look::Audio => Kind::Media,
            Look::Archive => Kind::Archive,
            Look::Code | Look::Other => Kind::Other,
        }
    }

    /// The name shown on a file's card.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Document => "Document",
            Kind::Pdf => "PDF",
            Kind::Spreadsheet => "Spreadsheet",
            Kind::Presentation => "Presentation",
            Kind::Image => "Image",
            Kind::Media => "Video or audio",
            Kind::Archive => "Archive",
            Kind::Other => "File",
        }
    }

    /// The short name on the type chips.
    pub fn chip(self) -> &'static str {
        match self {
            Kind::Document => "Docs",
            Kind::Pdf => "PDF",
            Kind::Spreadsheet => "Sheets",
            Kind::Presentation => "Slides",
            Kind::Image => "Images",
            Kind::Media => "Media",
            Kind::Archive => "Archives",
            Kind::Other => "Other",
        }
    }
}

/// The text after the last dot, when there is a name before it and something
/// after it ("README", ".bashrc" and "a." have none).
/// How a file looks wherever it is drawn (message chips, the composer, the
/// Files section): a finer split than [`Kind`], which drives the filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Document,
    Pdf,
    Spreadsheet,
    Presentation,
    Image,
    Video,
    Audio,
    Archive,
    Code,
    Other,
}

impl Look {
    /// The look of a file name, by its last extension, case-insensitive.
    pub fn of(name: &str) -> Look {
        let Some(ext) = raw_extension(name) else {
            return Look::Other;
        };
        match ext.to_ascii_lowercase().as_str() {
            "doc" | "docx" | "docm" | "dot" | "dotx" | "odt" | "rtf" | "txt" | "md" | "pages" => {
                Look::Document
            }
            "pdf" => Look::Pdf,
            "xls" | "xlsx" | "xlsm" | "xlsb" | "csv" | "tsv" | "ods" | "numbers" => {
                Look::Spreadsheet
            }
            "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "key" => Look::Presentation,
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "heic" | "svg" | "tif" | "tiff" => {
                Look::Image
            }
            "mp4" | "mov" | "avi" | "mkv" | "webm" | "m4v" | "wmv" => Look::Video,
            "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "opus" | "wma" => Look::Audio,
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" => Look::Archive,
            "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "json" | "html" | "htm" | "css" | "xml"
            | "yml" | "yaml" | "toml" | "sh" | "ps1" | "bat" | "java" | "kt" | "swift" | "c"
            | "h" | "cpp" | "hpp" | "cs" | "go" | "rb" | "php" | "sql" | "log" => Look::Code,
            _ => Look::Other,
        }
    }
}

impl Look {
    /// The type's name for people.
    pub fn label(self) -> &'static str {
        match self {
            Look::Document => "Document",
            Look::Pdf => "PDF",
            Look::Spreadsheet => "Spreadsheet",
            Look::Presentation => "Presentation",
            Look::Image => "Image",
            Look::Video => "Video",
            Look::Audio => "Audio",
            Look::Archive => "Archive",
            Look::Code => "Code",
            Look::Other => "File",
        }
    }
}

/// The line under a file's name: `Spreadsheet · XLSX`, `PDF`, `File`.
pub fn type_line(name: &str) -> String {
    let label = Look::of(name).label();
    match extension(name) {
        Some(ext) if ext != label => format!("{label} · {ext}"),
        _ => label.to_owned(),
    }
}

fn raw_extension(name: &str) -> Option<&str> {
    let name = name.trim();
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    (dot > 0 && !ext.is_empty()).then_some(ext)
}

/// The extension in capitals for a badge, cut to 5 characters.
pub fn extension(name: &str) -> Option<String> {
    raw_extension(name).map(|ext| ext.chars().take(5).collect::<String>().to_uppercase())
}

/// Which conversations the list covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Everywhere,
    Chats,
    Channels,
}

impl Scope {
    fn allows(self, conversation: &ConversationId) -> bool {
        match self {
            Scope::Everywhere => true,
            Scope::Chats => matches!(conversation, ConversationId::Chat(_)),
            Scope::Channels => matches!(conversation, ConversationId::Channel { .. }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
    Kind,
    SharedBy,
}

impl Sort {
    pub const ALL: [Sort; 5] = [
        Sort::Newest,
        Sort::Oldest,
        Sort::Name,
        Sort::Kind,
        Sort::SharedBy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Newest => "Newest first",
            Sort::Oldest => "Oldest first",
            Sort::Name => "Name",
            Sort::Kind => "Type",
            Sort::SharedBy => "Shared by",
        }
    }
}

/// What the sidebar's controls ask for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub query: String,
    pub kind: Option<Kind>,
    pub scope: Scope,
    pub sort: Sort,
}

/// One file in the list: the account it came from and where it was shared
/// (a chat's or channel's name, already resolved by the caller).
#[derive(Clone, Debug)]
pub struct Row<'a> {
    pub account: usize,
    pub file: &'a SharedFile,
    pub place: String,
}

/// The rows that match `filter`, in its sort order. The order is total, so
/// the same input always gives the same list.
pub fn visible<'a>(rows: Vec<Row<'a>>, filter: &Filter) -> Vec<Row<'a>> {
    let query = filter.query.trim().to_lowercase();
    let mut rows: Vec<Row<'a>> = rows
        .into_iter()
        .filter(|row| filter.scope.allows(&row.file.conversation))
        .filter(|row| {
            filter
                .kind
                .is_none_or(|kind| Kind::of(&row.file.name) == kind)
        })
        .filter(|row| {
            query.is_empty()
                || row.file.name.to_lowercase().contains(&query)
                || row.file.author.to_lowercase().contains(&query)
                || row.place.to_lowercase().contains(&query)
        })
        .collect();
    rows.sort_by(|a, b| compare(a, b, filter.sort));
    rows
}

fn newest_first(a: &Row, b: &Row) -> Ordering {
    b.file.created.cmp(&a.file.created)
}

fn compare(a: &Row, b: &Row, sort: Sort) -> Ordering {
    let primary = match sort {
        Sort::Newest => Ordering::Equal,
        Sort::Oldest => a.file.created.cmp(&b.file.created),
        Sort::Name => a.file.name.to_lowercase().cmp(&b.file.name.to_lowercase()),
        Sort::Kind => Kind::of(&a.file.name).cmp(&Kind::of(&b.file.name)),
        Sort::SharedBy => a
            .file
            .author
            .to_lowercase()
            .cmp(&b.file.author.to_lowercase()),
    };
    primary
        .then_with(|| newest_first(a, b))
        .then_with(|| a.account.cmp(&b.account))
        .then_with(|| a.file.message_id.cmp(&b.file.message_id))
        .then_with(|| a.file.name.cmp(&b.file.name))
        .then_with(|| a.file.url.cmp(&b.file.url))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, author: &str, created: i64, conversation: ConversationId) -> SharedFile {
        SharedFile {
            message_id: format!("m{created}"),
            conversation,
            author: author.into(),
            author_id: None,
            created,
            name: name.into(),
            url: format!("https://c/{name}"),
        }
    }

    fn chat() -> ConversationId {
        ConversationId::Chat("c".into())
    }

    fn channel() -> ConversationId {
        ConversationId::Channel {
            team: "t".into(),
            channel: "c".into(),
        }
    }

    fn rows(files: &[SharedFile]) -> Vec<Row<'_>> {
        files
            .iter()
            .map(|file| Row {
                account: 0,
                file,
                place: "Launch crew".into(),
            })
            .collect()
    }

    fn names<'a>(rows: &'a [Row<'_>]) -> Vec<&'a str> {
        rows.iter().map(|r| r.file.name.as_str()).collect()
    }

    #[test]
    fn kinds_follow_the_extension() {
        assert_eq!(Kind::of("Q4 Budget.XLSX"), Kind::Spreadsheet);
        assert_eq!(Kind::of("a.tar.gz"), Kind::Archive);
        assert_eq!(Kind::of("pic.png"), Kind::Image);
        assert_eq!(Kind::of("notes"), Kind::Other);
        assert_eq!(Kind::of(".bashrc"), Kind::Other);
        assert_eq!(Kind::of("a."), Kind::Other);
        assert_eq!(Kind::of("x.unknown"), Kind::Other);
        for (name, kind) in [
            ("a.docx", Kind::Document),
            ("a.md", Kind::Document),
            ("a.pdf", Kind::Pdf),
            ("a.csv", Kind::Spreadsheet),
            ("a.key", Kind::Presentation),
            ("a.svg", Kind::Image),
            ("a.m4a", Kind::Media),
            ("a.7z", Kind::Archive),
        ] {
            assert_eq!(Kind::of(name), kind, "{name}");
        }
    }

    #[test]
    fn looks_split_media_and_code_but_kinds_do_not() {
        for (name, look, kind) in [
            ("Clip.MP4", Look::Video, Kind::Media),
            ("memo.flac", Look::Audio, Kind::Media),
            ("main.rs", Look::Code, Kind::Other),
            ("Deck.pptx", Look::Presentation, Kind::Presentation),
            ("Plan.docx", Look::Document, Kind::Document),
            ("report.pdf", Look::Pdf, Kind::Pdf),
            ("data.tsv", Look::Spreadsheet, Kind::Spreadsheet),
            ("a.tar.xz", Look::Archive, Kind::Archive),
            ("README", Look::Other, Kind::Other),
        ] {
            assert_eq!(Look::of(name), look, "{name}");
            assert_eq!(Kind::of(name), kind, "{name}");
        }
    }

    #[test]
    fn type_lines_name_the_type_and_extension_once() {
        assert_eq!(type_line("Q4 Budget.xlsx"), "Spreadsheet · XLSX");
        assert_eq!(type_line("report.pdf"), "PDF");
        assert_eq!(type_line("clip.mov"), "Video · MOV");
        assert_eq!(type_line("README"), "File");
        assert_eq!(type_line("data.bin"), "File · BIN");
    }

    #[test]
    fn extensions_are_capitals_of_at_most_five_characters() {
        assert_eq!(extension("Roadmap.pptx").as_deref(), Some("PPTX"));
        assert_eq!(extension("a.tar.gz").as_deref(), Some("GZ"));
        assert_eq!(extension("a.verylong").as_deref(), Some("VERYL"));
        assert_eq!(extension("README"), None);
        assert_eq!(extension("a."), None);
    }

    #[test]
    fn surrounding_spaces_do_not_hide_the_extension() {
        assert_eq!(Kind::of("report.pdf "), Kind::Pdf);
        assert_eq!(Kind::of(" a.xlsx"), Kind::Spreadsheet);
        assert_eq!(extension("report.pdf ").as_deref(), Some("PDF"));
        assert_eq!(extension("a. "), None);
    }

    #[test]
    fn chips_and_labels_cover_every_kind() {
        assert_eq!(Kind::ALL.len(), 8);
        assert_eq!(Kind::Media.label(), "Video or audio");
        assert_eq!(Kind::Other.label(), "File");
        assert_eq!(Kind::Spreadsheet.chip(), "Sheets");
        assert_eq!(Kind::Archive.chip(), "Archives");
    }

    #[test]
    fn default_filter_is_newest_everywhere() {
        let filter = Filter::default();
        assert_eq!(filter.sort, Sort::Newest);
        assert_eq!(filter.scope, Scope::Everywhere);
        assert!(filter.kind.is_none() && filter.query.is_empty());
    }

    #[test]
    fn scope_follows_the_conversation_variant() {
        let files = [
            file("a.pdf", "Ada", 1, chat()),
            file("b.pdf", "Ada", 2, channel()),
        ];
        let chats = Filter {
            scope: Scope::Chats,
            ..Default::default()
        };
        let channels = Filter {
            scope: Scope::Channels,
            ..Default::default()
        };
        assert_eq!(names(&visible(rows(&files), &chats)), ["a.pdf"]);
        assert_eq!(names(&visible(rows(&files), &channels)), ["b.pdf"]);
        assert_eq!(visible(rows(&files), &Filter::default()).len(), 2);
    }

    #[test]
    fn kind_filter_keeps_one_kind() {
        let files = [
            file("a.pdf", "Ada", 1, chat()),
            file("b.xlsx", "Ada", 2, chat()),
        ];
        let filter = Filter {
            kind: Some(Kind::Spreadsheet),
            ..Default::default()
        };
        assert_eq!(names(&visible(rows(&files), &filter)), ["b.xlsx"]);
    }

    #[test]
    fn query_is_trimmed_and_matches_name_author_or_place() {
        let files = [
            file("Budget.xlsx", "Ada", 1, chat()),
            file("plan.pdf", "Grace Hopper", 2, chat()),
        ];
        let by = |q: &str| {
            let filter = Filter {
                query: q.into(),
                ..Default::default()
            };
            visible(rows(&files), &filter).len()
        };
        assert_eq!(by(" budget "), 1);
        assert_eq!(by("HOPPER"), 1);
        assert_eq!(by("launch"), 2);
        assert_eq!(by("   "), 2);
        assert_eq!(by("nothing"), 0);
    }

    #[test]
    fn sorts_are_stable_and_total() {
        let files = [
            file("b.pdf", "ada", 1, chat()),
            file("A.xlsx", "Ada", 3, chat()),
            file("a.docx", "Grace", 2, chat()),
            file("c.pdf", "grace", 4, chat()),
        ];
        let sorted = |sort| {
            let filter = Filter {
                sort,
                ..Default::default()
            };
            names(&visible(rows(&files), &filter))
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(sorted(Sort::Newest), ["c.pdf", "A.xlsx", "a.docx", "b.pdf"]);
        assert_eq!(sorted(Sort::Oldest), ["b.pdf", "a.docx", "A.xlsx", "c.pdf"]);
        // Case-insensitive: "A.xlsx" sorts among the lowercase names.
        assert_eq!(sorted(Sort::Name), ["a.docx", "A.xlsx", "b.pdf", "c.pdf"]);
        // Document, PDF (newest first), Spreadsheet.
        assert_eq!(sorted(Sort::Kind), ["a.docx", "c.pdf", "b.pdf", "A.xlsx"]);
        // "ada" and "Ada" are one author, newest first.
        assert_eq!(
            sorted(Sort::SharedBy),
            ["A.xlsx", "b.pdf", "c.pdf", "a.docx"]
        );
    }
}
