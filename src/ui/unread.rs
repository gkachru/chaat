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
use crate::model::{
    Action, BAR_REACTIONS, ChatKind, ConversationId, QUICK_REACTION_NAMES, QUICK_REACTIONS, Section,
};
use crate::theme::{self, Icon};
use crate::unread::{self as logic, Card, CardKind, Filter, KindFilter, Since, SnoozeFor, Sort};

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
    /// The card picked in the sidebar list (account index, conversation): it
    /// gets an accent border. Nothing is marked read by picking it.
    pub selected: Option<(usize, ConversationId)>,
    /// A card the main pane still has to scroll into view.
    pub scroll_to: Option<(usize, ConversationId)>,
    /// Listing the snoozed cards instead of the unread ones.
    pub snoozed: bool,
    /// The reply box open under a card, with what was typed.
    pub reply: Option<ReplyBox>,
    /// What each Mark read of this visit cleared, newest last, for undo.
    pub undo: Vec<ReadUndo>,
}

/// The one-line reply box under a card.
#[derive(Clone, Debug)]
pub struct ReplyBox {
    pub account: usize,
    pub conversation: ConversationId,
    /// A channel thread's root post the reply goes under.
    pub root: Option<String>,
    pub text: String,
    /// The text box still has to take the keyboard focus.
    pub focus: bool,
}

/// A card marked read, with what Mark read took from it.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadUndo {
    pub account: usize,
    pub chat: String,
    /// A channel's new posts that were cleared (ids only).
    pub posts: Option<Vec<logic::Post>>,
    /// A chat's `last_read` before Mark read moved it (`None`: unknown chat),
    /// so undo shows its old unread messages again.
    pub last_read: Option<Option<crate::model::Millis>>,
}

/// How many Mark reads one visit can undo.
const UNDO_LIMIT: usize = 20;

impl UnreadView {
    /// Remembers a Mark read so U can undo it.
    pub fn note_undo(
        &mut self,
        account: usize,
        chat: &str,
        posts: Option<Vec<logic::Post>>,
        last_read: Option<Option<crate::model::Millis>>,
    ) {
        self.undo.push(ReadUndo {
            account,
            chat: chat.to_owned(),
            posts,
            last_read,
        });
        let extra = self.undo.len().saturating_sub(UNDO_LIMIT);
        self.undo.drain(..extra);
    }

    /// A card left the list (snoozed): its reply box closes.
    pub fn card_left(&mut self, account: usize, chat: &str) {
        let id = |c: &ConversationId| match c {
            ConversationId::Chat(id) => id.clone(),
            ConversationId::Channel { channel, .. } => channel.clone(),
        };
        if self
            .reply
            .as_ref()
            .is_some_and(|r| r.account == account && id(&r.conversation) == chat)
        {
            self.reply = None;
        }
    }
}

/// Height of a sidebar row.
const ROW_HEIGHT: f32 = 52.0;
/// Side of a sidebar row's icon tile.
const ROW_TILE: f32 = 32.0;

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
    app.visible_unread()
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

/// "Snoozed (3)".
fn snoozed_label(count: usize) -> String {
    format!("Snoozed ({count})")
}

/// One row: the Filter button (a popup of every option) and the Sort menu,
/// then a removable chip for each filter that is on.
fn filter_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    view: &mut UnreadView,
    unified: bool,
    names: &[String],
    snoozed: usize,
) {
    let active = active_filters(&view.filter) + usize::from(view.snoozed);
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
                if snoozed > 0 || view.snoozed {
                    widgets::menu_heading(ui, palette, "Snoozed");
                    if widgets::choice_item(ui, palette, &snoozed_label(snoozed), view.snoozed) {
                        view.snoozed = !view.snoozed;
                    }
                }
                if active > 0 {
                    ui.separator();
                    if widgets::menu_item(ui, palette, Icon::Close, "Clear filters") {
                        clear_filters(&mut view.filter);
                        view.snoozed = false;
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
        if view.snoozed && widgets::filter_chip(ui, palette, "Snoozed").clicked() {
            view.snoozed = false;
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
/// The short note at the bottom of the sidebar, and its tooltip.
const NOTE: &str = "Shows messages Chaat has loaded. Channels need live updates.";
const NOTE_DETAIL: &str = "Opening this section loads the newest messages of chats that changed. A channel shows its new posts when a live updates plugin reported them.";

pub fn list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let snoozed = app.snoozed_cards().len();
    if snoozed == 0 {
        app.unread_view.snoozed = false;
    }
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
            filter_row(ui, &palette, view, unified, &names, snoozed);
        });
    ui.add_space(8.0);
    let (loud, muted) = shown(app);
    prune_selection(app, &loud, &muted);
    let looks: Vec<crate::account_look::Look> = if unified {
        (0..app.accounts.len())
            .map(|i| app.account_look(i))
            .collect()
    } else {
        Vec::new()
    };
    let now = crate::time::now();
    let mut pick = None;
    let mut toggle_muted = false;
    // The note sits at the very bottom of the sidebar, under the list.
    let note = ui.painter().layout(
        NOTE.to_owned(),
        theme::regular(12.0),
        palette.dim,
        (ui.available_width() - 20.0).max(1.0),
    );
    let note_height = note.size().y + 16.0;
    egui::ScrollArea::vertical()
        .id_salt("unread-list")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - note_height).max(0.0))
        .show(ui, |ui| {
            let view = &app.unread_view;
            let row = |ui: &mut egui::Ui, card: &Card| -> bool {
                let selected = view.selected == Some((card.account, card.conversation.clone()));
                let read = view
                    .read
                    .contains(&(card.account, chat_id(card).to_owned()));
                list_item(
                    ui,
                    &palette,
                    card,
                    looks.get(card.account),
                    selected,
                    read,
                    now,
                )
                .clicked()
            };
            for card in &loud {
                if row(ui, card) {
                    pick = Some((card.account, card.conversation.clone()));
                }
            }
            if !muted.is_empty() {
                let (head, inner) = widgets::list_row(ui, &palette, 32.0, false, Sense::click());
                if ui.is_rect_visible(head.rect) {
                    let icon = if view.muted_open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    icon.image(palette.dim, 14.0).paint_at(
                        ui,
                        egui::Rect::from_center_size(
                            egui::pos2(inner.left() + 16.0, inner.center().y),
                            egui::Vec2::splat(14.0),
                        ),
                    );
                    let label = widgets::elided(
                        ui,
                        &format!("Muted ({})", muted.len()),
                        theme::medium(13.0),
                        palette.dim,
                        (inner.width() - 40.0).max(30.0),
                    );
                    let y = inner.center().y - label.size().y / 2.0;
                    ui.painter()
                        .galley(egui::pos2(inner.left() + 30.0, y), label, palette.dim);
                }
                if head
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    toggle_muted = true;
                }
                if view.muted_open {
                    for card in &muted {
                        if row(ui, card) {
                            pick = Some((card.account, card.conversation.clone()));
                        }
                    }
                }
            }
        });
    ui.add_space(8.0);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(NOTE)
                        .font(theme::regular(12.0))
                        .color(palette.dim),
                )
                .wrap(),
            )
            .on_hover_text(NOTE_DETAIL);
        });
    if toggle_muted {
        app.unread_view.muted_open = !app.unread_view.muted_open;
    }
    if let Some(picked) = pick {
        app.unread_view.selected = Some(picked.clone());
        app.unread_view.scroll_to = Some(picked);
        ui.ctx().request_repaint();
    }
}

/// Drops the selection when no card in the list matches it any more.
fn prune_selection(app: &mut App, loud: &[Card], muted: &[Card]) {
    let view = &mut app.unread_view;
    let present = |wanted: &Option<(usize, ConversationId)>| {
        wanted.as_ref().is_some_and(|(account, conversation)| {
            loud.iter()
                .chain(muted)
                .any(|c| c.account == *account && c.conversation == *conversation)
        })
    };
    if !present(&view.selected) {
        view.selected = None;
    }
    if !present(&view.scroll_to) {
        view.scroll_to = None;
    }
}

/// One sidebar row: type icon tile with the account's mark, the title with a
/// marker when it mentions you or is urgent or important, when, and how many
/// messages are new. Painted, not laid out, so the row keeps the click.
fn list_item(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    look: Option<&crate::account_look::Look>,
    selected: bool,
    read: bool,
    now: crate::model::Millis,
) -> egui::Response {
    ui.scope(|ui| {
        if read {
            ui.set_opacity(0.55);
        }
        let (row, inner) = widgets::list_row(ui, palette, ROW_HEIGHT, selected, Sense::click());
        if ui.is_rect_visible(row.rect) {
            let (_, dim) = palette.row_text(selected);
            let tile = egui::Rect::from_min_size(
                egui::pos2(inner.left() + 8.0, inner.center().y - ROW_TILE / 2.0),
                egui::Vec2::splat(ROW_TILE),
            );
            widgets::glass_tile(ui.painter(), palette, tile, row.hovered());
            kind_icon(card.kind).image(dim, 18.0).paint_at(
                ui,
                egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(18.0)),
            );
            if let Some(look) = look {
                let size = 14.0;
                let mark = egui::Rect::from_min_size(
                    tile.right_bottom() - vec2(size - 2.0, size - 2.0),
                    egui::Vec2::splat(size),
                );
                widgets::paint_account_mark(ui, look, mark);
            }
            let count = card.messages.len();
            let flag = if card.urgent {
                Some(palette.danger)
            } else if card.mentions_me {
                Some(palette.accent)
            } else if card.important {
                Some(palette.warning)
            } else {
                None
            };
            let left = tile.right() + 10.0;
            let right = inner.right() - if count > 0 { 40.0 } else { 10.0 };
            let marker = if flag.is_some() { 12.0 } else { 0.0 };
            let title = widgets::elided(
                ui,
                &card.title,
                theme::semibold(14.0),
                palette.text,
                (right - left - marker).max(30.0),
            );
            let mut parts = Vec::new();
            if card.urgent {
                parts.push("Urgent".to_owned());
            } else if card.mentions_me {
                parts.push("Mentions you".to_owned());
            } else if card.important {
                parts.push("Important".to_owned());
            }
            if card.newest > 0 {
                parts.push(crate::time::short_label(card.newest, now));
            } else if card.messages.is_empty() {
                parts.push(
                    if card.kind == CardKind::Channel {
                        "New posts"
                    } else {
                        "Marked as unread"
                    }
                    .to_owned(),
                );
            }
            let meta = widgets::elided(
                ui,
                &parts.join(" · "),
                theme::regular(12.0),
                dim,
                (right - left).max(30.0),
            );
            let block = title.size().y + meta.size().y;
            let top = inner.center().y - block / 2.0;
            let title_size = title.size();
            let meta_top = top + title_size.y;
            ui.painter()
                .galley(egui::pos2(left, top), title, palette.text);
            if let Some(color) = flag {
                ui.painter().circle_filled(
                    egui::pos2(left + title_size.x + 8.0, top + title_size.y / 2.0),
                    3.0,
                    color,
                );
            }
            ui.painter().galley(egui::pos2(left, meta_top), meta, dim);
            if count > 0 {
                widgets::badge(
                    ui,
                    palette,
                    egui::pos2(inner.right() - 22.0, inner.center().y),
                    count,
                );
            }
        }
        row.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

/// The main pane: the cards, or what the section is.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let pane = ui.max_rect();
    let header = egui::Rect::from_min_size(pane.min, vec2(pane.width(), theme::HEADER_HEIGHT));
    widgets::window_drag(ui, header, "unread-drag");
    if app.unread_view.snoozed && app.snoozed_cards().is_empty() {
        app.unread_view.snoozed = false;
    }
    let snoozed_mode = app.unread_view.snoozed;
    let total = if snoozed_mode {
        app.snoozed_cards().len()
    } else {
        app.unread_cards().len()
    };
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
    prune_selection(app, &loud, &muted);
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
            egui::RichText::new(if snoozed_mode { "Snoozed" } else { "Unread" })
                .font(theme::semibold(20.0))
                .color(palette.text),
        );
        ui.label(
            egui::RichText::new(count_label(loud.iter().chain(muted.iter())))
                .font(theme::regular(13.0))
                .color(palette.dim),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if count > 0 && !snoozed_mode {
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
                let busy = app.summaries.digest.as_ref().is_some_and(|d| d.busy());
                // Summarize all takes muted cards only while their group is
                // open; with nothing else listed, it would do nothing.
                let muted_in = app.unread_view.muted_open;
                let any = loud
                    .iter()
                    .chain(muted.iter().filter(|_| muted_in))
                    .any(|card| app.card_may_summarize(card));
                if any && !busy {
                    let digest = widgets::pill(ui, &palette, Icon::Sparkles, "Summarize all", false)
                        .on_hover_text(
                            "Summarize the long conversations with your local model, then list what needs you",
                        );
                    widgets::on_click(&digest, &mut actions, Action::SummarizeAll);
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
    let mut scrolled = false;
    // The reply box is taken out while the cards draw, and put back after.
    let mut reply = app.unread_view.reply.take();
    let mut jump = None;
    egui::ScrollArea::vertical()
        .id_salt("unread-cards")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width);
            if !snoozed_mode {
                digest_block(ui, app, &mut actions, &mut jump);
            }
            for card in &loud {
                let expanded = app.unread_view.expanded.contains(&key(card));
                let read = app
                    .unread_view
                    .read
                    .contains(&(card.account, chat_id(card).to_owned()));
                let look = looks.get(card.account);
                let rect = draw_card(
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
                    &mut reply,
                );
                scroll_if_asked(ui, app, card, rect, &mut scrolled);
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
                    .on_hover_text("Chats and channels you muted, last");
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
                        let rect = draw_card(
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
                            &mut reply,
                        );
                        scroll_if_asked(ui, app, card, rect, &mut scrolled);
                        ui.add_space(10.0);
                    }
                }
            }
        });
    // Opening a reply box while this one drew (the R key) wins.
    if app.unread_view.reply.is_none() {
        app.unread_view.reply = reply;
    }
    if scrolled {
        app.unread_view.scroll_to = None;
    }
    if let Some(target) = jump {
        app.unread_view.selected = Some(target.clone());
        app.unread_view.scroll_to = Some(target);
    }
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
    reply: &mut Option<ReplyBox>,
) -> egui::Rect {
    let palette = app.palette;
    let me = app.accounts.get(card.account).map_or("", |a| a.me());
    let selected = app.unread_view.selected == Some((card.account, card.conversation.clone()));
    let one_on_one = card.kind == CardKind::Chat(ChatKind::OneOnOne);
    let stroke = if selected {
        egui::Stroke::new(2.0, palette.accent)
    } else {
        egui::Stroke::new(1.0, palette.outline)
    };
    ui.scope(|ui| {
        if read {
            ui.set_opacity(0.55);
        }
        egui::Frame::new()
            .fill(palette.surface)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if card_header(ui, app, card, look, now) {
                    actions.extend(open_actions(card, active));
                }
                ui.add_space(8.0);
                summary_blocks(ui, app, card, actions);
                let hidden = card.messages.len().saturating_sub(SHOWN);
                let first = if expanded { 0 } else { hidden };
                ui.scope(|ui| {
                    // The rows set their own gaps, like the chat view.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if card.kind != CardKind::Channel
                        && let Some(context) = &card.context
                    {
                        context_line(ui, &palette, context, one_on_one);
                        ui.add_space(8.0);
                    }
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
                        ui.add_space(8.0);
                    }
                    if card.kind == CardKind::Channel {
                        let shown: HashSet<&str> = card.messages[first..]
                            .iter()
                            .map(|m| m.id.as_str())
                            .collect();
                        for thread in &card.threads {
                            thread_rows(ui, &palette, thread, &shown, me, now);
                        }
                    } else {
                        let list: Vec<&crate::model::Message> =
                            card.messages[first..].iter().collect();
                        message_rows(ui, &palette, &list, me, now, one_on_one);
                    }
                });
                ui.add_space(4.0);
                let snooze = app
                    .accounts
                    .get(card.account)
                    .and_then(|a| a.snoozes.get(card.id()));
                action_row(
                    ui,
                    &palette,
                    card,
                    me,
                    app.card_needs_summary(card),
                    snooze,
                    app.unread_view.snoozed,
                    read,
                    active,
                    now,
                    actions,
                    reply,
                );
                if let Some(open) = reply
                    .as_mut()
                    .filter(|r| r.account == card.account && r.conversation == card.conversation)
                {
                    ui.add_space(6.0);
                    if reply_box(ui, &palette, card, open, actions) {
                        *reply = None;
                    }
                }
            });
    })
    .response
    .rect
}

/// Side of an action button.
const ACTION_SIZE: f32 = 28.0;

/// An icon button of the card's action row. Its tooltip and its accessible
/// label say what it does.
fn action_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: Icon,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let response = widgets::icon_button_sized(
        ui,
        palette,
        icon,
        tooltip,
        ACTION_SIZE,
        16.0,
        palette.secondary,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
}

/// The card's one row of buttons, right-aligned: the quick reactions, Reply,
/// Snooze, Mark read and Open. A snoozed card offers Unsnooze instead.
#[allow(clippy::too_many_arguments)]
fn action_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    me: &str,
    summarize: bool,
    snooze: Option<&crate::unread::Snooze>,
    snoozed_mode: bool,
    read: bool,
    active: usize,
    now: crate::model::Millis,
    actions: &mut Vec<Action>,
    reply: &mut Option<ReplyBox>,
) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, ACTION_SIZE),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            // Added right to left: Open is the rightmost.
            let hint = if card.kind == CardKind::Channel {
                "Open the channel"
            } else {
                "Open the chat"
            };
            if action_button(ui, palette, Icon::ExternalLink, "Open", hint).clicked() {
                actions.extend(open_actions(card, active));
            }
            if let Some(snooze) = snooze.filter(|_| snoozed_mode) {
                let back = widgets::pill(ui, palette, Icon::Clock, "Unsnooze", false)
                    .on_hover_text("Show this card in Unread again");
                widgets::on_click(
                    &back,
                    actions,
                    Action::UnsnoozeCard {
                        account: card.account,
                        chat: chat_id(card).to_owned(),
                    },
                );
                ui.label(
                    egui::RichText::new(format!(
                        "Back {}",
                        crate::time::at_label(snooze.until, now)
                    ))
                    .font(theme::regular(12.0))
                    .color(palette.dim),
                );
            } else if !read {
                let hint = if card.kind == CardKind::Channel {
                    "Clear this channel on this computer. Teams keeps no read state for channels."
                } else {
                    "Mark this chat as read"
                };
                let mark = action_button(ui, palette, Icon::Check, "Mark read", hint);
                widgets::on_click(
                    &mark,
                    actions,
                    Action::MarkUnreadCardRead {
                        account: card.account,
                        chat: chat_id(card).to_owned(),
                    },
                );
                snooze_button(ui, palette, card, actions);
                if let Some(root) = card.reply_root() {
                    let button = action_button(
                        ui,
                        palette,
                        Icon::Reply,
                        "Reply",
                        "Reply here without opening the chat (R)",
                    );
                    if button.clicked() {
                        *reply = Some(ReplyBox {
                            account: card.account,
                            conversation: card.conversation.clone(),
                            root,
                            text: String::new(),
                            focus: true,
                        });
                    }
                }
                if summarize {
                    let button = action_button(
                        ui,
                        palette,
                        Icon::Sparkles,
                        "Summarize",
                        "Summarize the new messages with your local model (S)",
                    );
                    widgets::on_click(&button, actions, summarize_action(card));
                }
            }
            if card.can_react() && snooze.is_none() {
                reaction_buttons(ui, palette, card, me, actions);
            }
        },
    );
}

fn summarize_action(card: &Card) -> Action {
    Action::SummarizeCard {
        account: card.account,
        conversation: card.conversation.clone(),
    }
}

/// The wait for the model: the turning loader and a short line.
fn summarizing(ui: &mut egui::Ui, palette: &theme::Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        widgets::spinner(ui, palette.dim, 14.0, "Waiting for the local model");
        ui.label(
            egui::RichText::new("Summarizing…")
                .font(theme::regular(12.0))
                .color(palette.dim),
        );
    });
}

/// A failed request: the fixed error text and Retry.
fn summary_error(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    error: &str,
    retry: Action,
    actions: &mut Vec<Action>,
) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(error)
                .font(theme::regular(13.0))
                .color(palette.danger),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    let button = widgets::pill(ui, palette, Icon::Refresh, "Retry", false)
        .on_hover_text("Ask the model again");
    widgets::on_click(&button, actions, retry);
}

/// The summaries of a card, above its messages: one block for a chat, one
/// per thread (a line each) for a channel. Only for requests that exist, so
/// a card nobody summarized looks as before.
fn summary_blocks(ui: &mut egui::Ui, app: &App, card: &Card, actions: &mut Vec<Action>) {
    if !app.card_may_summarize(card) {
        return;
    }
    let palette = app.palette;
    let account = app.summary_account(card.account);
    for unit in crate::summary::units(card, &account) {
        let Some(entry) = app.summaries.get(&unit.key) else {
            continue;
        };
        egui::Frame::new()
            .fill(palette.surface_hover)
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(heading) = &unit.heading {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(heading)
                                .font(theme::semibold(12.0))
                                .color(palette.secondary),
                        )
                        .truncate(),
                    );
                    ui.add_space(4.0);
                }
                match &entry.state {
                    crate::summary::State::Pending => summarizing(ui, &palette),
                    crate::summary::State::Failed(error) => {
                        summary_error(ui, &palette, error, summarize_action(card), actions);
                    }
                    crate::summary::State::Done(text) => {
                        let stale = entry.stale(&unit.source.covers());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                            ui.label(
                                egui::RichText::new(format!("Summary · {}", entry.model))
                                    .font(theme::regular(12.0))
                                    .color(palette.dim),
                            );
                            if stale {
                                ui.label(
                                    egui::RichText::new("Older than the newest message")
                                        .font(theme::regular(12.0))
                                        .color(palette.warning),
                                );
                                let refresh =
                                    widgets::pill(ui, &palette, Icon::Refresh, "Refresh", false)
                                        .on_hover_text("Summarize again, with the newest messages");
                                widgets::on_click(&refresh, actions, summarize_action(card));
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&text.0)
                                    .font(theme::regular(13.0))
                                    .color(palette.text),
                            )
                            .wrap(),
                        );
                    }
                }
            });
        ui.add_space(8.0);
    }
}

/// The digest of Summarize all, above the cards: a heading with Dismiss,
/// then the wait, the error with Retry, or the lines. A line that names a
/// conversation selects its card (`jump`).
fn digest_block(
    ui: &mut egui::Ui,
    app: &App,
    actions: &mut Vec<Action>,
    jump: &mut Option<(usize, ConversationId)>,
) {
    use crate::summary::Stage;
    let Some(digest) = &app.summaries.digest else {
        return;
    };
    let palette = app.palette;
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.outline))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let title = match &digest.stage {
                    Stage::Done { model, .. } => format!("Digest · {model}"),
                    _ => "Digest".to_owned(),
                };
                ui.label(
                    egui::RichText::new(title)
                        .font(theme::semibold(15.0))
                        .color(palette.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let close =
                        action_button(ui, &palette, Icon::Close, "Dismiss", "Dismiss the digest");
                    widgets::on_click(&close, actions, Action::DismissDigest);
                });
            });
            ui.add_space(8.0);
            match &digest.stage {
                Stage::Collecting | Stage::Asking => summarizing(ui, &palette),
                Stage::Failed(error) => {
                    summary_error(ui, &palette, error, Action::SummarizeAll, actions);
                }
                Stage::Done { lines, .. } => {
                    for line in lines {
                        if line.heading {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(&line.text)
                                    .font(theme::semibold(13.0))
                                    .color(palette.dim),
                            );
                            continue;
                        }
                        let label = egui::Label::new(
                            egui::RichText::new(&line.text)
                                .font(theme::regular(13.0))
                                .color(palette.text),
                        )
                        .wrap();
                        match line.target.and_then(|i| digest.cards.get(i)) {
                            Some(card) => {
                                let response = ui
                                    .add(label.sense(Sense::click()))
                                    .on_hover_text("Show this conversation")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if response.clicked() {
                                    *jump = Some((
                                        card.target.account,
                                        card.target.conversation.clone(),
                                    ));
                                }
                            }
                            None => {
                                ui.add(label);
                            }
                        }
                        ui.add_space(2.0);
                    }
                }
            }
        });
    ui.add_space(10.0);
}

/// Scrolls the main pane to `card` when the sidebar asked for it.
fn scroll_if_asked(ui: &egui::Ui, app: &App, card: &Card, rect: egui::Rect, done: &mut bool) {
    if app.unread_view.scroll_to == Some((card.account, card.conversation.clone())) {
        // A jump, not a glide: nothing else in Chaat animates.
        ui.scroll_to_rect_animation(rect, Some(Align::TOP), egui::style::ScrollAnimation::none());
        *done = true;
    }
}

/// What Open does: the account switch when needed, then the conversation.
fn open_actions(card: &Card, active: usize) -> Vec<Action> {
    let mut actions = Vec::new();
    if card.account != active {
        actions.push(Action::SwitchAccount(card.account));
    }
    actions.push(card.open_action());
    actions
}

/// The first quick reactions on the card's newest message, the same ones and
/// order as the message hover bar. Reacting does not mark the chat read.
/// Called in a right-to-left row, so they are added last to first.
fn reaction_buttons(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    me: &str,
    actions: &mut Vec<Action>,
) {
    let Some(newest) = card.newest_message() else {
        return;
    };
    for (index, emoji) in QUICK_REACTIONS[..BAR_REACTIONS]
        .iter()
        .copied()
        .enumerate()
        .rev()
    {
        let on = newest
            .reactions
            .iter()
            .any(|r| r.emoji == emoji && r.users.iter().any(|u| u == me));
        let response = widgets::emoji_button(
            ui,
            palette,
            emoji,
            vec2(ACTION_SIZE, ACTION_SIZE),
            18.0,
            palette.text,
            on,
        )
        .on_hover_text(QUICK_REACTION_NAMES[index]);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, QUICK_REACTION_NAMES[index])
        });
        if response.clicked() {
            actions.push(Action::ForAccount(
                card.account,
                Box::new(Action::React {
                    conversation: card.conversation.clone(),
                    message: newest.id.clone(),
                    emoji: emoji.to_owned(),
                    on: !on,
                }),
            ));
        }
    }
}

/// The popup id of a card's Snooze menu (Z opens it).
fn snooze_menu_id(card: &Card) -> egui::Id {
    egui::Id::new(("unread-snooze", key(card)))
}

/// Snooze and its menu of times.
fn snooze_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    actions: &mut Vec<Action>,
) {
    let button = action_button(
        ui,
        palette,
        Icon::Clock,
        "Snooze",
        "Hide this card until later (Z)",
    );
    egui::Popup::menu(&button)
        .id(snooze_menu_id(card))
        .show(|ui| {
            ui.set_min_width(150.0);
            for option in SnoozeFor::ALL {
                if widgets::menu_item(ui, palette, Icon::Clock, option.label()) {
                    actions.push(Action::SnoozeCard {
                        account: card.account,
                        chat: chat_id(card).to_owned(),
                        until: option,
                    });
                }
            }
        });
}

/// The reply box: a one-line field (Enter sends, Esc closes) with Send and
/// Cancel. Whether to close it.
fn reply_box(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    reply: &mut ReplyBox,
    actions: &mut Vec<Action>,
) -> bool {
    let hint = if card.kind == CardKind::Channel {
        "Reply in thread"
    } else {
        "Reply"
    };
    let field = widgets::text_field(&mut reply.text, hint, theme::regular(13.0))
        .id(egui::Id::new(("unread-reply", key(card))));
    let response = ui.add(field);
    if std::mem::take(&mut reply.focus) {
        response.request_focus();
    }
    let ended = response.lost_focus();
    let enter = ended && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let escape = ended && ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut close = escape;
    let mut send = enter;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if widgets::pill(ui, palette, Icon::Send, "Send", true)
            .on_hover_text("Send the reply and mark this card read")
            .clicked()
        {
            send = true;
        }
        if widgets::pill(ui, palette, Icon::Close, "Cancel", false).clicked() {
            close = true;
        }
    });
    if send {
        if reply.text.trim().is_empty() {
            // Nothing to send: keep the box and the keyboard.
            reply.focus = true;
            return close;
        }
        actions.push(Action::ReplyFromCard {
            account: reply.account,
            conversation: reply.conversation.clone(),
            root: reply.root.clone(),
            text: std::mem::take(&mut reply.text),
        });
        return true;
    }
    close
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
        let text = tidy(&logic::summarize(&thread.root).headline());
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("{}: {text}", thread.root.author))
                    .font(theme::regular(12.0))
                    .color(palette.dim),
            )
            .truncate(),
        );
        ui.add_space(6.0);
    }
    let (posts, replies): (Vec<_>, Vec<_>) = new.into_iter().partition(|m| m.id == thread.root.id);
    message_rows(ui, palette, &posts, me, now, false);
    if !replies.is_empty() {
        // Replies sit under their post.
        ui.horizontal_top(|ui| {
            ui.add_space(10.0);
            ui.vertical(|ui| message_rows(ui, palette, &replies, me, now, false));
        });
    }
    ui.add_space(8.0);
}

/// Width of the time column in a 1:1 card.
const TIME_COLUMN: f32 = 44.0;
/// Gap between messages of one run, and between runs (the chat view's).
const RUN_GAP: f32 = 2.0;
const SENDER_GAP: f32 = 10.0;

/// The dimmed line above a chat card's unread messages: what came just
/// before, from the cache.
fn context_line(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    message: &crate::model::Message,
    one_on_one: bool,
) {
    let text = tidy(&logic::summarize(message).headline());
    let line = if one_on_one {
        text
    } else {
        format!("{}: {text}", message.author)
    };
    ui.horizontal(|ui| {
        if one_on_one {
            ui.add_space(TIME_COLUMN + 8.0);
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(line)
                    .font(theme::regular(12.0))
                    .color(palette.dim),
            )
            .truncate(),
        );
    });
}

/// The unread messages, one sender run under one header. In a 1:1 card the
/// title is the person, so a small time column replaces the sender.
fn message_rows(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    messages: &[&crate::model::Message],
    me: &str,
    now: crate::model::Millis,
    one_on_one: bool,
) {
    let bar_x = ui.max_rect().left() - 8.0;
    let mut previous: Option<&crate::model::Message> = None;
    for message in messages {
        let continued = previous.is_some_and(|p| logic::same_run(p, message));
        let flagged = message.mentions(me) || message.urgent || message.importance_high;
        let tag = flag_tag(palette, message, me);
        let (top, bottom);
        if one_on_one {
            if previous.is_some() {
                ui.add_space(6.0);
            }
            let day = crate::time::day_key(message.created);
            let new_day = previous.map_or(day != crate::time::day_key(now), |p| {
                crate::time::day_key(p.created) != day
            });
            if new_day {
                ui.label(
                    egui::RichText::new(crate::time::day_label(message.created, now))
                        .font(theme::regular(11.0))
                        .color(palette.dim),
                );
                ui.add_space(2.0);
            }
            let row = ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (cell, response) =
                    ui.allocate_exact_size(vec2(TIME_COLUMN, 18.0), Sense::hover());
                ui.painter().text(
                    cell.left_top() + vec2(0.0, 1.0),
                    egui::Align2::LEFT_TOP,
                    crate::time::clock(message.created),
                    theme::regular(12.0),
                    palette.dim,
                );
                response.on_hover_text(crate::time::full_label(message.created));
                ui.vertical(|ui| {
                    if let Some((text, color)) = tag {
                        ui.label(
                            egui::RichText::new(text)
                                .font(theme::semibold(11.0))
                                .color(color),
                        );
                    }
                    message_body(ui, palette, message);
                });
            });
            top = row.response.rect.top();
            bottom = row.response.rect.bottom();
        } else {
            if continued {
                ui.add_space(RUN_GAP);
            } else {
                if previous.is_some() {
                    ui.add_space(SENDER_GAP);
                }
                sender_header(ui, palette, message, tag, now);
            }
            top = ui.cursor().top();
            message_body(ui, palette, message);
            bottom = ui.cursor().top();
        }
        if flagged {
            // A thin bar at the card's left edge marks the message.
            let bar =
                egui::Rect::from_min_max(egui::pos2(bar_x, top), egui::pos2(bar_x + 2.0, bottom));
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
        previous = Some(message);
    }
}

/// The flag a message carries, with its color.
fn flag_tag(
    palette: &theme::Palette,
    message: &crate::model::Message,
    me: &str,
) -> Option<(&'static str, egui::Color32)> {
    if message.urgent {
        Some(("Urgent", palette.danger))
    } else if message.mentions(me) {
        Some(("Mentions you", palette.accent))
    } else if message.importance_high {
        Some(("Important", palette.warning))
    } else {
        None
    }
}

/// Sender, time and flag over a run of messages.
fn sender_header(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    message: &crate::model::Message,
    tag: Option<(&'static str, egui::Color32)>,
    now: crate::model::Millis,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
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
        if let Some((text, color)) = tag {
            ui.label(
                egui::RichText::new(text)
                    .font(theme::semibold(11.0))
                    .color(color),
            );
        }
    });
    ui.add_space(2.0);
}

/// One message's words, then a short line for each attachment.
fn message_body(ui: &mut egui::Ui, palette: &theme::Palette, message: &crate::model::Message) {
    let summary = logic::summarize(message);
    let text = tidy(&summary.text);
    let has_text = !text.is_empty();
    if has_text {
        ui.add(
            egui::Label::new(
                egui::RichText::new(text)
                    .font(theme::regular(13.0))
                    .color(palette.text),
            )
            .wrap(),
        );
    }
    for item in &summary.items {
        if has_text {
            ui.add_space(3.0);
        }
        item_line(ui, palette, item);
    }
}

/// An attachment as one short line: a file's type icon and name, a card's
/// title and first line, an "Image" chip, or a plain "Attachment".
fn item_line(ui: &mut egui::Ui, palette: &theme::Palette, item: &logic::Item) {
    use logic::Item;
    match item {
        Item::File(name) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(widgets::file_icon(palette, name, 16.0));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(name)
                            .font(theme::regular(13.0))
                            .color(palette.secondary),
                    )
                    .truncate(),
                );
            });
        }
        Item::Card { title, line } => {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(Icon::List.image(palette.dim, 16.0));
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tidy(title))
                                .font(theme::semibold(13.0))
                                .color(palette.text),
                        )
                        .truncate(),
                    );
                    if let Some(line) = line {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(tidy(line))
                                    .font(theme::regular(12.0))
                                    .color(palette.dim),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        }
        Item::Image => {
            egui::Frame::new()
                .fill(palette.surface_hover)
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add(Icon::Image.image(palette.dim, 14.0));
                        ui.label(
                            egui::RichText::new("Image")
                                .font(theme::regular(12.0))
                                .color(palette.secondary),
                        );
                    });
                });
        }
        Item::Forwarded | Item::Other => {
            let (icon, label) = if *item == Item::Forwarded {
                (Icon::Reply, "Forwarded message")
            } else {
                (Icon::Paperclip, "Attachment")
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(icon.image(palette.dim, 14.0));
                ui.label(
                    egui::RichText::new(label)
                        .font(theme::regular(13.0))
                        .color(palette.dim),
                );
            });
        }
    }
}

/// Avatar or kind icon, title, account mark, how many are new and when.
/// Clicking the row opens the conversation (whether it did).
fn card_header(
    ui: &mut egui::Ui,
    app: &App,
    card: &Card,
    look: Option<&crate::account_look::Look>,
    now: crate::model::Millis,
) -> bool {
    let palette = &app.palette;
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADER_AVATAR), Sense::click());
    let hint = if card.kind == CardKind::Channel {
        "Open the channel"
    } else {
        "Open the chat"
    };
    let response = response
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Open"));
    let avatar_rect = egui::Rect::from_min_size(row.min, egui::Vec2::splat(HEADER_AVATAR));
    let mut clicked = response.clicked();
    clicked |= card_avatar(ui, app, card, avatar_rect);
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
    let mut left = avatar_rect.right() + 10.0;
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
    clicked
}

/// Side of the avatar or icon tile in a card's header.
const HEADER_AVATAR: f32 = 32.0;

/// The header's picture, drawn like the chat list's: a 1:1 chat's person
/// (photo or initials), a group's initials, or an icon tile for a meeting
/// or channel. Whether the avatar was clicked.
fn card_avatar(ui: &mut egui::Ui, app: &App, card: &Card, rect: egui::Rect) -> bool {
    let palette = &app.palette;
    let chat = match (&card.conversation, card.kind) {
        (ConversationId::Chat(id), CardKind::Chat(_)) => app
            .accounts
            .get(card.account)
            .and_then(|a| a.chats.iter().find(|c| &c.id == id)),
        _ => None,
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    match card.kind {
        CardKind::Chat(ChatKind::OneOnOne) => {
            let me = app.accounts.get(card.account).map_or("", |a| a.me());
            let peer = chat.and_then(|c| c.face(me));
            let user = peer.map(|p| p.user_id.as_str());
            let name = peer.map_or(card.title.as_str(), |p| p.display_name.as_str());
            if card.account != app.active {
                widgets::avatar_in(
                    &mut child,
                    app,
                    card.account,
                    user,
                    name,
                    HEADER_AVATAR,
                    true,
                )
            } else {
                widgets::avatar(&mut child, app, user, name, HEADER_AVATAR, true)
            }
            .clicked()
        }
        CardKind::Chat(ChatKind::Group) => {
            widgets::avatar(&mut child, app, None, &card.title, HEADER_AVATAR, false).clicked()
        }
        CardKind::Chat(ChatKind::Meeting) | CardKind::Channel => {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(10), palette.surface_active);
            kind_icon(card.kind).image(palette.accent, 18.0).paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(18.0)),
            );
            false
        }
    }
}

/// Keys of the Unread section: J and K move the selection, Space marks the
/// selected card read and moves on, R replies, O opens, S summarizes, Z
/// snoozes, U undoes
/// the last Mark read. Only while the section shows and no text field has the
/// keyboard.
pub fn keys(app: &mut App, ctx: &egui::Context) {
    if app.section != Section::Unread
        || !app.shows_workspace()
        || app.overlay.is_some()
        || app.settings_page.is_some()
        || ctx.text_edit_focused()
    {
        return;
    }
    let pressed = |key: egui::Key| {
        ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key))
    };
    let (j, k, space, r, o, z, u, s) = (
        pressed(egui::Key::J),
        pressed(egui::Key::K),
        pressed(egui::Key::Space),
        pressed(egui::Key::R),
        pressed(egui::Key::O),
        pressed(egui::Key::Z),
        pressed(egui::Key::U),
        pressed(egui::Key::S),
    );
    if !(j || k || space || r || o || z || u || s) {
        return;
    }
    if u {
        app.actions.push(Action::UndoUnreadRead);
    }
    let (loud, muted) = shown(app);
    let mut order = loud;
    if app.unread_view.muted_open {
        order.extend(muted);
    }
    let here = app
        .unread_view
        .selected
        .as_ref()
        .and_then(|(account, conversation)| {
            order
                .iter()
                .position(|c| c.account == *account && c.conversation == *conversation)
        });
    let select = |app: &mut App, card: &Card| {
        let pick = Some((card.account, card.conversation.clone()));
        app.unread_view.selected = pick.clone();
        app.unread_view.scroll_to = pick;
    };
    if j || k {
        let next = match (here, j) {
            (None, _) => Some(0),
            (Some(at), true) => Some((at + 1).min(order.len().saturating_sub(1))),
            (Some(at), false) => Some(at.saturating_sub(1)),
        };
        if let Some(card) = next.and_then(|at| order.get(at)) {
            select(app, card);
        }
    }
    let Some(card) = here.and_then(|at| order.get(at)) else {
        return;
    };
    let snoozed = app.unread_view.snoozed;
    let read = app
        .unread_view
        .read
        .contains(&(card.account, card.id().to_owned()));
    if o {
        let active = app.active;
        app.actions.extend(open_actions(card, active));
    }
    if snoozed {
        return;
    }
    if space {
        if !read {
            app.actions.push(Action::MarkUnreadCardRead {
                account: card.account,
                chat: card.id().to_owned(),
            });
        }
        if let Some(next) = order.get(here.unwrap_or(0) + 1) {
            select(app, next);
        }
    }
    if r && !read
        && let Some(root) = card.reply_root()
    {
        app.unread_view.reply = Some(ReplyBox {
            account: card.account,
            conversation: card.conversation.clone(),
            root,
            text: String::new(),
            focus: true,
        });
        app.unread_view.scroll_to = Some((card.account, card.conversation.clone()));
    }
    if s && !read && app.card_needs_summary(card) {
        app.actions.push(summarize_action(card));
        app.unread_view.scroll_to = Some((card.account, card.conversation.clone()));
    }
    if z && !read {
        egui::Popup::open_id(ctx, snooze_menu_id(card));
        app.unread_view.scroll_to = Some((card.account, card.conversation.clone()));
    }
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
