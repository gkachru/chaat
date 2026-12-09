//! The chat list: a filter field and a virtualized list (only the rows on
//! screen are laid out, however many chats there are).

use egui::{CornerRadius, Margin, Sense, vec2};

use super::widgets;
use crate::app::App;
use crate::model::{Action, Chat, ChatKind, ConversationId};
use crate::theme::{self, Icon};

use crate::app::chat_filter::Row;

/// The height of a Pinned or Recent heading.
const HEADING_HEIGHT: f32 = 28.0;
/// The tallest item, so an item whose top is this far above the viewport is
/// surely off screen.
const ROW_HEIGHT_MAX: f32 = theme::ROW_HEIGHT;

/// One entry of the chat list: a section heading or a chat row.
enum Item {
    Heading(&'static str),
    Chat(Row),
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            Item::Heading(_) => HEADING_HEIGHT,
            Item::Chat(_) => theme::ROW_HEIGHT,
        }
    }
}

/// A section heading, aligned with the row text inset.
fn heading(ui: &mut egui::Ui, palette: &crate::theme::Palette, text: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEADING_HEIGHT), Sense::hover());
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Max)),
    );
    widgets::section_label(&mut child, palette, text);
}

/// What the empty list says when the kind chips leave nothing to show.
fn kind_label(groups: bool, meetings: bool) -> &'static str {
    match (groups, meetings) {
        (true, true) => "group or meeting chats",
        (true, false) => "group chats",
        _ => "meeting chats",
    }
}

/// An action for account `j`, wrapped when `j` is not the active account.
fn for_account(active: usize, j: usize, action: Action) -> Action {
    if j == active {
        action
    } else {
        Action::ForAccount(j, Box::new(action))
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let unified = app.unified_view();
    let active = app.active;
    // Names Graph left out of system events in previews, asked for once.
    let unknown: Vec<String> = app
        .chats
        .iter()
        .filter_map(|chat| chat.preview.as_ref()?.membership.as_ref())
        .flat_map(|m| m.unnamed())
        .filter(|id| app.needs_name(id))
        .map(str::to_owned)
        .collect();
    if !unknown.is_empty() {
        app.actions.push(Action::LookUpNames(unknown));
    }
    // The filter in use: the unified one, or the active account's own. Held
    // as copies and written back, so either source binds to the same widgets.
    let (mut text, mut unread_only, mut groups_only, mut meetings_only, mut hidden_only) =
        if unified {
            let f = &app.unified_filter;
            (
                f.text.clone(),
                f.unread_only,
                f.groups_only,
                f.meetings_only,
                f.hidden_only,
            )
        } else {
            (
                app.chat_filter.clone(),
                app.unread_only,
                app.groups_only,
                app.meetings_only,
                app.hidden_only,
            )
        };
    let any_hidden = if unified {
        app.accounts
            .iter()
            .any(|a| a.chats.iter().any(|chat| chat.hidden))
    } else {
        app.chats.iter().any(|chat| chat.hidden)
    };
    egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            let field = widgets::text_field(&mut text, "Filter chats", theme::regular(13.0));
            let response = ui.add(field);
            if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                text.clear();
            }
            ui.add_space(8.0);
            // Wrapped, so the chips never widen the sidebar past its set
            // width (four chips do not fit in one row at the default 300).
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if widgets::chip(ui, &palette, "Unread", unread_only)
                    .on_hover_text("Show only chats with unread messages")
                    .clicked()
                {
                    unread_only = !unread_only;
                }
                if widgets::chip(ui, &palette, "Groups", groups_only)
                    .on_hover_text("Show group chats")
                    .clicked()
                {
                    groups_only = !groups_only;
                }
                if widgets::chip(ui, &palette, "Meetings", meetings_only)
                    .on_hover_text("Show meeting chats")
                    .clicked()
                {
                    meetings_only = !meetings_only;
                }
                // Rarely needed, so an icon after the kind chips, and only
                // while there is something hidden (or the filter is on, so it
                // can be turned off). All four then fit one row.
                if (hidden_only || any_hidden)
                    && widgets::icon_chip(ui, &palette, Icon::EyeOff, hidden_only)
                        .on_hover_text("Hidden chats")
                        .clicked()
                {
                    hidden_only = !hidden_only;
                }
            });
        });
    if unified {
        let f = &mut app.unified_filter;
        f.text = text.clone();
        f.unread_only = unread_only;
        f.groups_only = groups_only;
        f.meetings_only = meetings_only;
        f.hidden_only = hidden_only;
    } else {
        app.chat_filter = text.clone();
        app.unread_only = unread_only;
        app.groups_only = groups_only;
        app.meetings_only = meetings_only;
        app.hidden_only = hidden_only;
    }
    ui.add_space(8.0);

    // (account, chat index into that account's chats, other accounts that
    // hold the same chat; only Unified rows merge).
    let visible: Vec<Row> = if unified {
        crate::app::chat_filter::unified_merged_rows(app)
    } else {
        let me = app.me().to_owned();
        app.chats
            .iter()
            .enumerate()
            .filter(|(_, chat)| crate::app::chat_filter::listed(app, chat, &me))
            .map(|(index, _)| (active, index, Vec::new()))
            .collect()
    };
    if visible.is_empty() {
        let no_chats = if unified {
            app.accounts.iter().all(|a| a.chats.is_empty())
        } else {
            app.chats.is_empty()
        };
        let by_kind = groups_only || meetings_only;
        let kind = kind_label(groups_only, meetings_only);
        let kind_text;
        let (title, body) = if !no_chats && !text.trim().is_empty() {
            ("No matches", "No chat or person matches the filter.")
        } else if !no_chats && hidden_only {
            ("No hidden chats", "Chats you hide show up here.")
        } else if !no_chats && unread_only {
            if by_kind {
                kind_text = format!("No {kind} have unread messages.");
                ("All caught up", kind_text.as_str())
            } else {
                ("All caught up", "No chats have unread messages.")
            }
        } else if !no_chats && by_kind {
            kind_text = format!("You have no {kind} yet.");
            ("Nothing to show", kind_text.as_str())
        } else if no_chats {
            if app.loading.contains(&crate::sync::Resource::Chats) {
                (
                    "Loading chats…",
                    "Your chats appear here as soon as Microsoft answers.",
                )
            } else {
                ("No chats yet", "Chats you start in Teams show up here.")
            }
        } else {
            ("No matches", "No chat or person matches the filter.")
        };
        widgets::empty_state(ui, &palette, Icon::Chat, title, body);
        return;
    }
    let now = crate::time::now();
    let looks: Vec<crate::account_look::Look> = if unified {
        (0..app.accounts.len())
            .map(|i| app.account_look(i))
            .collect()
    } else {
        Vec::new()
    };
    // Pinned chats lead, under a Pinned heading; the rest follow under
    // Recent, a heading shown only when something is pinned.
    let (pinned, rest) = crate::app::chat_filter::split_pinned(app, visible, hidden_only);
    let mut items: Vec<Item> = Vec::with_capacity(pinned.len() + rest.len() + 2);
    if !pinned.is_empty() {
        items.push(Item::Heading("Pinned"));
        items.extend(pinned.into_iter().map(Item::Chat));
        if !rest.is_empty() {
            items.push(Item::Heading("Recent"));
        }
    }
    items.extend(rest.into_iter().map(Item::Chat));
    let spacing = ui.spacing().item_spacing.y;
    // Each item's top, so only the items on screen are laid out.
    let mut tops = Vec::with_capacity(items.len() + 1);
    let mut y = 0.0;
    for item in &items {
        tops.push(y);
        y += item.height() + spacing;
    }
    let total = (y - spacing).max(0.0);
    let mut actions = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt("chat-list")
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            ui.set_height(total);
            let first = tops
                .partition_point(|&top| top + ROW_HEIGHT_MAX < viewport.min.y)
                .min(items.len());
            let last = tops.partition_point(|&top| top <= viewport.max.y);
            let Some(&first_top) = tops.get(first) else {
                return;
            };
            let rect = egui::Rect::from_x_y_ranges(
                ui.max_rect().x_range(),
                ui.max_rect().top() + first_top..=ui.max_rect().top() + total,
            );
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let ui = &mut ui;
            ui.skip_ahead_auto_ids(first);
            for item in &items[first..last.max(first)] {
                let (j, k, others) = match item {
                    Item::Heading(text) => {
                        heading(ui, &palette, text);
                        continue;
                    }
                    Item::Chat(row) => row,
                };
                let (j, k) = (*j, *k);
                let acct = &app.accounts[j];
                let chat = &acct.chats[k];
                let me = acct.me();
                // A merged row is unread when any copy is.
                let unread = chat.is_unread(me)
                    || others.iter().any(|&o| {
                        let other = &app.accounts[o];
                        other
                            .chats
                            .iter()
                            .any(|c| c.id == chat.id && c.is_unread(other.me()))
                    });
                // The primary's mark first, then the other copies'.
                let marks: Vec<&crate::account_look::Look> = std::iter::once(j)
                    .chain(others.iter().copied())
                    .filter_map(|a| looks.get(a))
                    .collect();
                let response = row(ui, app, acct, chat, me, now, j, &marks, unread);
                response.context_menu(|ui| {
                    let mut local = Vec::new();
                    let pinned = app.settings.pinned_chats.contains(&chat.id);
                    let never = !app
                        .settings
                        .llm
                        .may_summarize(acct.id.as_deref().unwrap_or_default(), &chat.id);
                    menu(ui, app, chat, me, (unread, pinned, never), &mut local);
                    // Every copy gets the action, so read marks stay per account.
                    for a in local {
                        actions.push(for_account(active, j, a.clone()));
                        actions.extend(others.iter().map(|&o| for_account(active, o, a.clone())));
                    }
                });
                if response.clicked() {
                    if others.is_empty() {
                        if j != active {
                            actions.push(Action::SwitchAccount(j));
                        }
                        actions.push(Action::OpenConversation(ConversationId::Chat(
                            chat.id.clone(),
                        )));
                    } else {
                        actions.push(Action::OpenSharedChat(j, chat.id.clone()));
                    }
                }
            }
        });
    widgets::request_account_photos(app, ui.ctx());
    app.actions.extend(actions);
}

/// The right-click menu of a chat row. `state` is whether the chat is
/// unread, pinned, and on the "Never summarize" list.
fn menu(
    ui: &mut egui::Ui,
    app: &App,
    chat: &Chat,
    me: &str,
    state: (bool, bool, bool),
    actions: &mut Vec<Action>,
) {
    let (unread, pinned, never) = state;
    // A fixed width: a context menu offers the whole window as room.
    ui.set_width(240.0);
    let palette = &app.palette;
    let id = chat.id.clone();
    let label = if pinned { "Unpin" } else { "Pin" };
    if widgets::menu_item(ui, palette, Icon::Pin, label) {
        actions.push(Action::PinChat(id.clone(), !pinned));
        ui.close();
    }
    if !chat.is_notes() {
        let (icon, label, action) = if chat.hidden {
            (Icon::Eye, "Unhide", Action::UnhideChat(id.clone()))
        } else {
            (Icon::EyeOff, "Hide", Action::HideChat(id.clone()))
        };
        if widgets::menu_item(ui, palette, icon, label) {
            actions.push(action);
            ui.close();
        }
    }
    let (icon, label, action) = if unread {
        (Icon::Check, "Mark as read", Action::MarkChatRead(id))
    } else {
        (Icon::Chat, "Mark as unread", Action::MarkChatUnread(id))
    };
    if widgets::menu_item(ui, palette, icon, label) {
        actions.push(action);
        ui.close();
    }
    let muted = is_muted(app, chat);
    let (icon, label) = widgets::mute_item_look(muted);
    if widgets::menu_item(ui, palette, icon, label) {
        actions.push(Action::MuteChat(chat.id.clone(), !muted));
        ui.close();
    }
    let (icon, label) = widgets::summaries_item_look(never);
    if widgets::menu_item(ui, palette, icon, label) {
        actions.push(Action::NeverSummarize {
            conversation: chat.id.clone(),
            never: !never,
        });
        ui.close();
    }
    if chat.kind == ChatKind::OneOnOne
        && matches!(app.push, crate::realtime::PushStatus::Live)
        && let Some(peer) = chat.face(me)
    {
        {
            let following = app
                .settings
                .notify
                .follow_available
                .contains_key(&peer.user_id);
            let (icon, label) = if following {
                (Icon::BellOff, "Stop notifying when available")
            } else {
                (Icon::Bell, "Notify when available")
            };
            if widgets::menu_item(ui, palette, icon, label) {
                actions.push(Action::FollowAvailable {
                    user: peer.user_id.clone(),
                    name: peer.display_name.clone(),
                    on: !following,
                });
                ui.close();
            }
        }
    }
}

fn is_muted(app: &App, chat: &Chat) -> bool {
    app.settings.notify.muted_chats.contains(&chat.id)
}

#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut egui::Ui,
    app: &App,
    acct: &crate::app::Account,
    chat: &Chat,
    me: &str,
    now: i64,
    j: usize,
    marks: &[&crate::account_look::Look],
    unread: bool,
) -> egui::Response {
    let palette = &app.palette;
    // Only the active account has an open conversation.
    let foreign = j != app.active;
    let selected = !foreign && app.open.as_ref() == Some(&ConversationId::Chat(chat.id.clone()));
    let (response, inner) =
        widgets::list_row(ui, palette, theme::ROW_HEIGHT, selected, Sense::click());
    if !ui.is_rect_visible(response.rect) {
        return response;
    }
    let (secondary, dim) = palette.row_text(selected);
    let title = chat.title(me);
    let avatar_rect =
        egui::Rect::from_min_size(inner.left_top() + vec2(8.0, 9.0), egui::Vec2::splat(38.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(avatar_rect));
    match chat.kind {
        ChatKind::OneOnOne => {
            let peer = chat.face(me);
            let user = peer.map(|p| p.user_id.as_str());
            let name = peer.map_or(title.as_str(), |p| p.display_name.as_str());
            // The active account's photos load as everywhere else; other
            // accounts' load through `request_account_photos`.
            if foreign {
                widgets::avatar_in(&mut child, app, j, user, name, 38.0, true);
            } else {
                widgets::avatar(&mut child, app, user, name, 38.0, true);
            }
        }
        ChatKind::Group => {
            widgets::avatar(&mut child, app, None, &title, 38.0, false);
        }
        ChatKind::Meeting => {
            child.painter().rect_filled(
                avatar_rect,
                CornerRadius::same(10),
                palette.surface_active,
            );
            Icon::Calendar.image(palette.accent, 18.0).paint_at(
                &child,
                egui::Rect::from_center_size(avatar_rect.center(), egui::Vec2::splat(18.0)),
            );
        }
    }

    // Side by side along the avatar's bottom edge, the first at the corner.
    let size = 14.0;
    for (n, look) in marks.iter().enumerate() {
        let mark_rect = egui::Rect::from_min_size(
            avatar_rect.right_bottom() - vec2(size - 2.0 + n as f32 * (size - 2.0), size - 2.0),
            egui::Vec2::splat(size),
        );
        widgets::paint_account_mark(ui, look, mark_rect);
    }

    let text_left = avatar_rect.right() + 10.0;
    let time = chat
        .preview
        .as_ref()
        .map(|p| crate::time::short_label(p.at, now))
        .unwrap_or_default();
    let time_galley = ui.ctx().fonts_mut(|f| {
        f.layout_no_wrap(
            time,
            if unread {
                theme::semibold(12.0)
            } else {
                theme::regular(12.0)
            },
            if unread { palette.accent } else { dim },
        )
    });
    let time_pos = egui::pos2(
        inner.right() - 10.0 - time_galley.size().x,
        inner.top() + 12.0,
    );
    let title_width = (time_pos.x - text_left - 8.0).max(20.0);
    let title_galley = widgets::elided(
        ui,
        &title,
        if unread {
            theme::bold(14.0)
        } else {
            theme::medium(14.0)
        },
        palette.text,
        title_width,
    );
    ui.painter().galley(
        egui::pos2(text_left, inner.top() + 10.0),
        title_galley,
        palette.text,
    );
    ui.painter().galley(time_pos, time_galley, dim);

    // A system event reads in italics, with names but no author.
    let system = chat.preview.as_ref().is_some_and(|p| p.system);
    let preview = chat.preview.as_ref().map(|p| {
        if p.system {
            return p
                .membership
                .as_ref()
                .map_or_else(|| p.text.clone(), |m| m.describe(|id| acct.person_name(id)));
        }
        let who = match (&p.author_id, &p.author) {
            (Some(id), _) if id == me => Some("You".to_owned()),
            (_, Some(author)) if chat.kind != ChatKind::OneOnOne => Some(
                author
                    .split_whitespace()
                    .next()
                    .unwrap_or(author)
                    .to_owned(),
            ),
            _ => None,
        };
        match who {
            Some(who) => format!("{who}: {}", p.text),
            None => p.text.clone(),
        }
    });
    let muted = is_muted(app, chat);
    let conversation = ConversationId::Chat(chat.id.clone());
    let agents = acct
        .id
        .as_deref()
        .is_some_and(|account| app.agent_proposals.has_pending(account, &conversation));
    let preview_width = (inner.right()
        - text_left
        - if unread || muted { 28.0 } else { 10.0 }
        - if agents { 16.0 } else { 0.0 })
    .max(20.0);
    // An unsent draft stands in for the last message, except in the chat
    // that is open.
    let draft = (!selected).then(|| draft_preview(acct, &chat.id)).flatten();
    // Someone typing is live, so it comes before a draft and the last message.
    let typers: Vec<String> = app
        .typing_names_in(j, &chat.id)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    let preview_galley = match &draft {
        _ if !typers.is_empty() => elided_styled(
            ui,
            &crate::typing::preview_label(&typers, chat.kind == ChatKind::OneOnOne),
            theme::regular(13.0),
            palette.accent,
            preview_width,
            true,
        ),
        Some(text) => draft_galley(ui, text, palette, preview_width),
        None => elided_styled(
            ui,
            preview.as_deref().unwrap_or(""),
            theme::regular(13.0),
            if unread { palette.text } else { secondary },
            preview_width,
            system,
        ),
    };
    ui.painter().galley(
        egui::pos2(text_left, inner.top() + 31.0),
        preview_galley,
        secondary,
    );
    if unread {
        ui.painter().circle_filled(
            egui::pos2(inner.right() - 16.0, inner.top() + 39.0),
            4.5,
            palette.accent,
        );
    } else if muted {
        Icon::BellOff.image(dim, 14.0).paint_at(
            ui,
            egui::Rect::from_center_size(
                egui::pos2(inner.right() - 16.0, inner.top() + 39.0),
                egui::Vec2::splat(14.0),
            ),
        );
    }
    if agents {
        // A ring, so it never reads as the solid unread dot.
        let x = inner.right() - if unread { 30.0 } else { 16.0 };
        ui.painter().circle_stroke(
            egui::pos2(x, inner.top() + 39.0),
            4.0,
            egui::Stroke::new(1.5, palette.accent),
        );
        return response
            .on_hover_text("An agent proposed something here")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// `App::draft_preview` for any account: the draft's text on one line.
fn draft_preview(acct: &crate::app::Account, chat: &str) -> Option<String> {
    let draft = acct.drafts.get(&ConversationId::Chat(chat.to_owned()))?;
    let text = draft.text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then(|| text.chars().take(140).collect())
}

/// The preview line of a chat with an unsent draft: "Draft: " in the accent
/// color, then the text, cut to `width`.
fn draft_galley(
    ui: &egui::Ui,
    text: &str,
    palette: &crate::theme::Palette,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = draft_job(text, palette);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

fn draft_job(text: &str, palette: &crate::theme::Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "Draft: ",
        0.0,
        egui::TextFormat::simple(theme::regular(13.0), palette.accent),
    );
    job.append(
        &text.replace('\n', " "),
        0.0,
        egui::TextFormat::simple(theme::regular(13.0), palette.secondary),
    );
    job
}

/// `elided`, optionally in italics (system events in the chat list).
pub(super) fn elided_styled(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    width: f32,
    italics: bool,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.replace('\n', " "),
        egui::TextFormat {
            font_id: font,
            color,
            italics,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_line_leads_with_an_accent_prefix() {
        let palette = crate::theme::Palette::dark();
        let job = draft_job(
            "see you
later",
            &palette,
        );
        assert_eq!(job.text, "Draft: see you later");
        assert_eq!(job.sections.len(), 2);
        assert_eq!(job.sections[0].format.color, palette.accent);
        assert_eq!(job.sections[1].format.color, palette.secondary);
        assert_eq!(
            &job.text[job.sections[0].byte_range.start.0..job.sections[0].byte_range.end.0],
            "Draft: "
        );
    }
}
