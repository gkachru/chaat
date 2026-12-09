//! Unread: one card per unread chat, showing only the messages that make it
//! unread. The sidebar holds the search, type and time filters and the sort;
//! the main pane lists the cards. Everything here reads what the app already
//! holds (`App::unread_cards`); a card is marked read only when the person
//! clicks Mark read, Mark all read or Open. In Unified Chats it merges every
//! account.

use std::collections::HashSet;

use egui::{Align, Layout, Sense, vec2};

use super::widgets;
use crate::app::App;
use crate::model::{Action, ChatKind, ConversationId};
use crate::theme::{self, Icon};
use crate::unread::{self as logic, Card, Filter, KindFilter, Since, Sort};

/// The widest the cards' column gets.
const COLUMN_WIDTH: f32 = 720.0;
/// Messages a card shows before "N more".
const SHOWN: usize = 3;
/// Characters of one message a card shows.
const TEXT_LIMIT: usize = 280;

/// The Unread view's own state: what the sidebar asks for and what is open.
#[derive(Clone, Debug, Default)]
pub struct UnreadView {
    pub filter: Filter,
    pub sort: Sort,
    /// Cards showing all their messages (`account/chat id`).
    pub expanded: HashSet<String>,
    /// Whether the "Muted" group is open.
    pub muted_open: bool,
    /// Cards read during this visit (account index, chat id): they stay
    /// listed, dimmed, until the section is left.
    pub read: HashSet<(usize, String)>,
    /// Copies of those cards, for the ones that are no longer unread.
    pub kept: Vec<Card>,
}

fn key(card: &Card) -> String {
    format!("{}/{}", card.account, chat_id(card))
}

fn chat_id(card: &Card) -> &str {
    match &card.conversation {
        ConversationId::Chat(id) => id,
        ConversationId::Channel { channel, .. } => channel,
    }
}

/// The cards the filter lets through, in order, owned so the view can change
/// its own state while it draws.
fn shown(app: &App) -> (Vec<Card>, Vec<Card>) {
    let all = app.unread_cards();
    let now = crate::time::now();
    let view = &app.unread_view;
    let visible = logic::visible(
        &all,
        &view.filter,
        view.sort,
        now,
        crate::time::local_offset_ms(now),
    );
    let (muted, loud): (Vec<&Card>, Vec<&Card>) = visible.into_iter().partition(|c| c.muted);
    (
        loud.into_iter().cloned().collect(),
        muted.into_iter().cloned().collect(),
    )
}

fn kind_icon(kind: ChatKind) -> Icon {
    match kind {
        ChatKind::OneOnOne => Icon::User,
        ChatKind::Group => Icon::Teams,
        ChatKind::Meeting => Icon::Video,
    }
}

fn since_label(since: Since) -> &'static str {
    match since {
        Since::All => "Any time",
        Since::Today => "Today",
        Since::Yesterday => "Yesterday",
    }
}

fn sort_label(sort: Sort) -> &'static str {
    match sort {
        Sort::Priority => "Priority",
        Sort::Newest => "Newest first",
        Sort::Oldest => "Oldest first",
    }
}

/// A message as one tidy line of text: spaces collapsed, cut to the limit.
fn tidy(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= TEXT_LIMIT {
        return flat;
    }
    let cut: String = flat.chars().take(TEXT_LIMIT).collect();
    format!("{}…", cut.trim_end())
}

/// The sidebar: search, summary, type chips, time and sort menus.
pub fn list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let all = app.unread_cards();
    let counts = logic::counts(&all);
    let unified = app.unified_view();
    let names: Vec<String> = if unified {
        (0..app.accounts.len())
            .map(|i| app.account_look(i).name)
            .collect()
    } else {
        Vec::new()
    };
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            let view = &mut app.unread_view;
            let field = widgets::text_field(
                &mut view.filter.query,
                "Search unread",
                theme::regular(13.0),
            );
            let response = ui.add(field);
            if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                view.filter.query.clear();
            }
            ui.add_space(8.0);
            // The summary: each part sets the type filter.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mentions = if counts.mentions == 1 {
                    "1 mention".to_owned()
                } else {
                    format!("{} mentions", counts.mentions)
                };
                if widgets::link_button(ui, &palette, &mentions, theme::regular(13.0))
                    .on_hover_text("Show chats that mention you")
                    .clicked()
                {
                    view.filter.kind = KindFilter::Mentions;
                }
                ui.label(
                    egui::RichText::new("·")
                        .font(theme::regular(13.0))
                        .color(palette.dim),
                );
                let chats = if counts.chats == 1 {
                    "1 chat".to_owned()
                } else {
                    format!("{} chats", counts.chats)
                };
                if widgets::link_button(ui, &palette, &chats, theme::regular(13.0))
                    .on_hover_text("Show every unread chat")
                    .clicked()
                {
                    view.filter.kind = KindFilter::All;
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (kind, label, hint) in [
                    (KindFilter::All, "All", "Show every unread chat"),
                    (
                        KindFilter::Mentions,
                        "Mentions",
                        "Show chats that mention you",
                    ),
                    (KindFilter::OneOnOne, "1:1", "Show one-to-one chats only"),
                    (KindFilter::Group, "Group", "Show group chats only"),
                    (KindFilter::Meeting, "Meeting", "Show meeting chats only"),
                ] {
                    let on = view.filter.kind == kind;
                    if widgets::chip(ui, &palette, label, on)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        view.filter.kind = if on { KindFilter::All } else { kind };
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let since = widgets::pill(
                    ui,
                    &palette,
                    Icon::Clock,
                    since_label(view.filter.since),
                    false,
                )
                .on_hover_text("Only messages from a time window");
                egui::Popup::menu(&since)
                    .id(egui::Id::new("unread-since-menu"))
                    .show(|ui| {
                        ui.set_min_width(160.0);
                        for option in [Since::All, Since::Today, Since::Yesterday] {
                            let icon = if view.filter.since == option {
                                Icon::Check
                            } else {
                                Icon::Clock
                            };
                            if widgets::menu_item(ui, &palette, icon, since_label(option)) {
                                view.filter.since = option;
                            }
                        }
                    });
                let sort = widgets::pill(
                    ui,
                    &palette,
                    Icon::ChevronDown,
                    sort_label(view.sort),
                    false,
                )
                .on_hover_text("Sort unread chats");
                egui::Popup::menu(&sort)
                    .id(egui::Id::new("unread-sort-menu"))
                    .show(|ui| {
                        ui.set_min_width(160.0);
                        for option in [Sort::Priority, Sort::Newest, Sort::Oldest] {
                            let icon = if view.sort == option {
                                Icon::Check
                            } else {
                                Icon::List
                            };
                            if widgets::menu_item(ui, &palette, icon, sort_label(option)) {
                                view.sort = option;
                            }
                        }
                    });
                if unified {
                    let current = view
                        .filter
                        .account
                        .and_then(|a| names.get(a))
                        .map_or("All accounts", String::as_str);
                    let account = widgets::pill(ui, &palette, Icon::User, current, false)
                        .on_hover_text("Only one account's chats");
                    egui::Popup::menu(&account)
                        .id(egui::Id::new("unread-account-menu"))
                        .show(|ui| {
                            ui.set_min_width(180.0);
                            let icon = if view.filter.account.is_none() {
                                Icon::Check
                            } else {
                                Icon::User
                            };
                            if widgets::menu_item(ui, &palette, icon, "All accounts") {
                                view.filter.account = None;
                            }
                            for (index, name) in names.iter().enumerate() {
                                let icon = if view.filter.account == Some(index) {
                                    Icon::Check
                                } else {
                                    Icon::User
                                };
                                if widgets::menu_item(ui, &palette, icon, name) {
                                    view.filter.account = Some(index);
                                }
                            }
                        });
                }
            });
            ui.add_space(8.0);
            let filtering = view.filter != Filter::default();
            if filtering
                && widgets::chip(ui, &palette, "Clear filters", false)
                    .on_hover_text("Clear the search, type, time and account filters")
                    .clicked()
            {
                view.filter = Filter::default();
            }
        });
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Chaat shows the unread messages it has loaded. Opening this section loads the newest ones for chats that changed.",
                    )
                    .font(theme::regular(12.0))
                    .color(palette.dim),
                )
                .wrap(),
            );
        });
}

/// The main pane: the cards, or what the section is.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let pane = ui.max_rect();
    let header = egui::Rect::from_min_size(pane.min, vec2(pane.width(), theme::HEADER_HEIGHT));
    widgets::window_drag(ui, header, "unread-drag");
    let total = app.unread_cards().len();
    if total == 0 {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Inbox,
            "You're all caught up",
            "Chats with messages you haven't read appear here.",
        );
        return;
    }
    let (loud, muted) = shown(app);
    let count = loud.len() + muted.len();
    let width = (pane.width() - 32.0).clamp(120.0, COLUMN_WIDTH);
    let top = pane.top() + theme::HEADER_HEIGHT;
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
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Unread")
                .font(theme::semibold(20.0))
                .color(palette.text),
        );
        ui.label(
            egui::RichText::new(if count == 1 {
                "1 chat".to_owned()
            } else {
                format!("{count} chats")
            })
            .font(theme::regular(13.0))
            .color(palette.dim),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if count > 0 {
                let all = widgets::pill(ui, &palette, Icon::CheckCheck, "Mark all read", false)
                    .on_hover_text("Mark the chats listed here as read");
                if all.clicked() {
                    let chats = loud
                        .iter()
                        .chain(muted.iter())
                        .map(|c| (c.account, chat_id(c).to_owned()))
                        .collect();
                    actions.push(Action::OpenMarkAllRead(chats));
                }
            }
        });
    });
    ui.add_space(10.0);
    if count == 0 {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Search,
            "Nothing matches",
            "Change the search or the filters on the left to see more.",
        );
        app.actions.extend(actions);
        return;
    }
    let unified = app.unified_view();
    let looks: Vec<crate::account_look::Look> = if unified {
        (0..app.accounts.len())
            .map(|i| app.account_look(i))
            .collect()
    } else {
        Vec::new()
    };
    let active = app.active;
    let now = crate::time::now();
    let mut toggle_card = None;
    let mut toggle_muted = false;
    egui::ScrollArea::vertical()
        .id_salt("unread-cards")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width);
            for card in &loud {
                let expanded = app.unread_view.expanded.contains(&key(card));
                let read = app
                    .unread_view
                    .read
                    .contains(&(card.account, chat_id(card).to_owned()));
                let look = looks.get(card.account);
                draw_card(
                    ui,
                    app,
                    card,
                    look,
                    expanded,
                    read,
                    active,
                    now,
                    &mut actions,
                    &mut toggle_card,
                );
                ui.add_space(10.0);
            }
            if !muted.is_empty() {
                let open = app.unread_view.muted_open;
                let icon = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                let label = format!("Muted ({})", muted.len());
                let response = widgets::pill(ui, &palette, icon, &label, false)
                    .on_hover_text("Chats you muted, last");
                if response.clicked() {
                    toggle_muted = true;
                }
                ui.add_space(10.0);
                if open {
                    for card in &muted {
                        let expanded = app.unread_view.expanded.contains(&key(card));
                        let read = app
                            .unread_view
                            .read
                            .contains(&(card.account, chat_id(card).to_owned()));
                        let look = looks.get(card.account);
                        draw_card(
                            ui,
                            app,
                            card,
                            look,
                            expanded,
                            read,
                            active,
                            now,
                            &mut actions,
                            &mut toggle_card,
                        );
                        ui.add_space(10.0);
                    }
                }
            }
        });
    if let Some(card_key) = toggle_card
        && !app.unread_view.expanded.remove(&card_key)
    {
        app.unread_view.expanded.insert(card_key);
    }
    if toggle_muted {
        app.unread_view.muted_open = !app.unread_view.muted_open;
    }
    app.actions.extend(actions);
}

/// One card: header, the newest messages, then its buttons. A card read this
/// visit is dimmed.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    ui: &mut egui::Ui,
    app: &App,
    card: &Card,
    look: Option<&crate::account_look::Look>,
    expanded: bool,
    read: bool,
    active: usize,
    now: crate::model::Millis,
    actions: &mut Vec<Action>,
    toggle: &mut Option<String>,
) {
    let palette = app.palette;
    let me = app.accounts.get(card.account).map_or("", |a| a.me());
    ui.scope(|ui| {
        if read {
            ui.set_opacity(0.55);
        }
        egui::Frame::new()
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0, palette.outline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                card_header(ui, &palette, card, look, now);
                ui.add_space(8.0);
                let hidden = card.messages.len().saturating_sub(SHOWN);
                let first = if expanded { 0 } else { hidden };
                if card.messages.is_empty() {
                    ui.label(
                        egui::RichText::new("Marked as unread")
                            .font(theme::regular(13.0))
                            .color(palette.dim),
                    );
                }
                if hidden > 0 {
                    let label = if expanded {
                        "Show fewer".to_owned()
                    } else {
                        format!("{hidden} more")
                    };
                    let (hint, icon) = if expanded {
                        ("Show only the newest messages", Icon::ChevronUp)
                    } else {
                        ("Show the earlier unread messages", Icon::ChevronDown)
                    };
                    if widgets::pill(ui, &palette, icon, &label, false)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        *toggle = Some(key(card));
                    }
                    ui.add_space(6.0);
                }
                for message in &card.messages[first..] {
                    message_row(ui, &palette, message, me, now);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !read {
                        let mark = widgets::pill(ui, &palette, Icon::Check, "Mark read", false)
                            .on_hover_text("Mark this chat as read");
                        widgets::on_click(
                            &mark,
                            actions,
                            Action::MarkUnreadCardRead {
                                account: card.account,
                                chat: chat_id(card).to_owned(),
                            },
                        );
                    }
                    let open = widgets::pill(ui, &palette, Icon::Chat, "Open", true)
                        .on_hover_text("Open the chat");
                    if open.clicked() {
                        if card.account != active {
                            actions.push(Action::SwitchAccount(card.account));
                        }
                        actions.push(Action::OpenConversation(card.conversation.clone()));
                    }
                });
            });
    });
}

/// Type icon, title, account mark, how many are new and when.
fn card_header(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    look: Option<&crate::account_look::Look>,
    now: crate::model::Millis,
) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let icon = egui::Rect::from_center_size(
        egui::pos2(row.left() + 9.0, row.center().y),
        egui::Vec2::splat(18.0),
    );
    kind_icon(card.kind)
        .image(palette.dim, 18.0)
        .paint_at(ui, icon);
    let count = if card.messages.is_empty() {
        String::new()
    } else {
        format!("{} new · ", card.messages.len())
    };
    let right = widgets::elided(
        ui,
        &format!("{count}{}", crate::time::short_label(card.newest, now)),
        theme::regular(12.0),
        palette.dim,
        row.width() / 2.0,
    );
    let mut left = icon.right() + 8.0;
    let right_edge = row.right() - right.size().x;
    let mark = look.map(|_| 14.0 + 8.0).unwrap_or(0.0);
    let title = widgets::elided(
        ui,
        &card.title,
        theme::semibold(15.0),
        palette.text,
        (right_edge - 8.0 - mark - left).max(30.0),
    );
    if ui.is_rect_visible(row) {
        let y = row.center().y - title.size().y / 2.0;
        let title_width = title.size().x;
        ui.painter()
            .galley(egui::pos2(left, y), title, palette.text);
        left += title_width + 8.0;
        if let Some(look) = look {
            let rect = egui::Rect::from_center_size(
                egui::pos2(left + 7.0, row.center().y),
                egui::Vec2::splat(14.0),
            );
            widgets::paint_account_mark(ui, look, rect);
        }
        let y = row.center().y - right.size().y / 2.0;
        ui.painter()
            .galley(egui::pos2(right_edge, y), right, palette.dim);
    }
}

/// One unread message: sender, time and flags, then its text.
fn message_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    message: &crate::model::Message,
    me: &str,
    now: crate::model::Millis,
) {
    let flagged = message.mentions(me) || message.urgent || message.importance_high;
    let top = ui.cursor().top();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(&message.author)
                .font(theme::semibold(13.0))
                .color(palette.text),
        );
        ui.label(
            egui::RichText::new(crate::time::at_label(message.created, now))
                .font(theme::regular(12.0))
                .color(palette.dim),
        );
        let tag = if message.urgent {
            Some(("Urgent", palette.danger))
        } else if message.mentions(me) {
            Some(("Mentions you", palette.accent))
        } else if message.importance_high {
            Some(("Important", palette.warning))
        } else {
            None
        };
        if let Some((text, color)) = tag {
            ui.label(
                egui::RichText::new(text)
                    .font(theme::semibold(11.0))
                    .color(color),
            );
        }
    });
    let text = tidy(&message.body.to_plain());
    if text.is_empty() {
        ui.label(
            egui::RichText::new("Attachment or card")
                .font(theme::regular(13.0))
                .color(palette.dim),
        );
    } else {
        ui.add(
            egui::Label::new(
                egui::RichText::new(text)
                    .font(theme::regular(13.0))
                    .color(palette.text),
            )
            .wrap(),
        );
    }
    if flagged {
        // A thin bar at the card's left edge marks the message.
        let left = ui.max_rect().left() - 8.0;
        let bar = egui::Rect::from_min_max(
            egui::pos2(left, top),
            egui::pos2(left + 2.0, ui.cursor().top()),
        );
        let color = if message.urgent {
            palette.danger
        } else if message.mentions(me) {
            palette.accent
        } else {
            palette.warning
        };
        ui.painter()
            .rect_filled(bar, egui::CornerRadius::same(1), color);
    }
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_collapses_space_and_cuts_long_text() {
        assert_eq!(tidy("a\n\n  b   c"), "a b c");
        let long = "x".repeat(TEXT_LIMIT + 50);
        let cut = tidy(&long);
        assert_eq!(cut.chars().count(), TEXT_LIMIT + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(tidy(&"y".repeat(TEXT_LIMIT)).chars().count(), TEXT_LIMIT);
    }

    #[test]
    fn labels_read_as_plain_english() {
        assert_eq!(since_label(Since::All), "Any time");
        assert_eq!(sort_label(Sort::Oldest), "Oldest first");
    }
}
