//! Files: what people shared in the chats and channels Chaat has loaded,
//! newest first. A row selects a file and the main pane shows its card. The
//! list is a local cache query (`AccountCommand::Files`); nothing here
//! fetches a file. In Unified Chats it merges every account.

use egui::{Align, Layout, Sense, vec2};

use super::widgets;
use crate::app::App;
use crate::files::{self, Kind, Row, Scope};
use crate::model::{Action, ConversationId, SharedFile};
use crate::theme::{self, Icon};

/// The tile in a list row, and the one on the card.
const ROW_TILE: f32 = 40.0;
const CARD_TILE: f32 = 64.0;
/// The widest the card's column gets.
const CARD_WIDTH: f32 = 440.0;

/// The Files view's own state: what the sidebar asks for and the file shown.
#[derive(Clone, Debug, Default)]
pub struct FilesView {
    pub filter: files::Filter,
    /// The file shown: its account's index, message id and link. A stale or
    /// missing one falls back to the first visible row.
    pub selected: Option<(usize, String, String)>,
}

/// A visible file with what drawing needs, owned so the view can change
/// `App.files_view` while it draws.
#[derive(Clone, Debug)]
struct Item {
    account: usize,
    file: SharedFile,
    place: String,
}

impl Item {
    fn key(&self) -> (usize, &str, &str) {
        (self.account, &self.file.message_id, &self.file.url)
    }
}

/// Every account's files in Unified Chats, else the active account's.
fn all_rows(app: &App) -> Vec<Row<'_>> {
    let accounts: Vec<usize> = if app.unified_view() {
        (0..app.accounts.len()).collect()
    } else {
        vec![app.active]
    };
    accounts
        .into_iter()
        .flat_map(|index| {
            let account = &app.accounts[index];
            account.files.iter().map(move |file| Row {
                account: index,
                file,
                place: place(account, &file.conversation),
            })
        })
        .collect()
}

/// Where a file was shared: the chat's title, or "Team › Channel".
fn place(account: &crate::app::Account, conversation: &ConversationId) -> String {
    account.title_of(conversation)
}

/// The files the sidebar's filter lets through, in its order.
fn items(app: &App) -> Vec<Item> {
    files::visible(all_rows(app), &app.files_view.filter)
        .into_iter()
        .map(|row| Item {
            account: row.account,
            file: row.file.clone(),
            place: row.place,
        })
        .collect()
}

/// The index of the file to show: the one `selected` names, else the first.
fn selected_index(items: &[Item], selected: Option<&(usize, String, String)>) -> Option<usize> {
    selected
        .and_then(|(account, message, url)| {
            items
                .iter()
                .position(|i| i.key() == (*account, message.as_str(), url.as_str()))
        })
        .or(if items.is_empty() { None } else { Some(0) })
}

fn tile_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Image => Icon::Image,
        Kind::Media => Icon::Video,
        _ => Icon::File,
    }
}

/// The kinds with a chip of their own, before More.
const CHIP_KINDS: [Kind; 5] = [
    Kind::Document,
    Kind::Pdf,
    Kind::Spreadsheet,
    Kind::Presentation,
    Kind::Image,
];

/// Hover text of a type chip.
fn chip_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Document => "Show documents only",
        Kind::Pdf => "Show PDFs only",
        Kind::Spreadsheet => "Show spreadsheets only",
        Kind::Presentation => "Show presentations only",
        Kind::Image => "Show images only",
        Kind::Media => "Show video and audio only",
        Kind::Archive => "Show archives only",
        Kind::Other => "Show other files only",
    }
}

/// What "Go to message" does: switch account when needed, open the
/// conversation (which also leaves Files for Chats or Teams, even when that
/// conversation is already the open one), then jump to the message.
fn go_to_actions(
    active: usize,
    account: usize,
    conversation: ConversationId,
    message: String,
) -> Vec<Action> {
    let mut actions = Vec::new();
    if account != active {
        actions.push(Action::SwitchAccount(account));
    }
    actions.push(Action::OpenConversation(conversation.clone()));
    actions.push(Action::OpenMessage {
        conversation,
        message,
    });
    actions
}

/// The search field and the type chips.
fn filter_controls(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let filter = &mut app.files_view.filter;
    let field = widgets::text_field(&mut filter.query, "Search files", theme::regular(13.0));
    let response = ui.add(field);
    if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        filter.query.clear();
    }
    ui.add_space(8.0);
    // Wrapped, so the chips never widen the sidebar past its set width.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if widgets::chip(ui, &palette, "All", filter.kind.is_none())
            .on_hover_text("Show every kind of file")
            .clicked()
        {
            filter.kind = None;
        }
        for kind in CHIP_KINDS {
            let on = filter.kind == Some(kind);
            if widgets::chip(ui, &palette, kind.chip(), on)
                .on_hover_text(chip_hint(kind))
                .clicked()
            {
                filter.kind = if on { None } else { Some(kind) };
            }
        }
        let more_kind = filter.kind.is_some_and(|k| !CHIP_KINDS.contains(&k));
        let on = more_kind || filter.scope != Scope::Everywhere;
        let more = widgets::chip(ui, &palette, "More", on).on_hover_text("More filters");
        egui::Popup::menu(&more)
            .id(egui::Id::new("files-more-menu"))
            .show(|ui| {
                ui.set_min_width(200.0);
                for kind in [Kind::Media, Kind::Archive, Kind::Other] {
                    let active = filter.kind == Some(kind);
                    let icon = if active { Icon::Check } else { tile_icon(kind) };
                    if widgets::menu_item(ui, &palette, icon, kind.chip()) {
                        filter.kind = if active { None } else { Some(kind) };
                    }
                }
                ui.separator();
                for (scope, label, idle) in [
                    (Scope::Everywhere, "Everywhere", Icon::Folder),
                    (Scope::Chats, "Chats only", Icon::Chat),
                    (Scope::Channels, "Channels only", Icon::Teams),
                ] {
                    let icon = if filter.scope == scope {
                        Icon::Check
                    } else {
                        idle
                    };
                    if widgets::menu_item(ui, &palette, icon, label) {
                        filter.scope = scope;
                    }
                }
            });
    });
    ui.add_space(8.0);
}

/// The sort menu on the left and the count on the right.
fn sort_row(app: &mut App, ui: &mut egui::Ui, count: usize) {
    let palette = app.palette;
    let sort = &mut app.files_view.filter.sort;
    ui.horizontal(|ui| {
        let button = widgets::pill(ui, &palette, Icon::ChevronDown, sort.label(), false)
            .on_hover_text("Sort files");
        egui::Popup::menu(&button)
            .id(egui::Id::new("files-sort-menu"))
            .show(|ui| {
                ui.set_min_width(180.0);
                for option in files::Sort::ALL {
                    let icon = if *sort == option {
                        Icon::Check
                    } else {
                        Icon::List
                    };
                    if widgets::menu_item(ui, &palette, icon, option.label()) {
                        *sort = option;
                    }
                }
            });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = if count == 1 {
                "1 file".to_owned()
            } else {
                format!("{count} files")
            };
            ui.label(
                egui::RichText::new(text)
                    .font(theme::regular(13.0))
                    .color(palette.dim),
            );
        });
    });
    ui.add_space(6.0);
}

/// The sidebar: filters, then the list.
pub fn list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| filter_controls(app, ui));
    let total = all_rows(app).len();
    let items = items(app);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| sort_row(app, ui, items.len()));
    let Some(active) = selected_index(&items, app.files_view.selected.as_ref()) else {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 0))
            .show(ui, |ui| {
                if total == 0 {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "No files yet. Files appear here after you open a chat or channel where someone shared one.",
                            )
                            .color(palette.dim),
                        )
                        .wrap(),
                    );
                } else {
                    ui.label(egui::RichText::new("No files match.").color(palette.dim));
                    ui.add_space(8.0);
                    if widgets::chip(ui, &palette, "Clear filters", false)
                        .on_hover_text("Clear the search, type and place filters")
                        .clicked()
                    {
                        let filter = &mut app.files_view.filter;
                        *filter = files::Filter {
                            sort: filter.sort,
                            ..Default::default()
                        };
                    }
                }
            });
        return;
    };
    // A missing or stale selection becomes the first row.
    let key = items[active].key();
    let current = app
        .files_view
        .selected
        .as_ref()
        .map(|(a, m, u)| (*a, m.as_str(), u.as_str()));
    if current != Some(key) {
        app.files_view.selected = Some((key.0, key.1.to_owned(), key.2.to_owned()));
    }
    let unified = app.unified_view();
    let looks: Vec<crate::account_look::Look> = if unified {
        (0..app.accounts.len())
            .map(|i| app.account_look(i))
            .collect()
    } else {
        Vec::new()
    };
    let now = crate::time::now();
    let mut select = None;
    egui::ScrollArea::vertical()
        .id_salt("files-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, item) in items.iter().enumerate() {
                let selected = index == active;
                let (row, inner) = widgets::list_row(ui, &palette, 56.0, selected, Sense::click());
                // Text is painted, not laid out as labels: a label would sit
                // over the row and take its hover and click.
                let tile = egui::Rect::from_min_size(
                    egui::pos2(inner.left() + 8.0, inner.center().y - ROW_TILE / 2.0),
                    egui::Vec2::splat(ROW_TILE),
                );
                let left = tile.right() + 10.0;
                let text_width = (inner.right() - 8.0 - left).max(40.0);
                let detail = format!(
                    "{} · {} · {}",
                    item.file.author,
                    item.place,
                    crate::time::at_label(item.file.created, now)
                );
                let title = widgets::elided(
                    ui,
                    &item.file.name,
                    theme::semibold(14.0),
                    palette.text,
                    text_width,
                );
                let (_, dim) = palette.row_text(selected);
                let meta = widgets::elided(ui, &detail, theme::regular(12.0), dim, text_width);
                if ui.is_rect_visible(row.rect) {
                    widgets::glass_tile(ui.painter(), &palette, tile, row.hovered());
                    tile_icon(Kind::of(&item.file.name))
                        .image(palette.accent, 20.0)
                        .paint_at(
                            ui,
                            egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(20.0)),
                        );
                    if let Some(look) = looks.get(item.account) {
                        let size = 14.0;
                        let mark = egui::Rect::from_min_size(
                            tile.right_bottom() - vec2(size - 2.0, size - 2.0),
                            egui::Vec2::splat(size),
                        );
                        widgets::paint_account_mark(ui, look, mark);
                    }
                    let block = title.size().y + meta.size().y;
                    let top = inner.center().y - block / 2.0;
                    let meta_top = top + title.size().y;
                    ui.painter()
                        .galley(egui::pos2(left, top), title, palette.text);
                    ui.painter().galley(egui::pos2(left, meta_top), meta, dim);
                }
                let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
                if row.clicked() {
                    select = Some((
                        item.account,
                        item.file.message_id.clone(),
                        item.file.url.clone(),
                    ));
                }
            }
        });
    if select.is_some() {
        app.files_view.selected = select;
    }
}

/// The main pane: the selected file as a card, or what the section is.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let header = egui::Rect::from_min_size(
        ui.max_rect().min,
        vec2(ui.max_rect().width(), theme::HEADER_HEIGHT),
    );
    widgets::window_drag(ui, header, "files-drag");
    let items = items(app);
    let Some(index) = selected_index(&items, app.files_view.selected.as_ref()) else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Folder,
            "Shared files",
            "Files shared in your chats and channels appear here after you open them. Chaat lists only what it has loaded.",
        );
        return;
    };
    let item = &items[index];
    let kind = Kind::of(&item.file.name);
    let now = crate::time::now();
    let pane = ui.max_rect();
    let width = (pane.width() - 48.0).clamp(120.0, CARD_WIDTH);
    let top = pane.top() + theme::HEADER_HEIGHT + 32.0;
    let column = egui::Rect::from_min_size(
        egui::pos2((pane.center().x - width / 2.0).max(pane.left()), top),
        vec2(width, (pane.bottom() - top).max(0.0)),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(column)
            .layout(Layout::top_down(Align::Min)),
    );
    let ui = &mut child;
    ui.set_width(width);

    let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(CARD_TILE), Sense::hover());
    widgets::glass_tile(ui.painter(), &palette, tile, false);
    tile_icon(kind).image(palette.accent, 28.0).paint_at(
        ui,
        egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(28.0)),
    );
    if let Some(ext) = files::extension(&item.file.name) {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(ext)
                .font(theme::regular(12.0))
                .color(palette.dim),
        );
    }
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(&item.file.name)
            .font(theme::semibold(20.0))
            .color(palette.text),
    );
    ui.add_space(4.0);
    let meta = |text: String, size: f32| {
        egui::RichText::new(text)
            .font(theme::regular(size))
            .color(palette.dim)
    };
    ui.label(meta(kind.label().to_owned(), 13.0));
    ui.label(meta(
        format!(
            "Shared by {} · {}",
            item.file.author,
            crate::time::at_label(item.file.created, now)
        ),
        13.0,
    ));
    ui.label(meta(format!("in {}", item.place), 13.0));
    if app.unified_view() {
        let name = app.account_look(item.account).name;
        ui.label(meta(format!("Account: {name}"), 12.0));
    }
    ui.add_space(16.0);

    let mut actions = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let url = &item.file.url;
        // Only SharePoint links open. Anything else offers Copy link alone.
        if crate::graph::convert::recording_url_allowed(url) {
            let open = widgets::pill(ui, &palette, Icon::ExternalLink, "Open file", true)
                .on_hover_text("Open the file in your browser");
            widgets::on_click(&open, &mut actions, Action::OpenUrl(url.clone()));
        }
        let copy = widgets::pill(ui, &palette, Icon::Copy, "Copy link", false)
            .on_hover_text("Copy the file's link");
        widgets::on_click(&copy, &mut actions, Action::CopyText(url.clone()));
        let goto = widgets::pill(ui, &palette, Icon::Chat, "Go to message", false)
            .on_hover_text("Show the message in its conversation");
        if goto.clicked() {
            actions.extend(go_to_actions(
                app.active,
                item.account,
                item.file.conversation.clone(),
                item.file.message_id.clone(),
            ));
        }
    });

    // Other files from the same conversation of the same account.
    let others: Vec<&Item> = items
        .iter()
        .enumerate()
        .filter(|(i, other)| {
            *i != index
                && other.account == item.account
                && other.file.conversation == item.file.conversation
        })
        .map(|(_, other)| other)
        .take(5)
        .collect();
    let mut select = None;
    if !others.is_empty() {
        ui.add_space(24.0);
        ui.label(meta("Also from this chat".to_owned(), 12.0));
        ui.add_space(4.0);
        for other in others {
            let (row, inner) = widgets::list_row(ui, &palette, 32.0, false, Sense::click());
            if ui.is_rect_visible(row.rect) {
                let icon = egui::Rect::from_center_size(
                    egui::pos2(inner.left() + 14.0, inner.center().y),
                    egui::Vec2::splat(14.0),
                );
                tile_icon(Kind::of(&other.file.name))
                    .image(palette.accent, 14.0)
                    .paint_at(ui, icon);
                let left = icon.right() + 8.0;
                let text = format!(
                    "{} · {}",
                    other.file.name,
                    crate::time::at_label(other.file.created, now)
                );
                let galley = widgets::elided(
                    ui,
                    &text,
                    theme::regular(13.0),
                    palette.text,
                    (inner.right() - 8.0 - left).max(20.0),
                );
                let y = inner.center().y - galley.size().y / 2.0;
                ui.painter()
                    .galley(egui::pos2(left, y), galley, palette.text);
            }
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            if row.clicked() {
                select = Some((
                    other.account,
                    other.file.message_id.clone(),
                    other.file.url.clone(),
                ));
            }
        }
    }
    if select.is_some() {
        app.files_view.selected = select;
    }
    app.actions.extend(actions);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(account: usize, message: &str, url: &str) -> Item {
        Item {
            account,
            file: SharedFile {
                message_id: message.into(),
                conversation: ConversationId::Chat("c".into()),
                author: "Ada".into(),
                author_id: None,
                created: 1,
                name: "a.pdf".into(),
                url: url.into(),
            },
            place: "Chat".into(),
        }
    }

    #[test]
    fn the_selection_falls_back_to_the_first_row() {
        let items = [
            item(0, "m1", "u1"),
            item(1, "m2", "u2"),
            item(0, "m3", "u3"),
        ];
        assert_eq!(selected_index(&items, None), Some(0));
        let gone = (0, "m9".to_owned(), "u9".to_owned());
        assert_eq!(selected_index(&items, Some(&gone)), Some(0));
        // The same message in another account is another file.
        let other = (1, "m1".to_owned(), "u1".to_owned());
        assert_eq!(selected_index(&items, Some(&other)), Some(0));
        let kept = (0, "m3".to_owned(), "u3".to_owned());
        assert_eq!(selected_index(&items, Some(&kept)), Some(2));
        assert_eq!(selected_index(&[], Some(&kept)), None);
    }

    #[test]
    fn go_to_message_switches_then_opens_the_conversation_then_jumps() {
        let c = ConversationId::Chat("c".into());
        let same = go_to_actions(1, 1, c.clone(), "m".into());
        assert!(matches!(same[0], Action::OpenConversation(_)));
        assert!(matches!(same[1], Action::OpenMessage { .. }));
        assert_eq!(same.len(), 2);
        let other = go_to_actions(0, 1, c, "m".into());
        assert!(matches!(other[0], Action::SwitchAccount(1)));
        assert!(matches!(other[1], Action::OpenConversation(_)));
        assert!(matches!(other[2], Action::OpenMessage { .. }));
    }

    #[test]
    fn chip_hints_read_as_plain_english() {
        assert_eq!(chip_hint(Kind::Pdf), "Show PDFs only");
        for kind in CHIP_KINDS {
            assert!(chip_hint(kind).starts_with("Show "));
        }
    }
}
