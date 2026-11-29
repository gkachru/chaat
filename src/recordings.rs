//! The Recordings section's pure logic: which meeting recordings show for a
//! search and a sort. No interface or app state here; `ui::recordings` draws
//! the result.

use std::cmp::Ordering;

use crate::model::{ConversationId, Millis, Recording};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
    Meeting,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Newest, Sort::Oldest, Sort::Name, Sort::Meeting];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Newest => "Newest first",
            Sort::Oldest => "Oldest first",
            Sort::Name => "Name",
            Sort::Meeting => "Meeting chat",
        }
    }
}

/// What the sidebar's controls ask for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub query: String,
    pub sort: Sort,
}

/// One recording in the list: the account it came from, the message's time
/// and chat, and the chat's title when that chat is in the cache.
#[derive(Clone, Debug)]
pub struct Row<'a> {
    pub account: usize,
    pub recording: &'a Recording,
    pub created: Millis,
    pub chat: Option<&'a ConversationId>,
    pub chat_title: Option<String>,
}

/// The rows that match `filter`, in its sort order. The search matches the
/// recording's name and its meeting chat's title. The order is total, so the
/// same input always gives the same list.
pub fn visible<'a>(rows: Vec<Row<'a>>, filter: &Filter) -> Vec<Row<'a>> {
    let query = filter.query.trim().to_lowercase();
    let mut rows: Vec<Row<'a>> = rows
        .into_iter()
        .filter(|row| {
            query.is_empty()
                || row.recording.name.to_lowercase().contains(&query)
                || row
                    .chat_title
                    .as_ref()
                    .is_some_and(|t| t.to_lowercase().contains(&query))
        })
        .collect();
    rows.sort_by(|a, b| compare(a, b, filter.sort));
    rows
}

fn compare(a: &Row, b: &Row, sort: Sort) -> Ordering {
    let primary = match sort {
        Sort::Newest => Ordering::Equal,
        Sort::Oldest => a.created.cmp(&b.created),
        Sort::Name => a
            .recording
            .name
            .to_lowercase()
            .cmp(&b.recording.name.to_lowercase()),
        // Recordings of chats not in the cache (no title) go last.
        Sort::Meeting => match (&a.chat_title, &b.chat_title) {
            (Some(x), Some(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
    };
    primary
        .then_with(|| b.created.cmp(&a.created))
        .then_with(|| a.account.cmp(&b.account))
        .then_with(|| a.recording.url.cmp(&b.recording.url))
        .then_with(|| a.recording.name.cmp(&b.recording.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(name: &str) -> Recording {
        Recording {
            url: format!("https://c/{name}"),
            name: name.into(),
            duration: None,
        }
    }

    fn row<'a>(recording: &'a Recording, created: Millis, title: Option<&str>) -> Row<'a> {
        Row {
            account: 0,
            recording,
            created,
            chat: None,
            chat_title: title.map(Into::into),
        }
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| r.recording.name.clone()).collect()
    }

    #[test]
    fn search_matches_name_or_meeting_chat_case_insensitively() {
        let (a, b, c) = (
            recording("Standup"),
            recording("Design review"),
            recording("Retro"),
        );
        let rows = || {
            vec![
                row(&a, 1, Some("Team sync")),
                row(&b, 2, None),
                row(&c, 3, Some("Sprint DESIGN")),
            ]
        };
        let mut filter = Filter {
            query: "  design ".into(),
            ..Default::default()
        };
        assert_eq!(names(&visible(rows(), &filter)), ["Retro", "Design review"]);
        filter.query = "sync".into();
        assert_eq!(names(&visible(rows(), &filter)), ["Standup"]);
        filter.query = "nothing".into();
        assert!(visible(rows(), &filter).is_empty());
    }

    #[test]
    fn sorts_by_time_name_and_meeting_chat() {
        let (a, b, c) = (recording("beta"), recording("Alpha"), recording("gamma"));
        let rows = || {
            vec![
                row(&a, 1, Some("zeta")),
                row(&b, 3, None),
                row(&c, 2, Some("Eta")),
            ]
        };
        let sorted = |sort| {
            names(&visible(
                rows(),
                &Filter {
                    sort,
                    ..Default::default()
                },
            ))
        };
        assert_eq!(sorted(Sort::Newest), ["Alpha", "gamma", "beta"]);
        assert_eq!(sorted(Sort::Oldest), ["beta", "gamma", "Alpha"]);
        assert_eq!(sorted(Sort::Name), ["Alpha", "beta", "gamma"]);
        assert_eq!(sorted(Sort::Meeting), ["gamma", "beta", "Alpha"]);
    }

    #[test]
    fn ties_break_by_account_so_the_order_is_stable() {
        let a = recording("same");
        let mut first = row(&a, 5, None);
        first.account = 1;
        let second = row(&a, 5, None);
        let out = visible(vec![first, second], &Filter::default());
        assert_eq!(out[0].account, 0);
        assert_eq!(out[1].account, 1);
    }
}
