//! Recordings: the meeting recordings Chaat has seen in meeting chats it
//! loaded, newest first unless sorted otherwise. A row selects a recording
//! and the main pane shows it as a card, with the buttons that open it, its
//! meeting chat or copy its link. The list is a local cache query, see
//! `AccountCommand::Recordings`. In Unified Chats it merges every account.

use egui::{Align, Layout, Sense, vec2};

use super::widgets;
use crate::app::App;
use crate::model::{Action, ConversationId, Millis};
use crate::recordings::{self, Row};
use crate::theme::{self, Icon};

/// The tile in a list row, and the one on the card.
const ROW_TILE: f32 = 40.0;
const CARD_TILE: f32 = 64.0;
/// The widest the card's column gets.
const CARD_WIDTH: f32 = 440.0;

/// The Recordings view's own state: what the sidebar asks for and the
/// recording shown.
#[derive(Clone, Debug, Default)]
pub struct RecordingsView {
    pub filter: recordings::Filter,
    /// The recording shown: its account's index and link. A stale or missing
    /// one falls back to the first visible row.
    pub selected: Option<(usize, String)>,
}

/// A visible recording with what drawing needs, owned so the view can change
/// `App.recordings_view` while it draws.
#[derive(Clone, Debug)]
struct Entry {
    account: usize,
    name: String,
    url: String,
    duration: Option<String>,
    created: Millis,
    chat: Option<ConversationId>,
    /// The meeting chat's title, when it is a chat in the cache.
    chat_title: Option<String>,
}

impl Entry {
    fn key(&self) -> (usize, &str) {
        (self.account, &self.url)
    }

    /// "Tuesday 24 November 00:43 · 1h 9m", as a call line says the time.
    fn when(&self, now: Millis) -> String {
        let mut text = crate::time::at_label(self.created, now);
        if let Some(duration) = &self.duration {
            text.push_str(" · ");
            text.push_str(duration);
        }
        text
    }
}

/// Every account's recordings in Unified Chats, else the active account's.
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
            account
                .recordings
                .iter()
                .filter(|message| !message.deleted)
                .filter_map(move |message| {
                    let recording = message.recording.as_ref()?;
                    let chat_title = match &message.conversation {
                        Some(ConversationId::Chat(id)) => {
                            account.chat(id).map(|c| c.title(account.me()))
                        }
                        _ => None,
                    };
                    Some(Row {
                        account: index,
                        recording,
                        created: message.created,
                        chat: message.conversation.as_ref(),
                        chat_title,
                    })
                })
        })
        .collect()
}

/// The recordings the search lets through, in the chosen order.
fn entries(app: &App) -> Vec<Entry> {
    recordings::visible(all_rows(app), &app.recordings_view.filter)
        .into_iter()
        .map(|row| Entry {
            account: row.account,
            name: row.recording.name.clone(),
            url: row.recording.url.clone(),
            duration: row.recording.duration.clone(),
            created: row.created,
            chat: row.chat.cloned(),
            chat_title: row.chat_title,
        })
        .collect()
}

/// The index of the recording to show: the one `selected` names, else the
/// first row.
fn selected_index(entries: &[Entry], selected: Option<&(usize, String)>) -> Option<usize> {
    selected
        .and_then(|(account, url)| {
            entries
                .iter()
                .position(|e| e.key() == (*account, url.as_str()))
        })
        .or(if entries.is_empty() { None } else { Some(0) })
}

/// What "Open meeting chat" does: switch account when needed, then open it.
fn open_chat_actions(active: usize, account: usize, chat: ConversationId) -> Vec<Action> {
    let mut actions = Vec::new();
    if account != active {
        actions.push(Action::SwitchAccount(account));
    }
    actions.push(Action::OpenConversation(chat));
    actions
}

/// The search field, then the sort menu with the count on the right.
fn controls(app: &mut App, ui: &mut egui::Ui, count: usize) {
    let palette = app.palette;
    let filter = &mut app.recordings_view.filter;
    let field = widgets::text_field(&mut filter.query, "Search recordings", theme::regular(13.0));
    let response = ui.add(field);
    if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        filter.query.clear();
    }
    ui.add_space(8.0);
    let sort = &mut filter.sort;
    ui.horizontal(|ui| {
        let button = widgets::pill(ui, &palette, Icon::ChevronDown, sort.label(), false)
            .on_hover_text("Sort recordings");
        egui::Popup::menu(&button)
            .id(egui::Id::new("recordings-sort-menu"))
            .show(|ui| {
                ui.set_min_width(180.0);
                for option in recordings::Sort::ALL {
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
                "1 recording".to_owned()
            } else {
                format!("{count} recordings")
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

/// The sidebar: search and sort, then the list.
pub fn list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let total = all_rows(app).len();
    let entries = entries(app);
    if total > 0 {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(12, 0))
            .show(ui, |ui| controls(app, ui, entries.len()));
    }
    let Some(active) = selected_index(&entries, app.recordings_view.selected.as_ref()) else {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 0))
            .show(ui, |ui| {
                if total == 0 {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "No recordings yet. Recordings appear here after you open a meeting chat that has one.",
                            )
                            .color(palette.dim),
                        )
                        .wrap(),
                    );
                } else {
                    ui.label(egui::RichText::new("No recordings match.").color(palette.dim));
                    ui.add_space(8.0);
                    if widgets::chip(ui, &palette, "Clear search", false)
                        .on_hover_text("Clear the search")
                        .clicked()
                    {
                        app.recordings_view.filter.query.clear();
                    }
                }
            });
        return;
    };
    // A missing or stale selection becomes the first row.
    let key = entries[active].key();
    let current = app
        .recordings_view
        .selected
        .as_ref()
        .map(|(a, u)| (*a, u.as_str()));
    if current != Some(key) {
        app.recordings_view.selected = Some((key.0, key.1.to_owned()));
    }
    let looks: Vec<crate::account_look::Look> = if app.unified_view() {
        (0..app.accounts.len())
            .map(|i| app.account_look(i))
            .collect()
    } else {
        Vec::new()
    };
    let now = crate::time::now();
    let mut select = None;
    egui::ScrollArea::vertical()
        .id_salt("recordings-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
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
                let mut detail = entry.chat_title.clone().unwrap_or_default();
                if !detail.is_empty() {
                    detail.push_str(" · ");
                }
                detail.push_str(&entry.when(now));
                let title = widgets::elided(
                    ui,
                    &entry.name,
                    theme::semibold(14.0),
                    palette.text,
                    text_width,
                );
                let (_, dim) = palette.row_text(selected);
                let meta = widgets::elided(ui, &detail, theme::regular(12.0), dim, text_width);
                if ui.is_rect_visible(row.rect) {
                    widgets::glass_tile(ui.painter(), &palette, tile, row.hovered());
                    Icon::Play.image(palette.accent, 20.0).paint_at(
                        ui,
                        egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(20.0)),
                    );
                    if let Some(look) = looks.get(entry.account) {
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
                    select = Some((entry.account, entry.url.clone()));
                }
            }
        });
    if select.is_some() {
        app.recordings_view.selected = select;
    }
}

/// The main pane: the selected recording as a card, or what the section is.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let header = egui::Rect::from_min_size(
        ui.max_rect().min,
        vec2(ui.max_rect().width(), theme::HEADER_HEIGHT),
    );
    widgets::window_drag(ui, header, "recordings-drag");
    let entries = entries(app);
    let Some(index) = selected_index(&entries, app.recordings_view.selected.as_ref()) else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Play,
            "Meeting recordings",
            "Recordings open in your browser, in Microsoft Teams' own player. Chaat lists only those from meeting chats it has loaded.",
        );
        return;
    };
    let entry = &entries[index];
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
    Icon::Play.image(palette.accent, 28.0).paint_at(
        ui,
        egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(28.0)),
    );
    ui.add_space(14.0);
    ui.label(
        egui::RichText::new(&entry.name)
            .font(theme::semibold(20.0))
            .color(palette.text),
    );
    ui.add_space(4.0);
    let meta = |text: String, size: f32| {
        egui::RichText::new(text)
            .font(theme::regular(size))
            .color(palette.dim)
    };
    ui.label(meta(entry.when(now), 13.0));
    if let Some(title) = &entry.chat_title {
        ui.label(meta(format!("in {title}"), 13.0));
    }
    if app.unified_view() {
        let name = app.account_look(entry.account).name;
        ui.label(meta(format!("Account: {name}"), 12.0));
    }
    ui.add_space(16.0);

    let mut actions = Vec::new();
    let open = widgets::pill(ui, &palette, Icon::Play, "Open recording", true)
        .on_hover_text("Open the recording in your browser");
    widgets::on_click(&open, &mut actions, Action::OpenUrl(entry.url.clone()));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if let Some(chat) = &entry.chat {
            let button = widgets::pill(ui, &palette, Icon::Chat, "Open meeting chat", false);
            if button.clicked() {
                actions.extend(open_chat_actions(app.active, entry.account, chat.clone()));
            }
            button.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let copy = widgets::pill(ui, &palette, Icon::Copy, "Copy link", false);
        widgets::on_click(&copy, &mut actions, Action::CopyText(entry.url.clone()));
    });

    // The others from the same chat of the same account.
    let others: Vec<&Entry> = entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            *i != index
                && entry.chat.is_some()
                && e.account == entry.account
                && e.chat == entry.chat
        })
        .map(|(_, e)| e)
        .collect();
    let mut select = None;
    if !others.is_empty() {
        ui.add_space(24.0);
        ui.label(
            egui::RichText::new("Also from this chat")
                .font(theme::regular(12.0))
                .color(palette.dim),
        );
        ui.add_space(4.0);
        for other in others {
            let (row, inner) = widgets::list_row(ui, &palette, 32.0, false, Sense::click());
            if ui.is_rect_visible(row.rect) {
                let icon = egui::Rect::from_center_size(
                    egui::pos2(inner.left() + 14.0, inner.center().y),
                    egui::Vec2::splat(14.0),
                );
                Icon::Play.image(palette.accent, 14.0).paint_at(ui, icon);
                let left = icon.right() + 8.0;
                let text = format!("{} · {}", other.name, other.when(now));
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
                select = Some((other.account, other.url.clone()));
            }
        }
    }
    if select.is_some() {
        app.recordings_view.selected = select;
    }
    app.actions.extend(actions);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(account: usize, url: &str) -> Entry {
        Entry {
            account,
            name: url.into(),
            url: url.into(),
            duration: None,
            created: 0,
            chat: None,
            chat_title: None,
        }
    }

    #[test]
    fn the_selection_falls_back_to_the_first_row() {
        let entries = [entry(0, "a"), entry(0, "b"), entry(1, "b")];
        assert_eq!(selected_index(&entries, None), Some(0));
        // A recording that is gone from the list.
        assert_eq!(selected_index(&entries, Some(&(0, "gone".into()))), Some(0));
        // The same link in another account is a different row.
        assert_eq!(selected_index(&entries, Some(&(1, "b".into()))), Some(2));
        assert_eq!(selected_index(&entries, Some(&(0, "b".into()))), Some(1));
        assert_eq!(selected_index(&[], Some(&(0, "a".into()))), None);
    }

    #[test]
    fn open_chat_switches_account_only_when_needed() {
        let chat = ConversationId::Chat("c".into());
        let same = open_chat_actions(0, 0, chat.clone());
        assert_eq!(same, [Action::OpenConversation(chat.clone())]);
        let other = open_chat_actions(0, 1, chat.clone());
        assert_eq!(
            other,
            [Action::SwitchAccount(1), Action::OpenConversation(chat)]
        );
    }
}
