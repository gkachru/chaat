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
use crate::model::{Action, ChatKind};
use crate::theme::{self, Icon};
use crate::unread::{self as logic, Card, CardKind, Filter, KindFilter, Since, Sort};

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

/// The chat's or channel's id, which the card's actions carry.
fn chat_id(card: &Card) -> &str {
    card.id()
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

fn kind_icon(kind: CardKind) -> Icon {
    match kind {
        CardKind::Chat(ChatKind::OneOnOne) => Icon::User,
        CardKind::Chat(ChatKind::Group) => Icon::Teams,
        CardKind::Chat(ChatKind::Meeting) => Icon::Video,
        CardKind::Channel => Icon::Hash,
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

/// "3 chats", or "2 chats · 1 channel" when channels are listed.
fn count_label<'a>(cards: impl Iterator<Item = &'a Card>) -> String {
    let counts = logic::counts(&cards.cloned().collect::<Vec<_>>());
    let chats = if counts.chats == 1 {
        "1 chat".to_owned()
    } else {
        format!("{} chats", counts.chats)
    };
    match counts.channels {
        0 => chats,
        n => {
            let channels = if n == 1 {
                "1 channel".to_owned()
            } else {
                format!("{n} channels")
            };
            if counts.chats == 0 {
                channels
            } else {
                format!("{chats} · {channels}")
            }
        }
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

fn kind_label(kind: KindFilter) -> &'static str {
    match kind {
        KindFilter::All => "All",
        KindFilter::Mentions => "Mentions",
        KindFilter::OneOnOne => "1:1",
        KindFilter::Group => "Group",
        KindFilter::Meeting => "Meeting",
        KindFilter::Channels => "Channels",
    }
}

/// How many of the type, time and account filters are off their default.
fn active_filters(filter: &Filter) -> usize {
    usize::from(filter.kind != KindFilter::All)
        + usize::from(filter.since != Since::All)
        + usize::from(filter.account.is_some())
}

/// One row: the Filter button (a popup of every option) and the Sort menu,
/// then a removable chip for each filter that is on.
fn filter_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    view: &mut UnreadView,
    unified: bool,
    names: &[String],
) {
    let active = active_filters(&view.filter);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let filter =
            widgets::dropdown_button(ui, palette, &widgets::filter_label(active), active > 0)
                .on_hover_text("Filter by type, time or account");
        egui::Popup::menu(&filter)
            .id(egui::Id::new("unread-filter-menu"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(190.0);
                widgets::menu_heading(ui, palette, "Type");
                for kind in [
                    KindFilter::All,
                    KindFilter::Mentions,
                    KindFilter::OneOnOne,
                    KindFilter::Group,
                    KindFilter::Meeting,
                    KindFilter::Channels,
                ] {
                    if widgets::choice_item(ui, palette, kind_label(kind), view.filter.kind == kind)
                    {
                        view.filter.kind = kind;
                    }
                }
                widgets::menu_heading(ui, palette, "Time");
                for option in [Since::All, Since::Today, Since::Yesterday] {
                    if widgets::choice_item(
                        ui,
                        palette,
                        since_label(option),
                        view.filter.since == option,
                    ) {
                        view.filter.since = option;
                    }
                }
                if unified {
                    widgets::menu_heading(ui, palette, "Account");
                    if widgets::choice_item(
                        ui,
                        palette,
                        "All accounts",
                        view.filter.account.is_none(),
                    ) {
                        view.filter.account = None;
                    }
                    for (index, name) in names.iter().enumerate() {
                        if widgets::choice_item(
                            ui,
                            palette,
                            name,
                            view.filter.account == Some(index),
                        ) {
                            view.filter.account = Some(index);
                        }
                    }
                }
                if active > 0 {
                    ui.separator();
                    if widgets::menu_item(ui, palette, Icon::Close, "Clear filters") {
                        clear_filters(&mut view.filter);
                    }
                }
            });
        let sort = widgets::dropdown_button(ui, palette, sort_label(view.sort), false)
            .on_hover_text("Sort unread chats");
        egui::Popup::menu(&sort)
            .id(egui::Id::new("unread-sort-menu"))
            .show(|ui| {
                ui.set_min_width(160.0);
                for option in [Sort::Priority, Sort::Newest, Sort::Oldest] {
                    if widgets::choice_item(ui, palette, sort_label(option), view.sort == option) {
                        view.sort = option;
                    }
                }
            });
    });
    if active == 0 {
        return;
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if view.filter.kind != KindFilter::All
            && widgets::filter_chip(ui, palette, kind_label(view.filter.kind)).clicked()
        {
            view.filter.kind = KindFilter::All;
        }
        if view.filter.since != Since::All
            && widgets::filter_chip(ui, palette, since_label(view.filter.since)).clicked()
        {
            view.filter.since = Since::All;
        }
        if let Some(index) = view.filter.account {
            let name = names.get(index).map_or("Account", String::as_str);
            if widgets::filter_chip(ui, palette, name).clicked() {
                view.filter.account = None;
            }
        }
    });
}

/// Resets the type, time and account filters; the search text stays.
fn clear_filters(filter: &mut Filter) {
    filter.kind = KindFilter::All;
    filter.since = Since::All;
    filter.account = None;
}

/// The sidebar: search, summary, then the filter row.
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
                    .on_hover_text("Show every unread chat and channel")
                    .clicked()
                {
                    view.filter.kind = KindFilter::All;
                }
                if counts.channels > 0 {
                    ui.label(
                        egui::RichText::new("·")
                            .font(theme::regular(13.0))
                            .color(palette.dim),
                    );
                    let channels = if counts.channels == 1 {
                        "1 channel".to_owned()
                    } else {
                        format!("{} channels", counts.channels)
                    };
                    if widgets::link_button(ui, &palette, &channels, theme::regular(13.0))
                        .on_hover_text("Show channels with new posts")
                        .clicked()
                    {
                        view.filter.kind = KindFilter::Channels;
                    }
                }
            });
            ui.add_space(8.0);
            filter_row(ui, &palette, view, unified, &names);
        });
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Chaat shows the unread messages it has loaded. Opening this section loads the newest ones for chats that changed. A channel shows its new posts when a live updates plugin reported them.",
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
            "Chats and channels with new messages appear here.",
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
            egui::RichText::new(count_label(loud.iter().chain(muted.iter())))
                .font(theme::regular(13.0))
                .color(palette.dim),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if count > 0 {
                let all = widgets::pill(ui, &palette, Icon::CheckCheck, "Mark all read", false)
                    .on_hover_text("Mark the chats and channels listed here as read");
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
                    let text = if card.kind == CardKind::Channel {
                        "New posts"
                    } else {
                        "Marked as unread"
                    };
                    ui.label(
                        egui::RichText::new(text)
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
                if card.kind == CardKind::Channel {
                    let shown: HashSet<&str> =
                        card.messages[first..].iter().map(|m| m.id.as_str()).collect();
                    for thread in &card.threads {
                        thread_rows(ui, &palette, thread, &shown, me, now);
                    }
                } else {
                    for message in &card.messages[first..] {
                        message_row(ui, &palette, message, me, now);
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !read {
                        let hint = if card.kind == CardKind::Channel {
                            "Clear this channel on this computer. Teams keeps no read state for channels."
                        } else {
                            "Mark this chat as read"
                        };
                        let mark = widgets::pill(ui, &palette, Icon::Check, "Mark read", false)
                            .on_hover_text(hint);
                        widgets::on_click(
                            &mark,
                            actions,
                            Action::MarkUnreadCardRead {
                                account: card.account,
                                chat: chat_id(card).to_owned(),
                            },
                        );
                    }
                    let hint = if card.kind == CardKind::Channel {
                        "Open the channel"
                    } else {
                        "Open the chat"
                    };
                    let open = widgets::pill(ui, &palette, Icon::Chat, "Open", true)
                        .on_hover_text(hint);
                    if open.clicked() {
                        if card.account != active {
                            actions.push(Action::SwitchAccount(card.account));
                        }
                        actions.push(open_action(card));
                    }
                });
            });
    });
}

/// What Open does: the conversation, and for a channel with a cached new
/// post, scrolled to the newest thread's post.
fn open_action(card: &Card) -> Action {
    let newest = card
        .threads
        .iter()
        .max_by_key(|t| t.newest())
        .map(|t| t.root.id.clone());
    match newest {
        Some(message) if card.kind == CardKind::Channel => Action::OpenMessage {
            conversation: card.conversation.clone(),
            message,
        },
        _ => Action::OpenConversation(card.conversation.clone()),
    }
}

/// One channel thread: its post as dimmed context when only the replies are
/// new, then the new messages that are shown.
fn thread_rows(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    thread: &logic::Thread,
    shown: &HashSet<&str>,
    me: &str,
    now: crate::model::Millis,
) {
    let new: Vec<&crate::model::Message> = thread
        .new_messages()
        .filter(|m| shown.contains(m.id.as_str()))
        .collect();
    if new.is_empty() {
        return;
    }
    if !thread.root_new {
        let text = tidy(&thread.root.body.to_plain());
        let text = if text.is_empty() {
            "Attachment or card".to_owned()
        } else {
            text
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("{}: {text}", thread.root.author))
                    .font(theme::regular(12.0))
                    .color(palette.dim),
            )
            .truncate(),
        );
        ui.add_space(4.0);
    }
    for message in new {
        if message.id == thread.root.id {
            message_row(ui, palette, message, me, now);
        } else {
            // Replies sit under their post.
            ui.horizontal_top(|ui| {
                ui.add_space(10.0);
                ui.vertical(|ui| message_row(ui, palette, message, me, now));
            });
        }
    }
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
    // A channel Chaat only knows is unread has no time to show.
    let when = if card.newest > 0 {
        crate::time::short_label(card.newest, now)
    } else {
        String::new()
    };
    let right = widgets::elided(
        ui,
        format!("{count}{when}").trim_end_matches(" · "),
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
