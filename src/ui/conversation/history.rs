//! The virtualized message history and its dividers.

use super::composer::channel_consent;
use super::message::{Placement, hover_toolbar, message_row};
use super::recording::hidden_recording_events;
use super::thread::thread_card;
use super::*;
use std::collections::HashSet;

/// A guess at a row's height before it is laid out.
/// The most frames an opening chat stays invisible while it settles at the
/// end: about 100 ms at 60 frames a second.
const SETTLE_FRAMES: u8 = 6;

fn estimate(message: &Message, width: f32, grouped: bool) -> f32 {
    let chars = message.body.to_plain().chars().count() as f32;
    let per_line = (bubble_widths(width).1 / 7.2).max(20.0);
    let lines = (chars / per_line).ceil().max(1.0)
        + message.body.blocks.len().saturating_sub(1) as f32 * 0.4;
    let mut height = lines * 20.0 + 18.0;
    if !grouped {
        height += HEADER + 10.0;
    }
    if !message.reactions.is_empty() {
        height += 34.0;
    }
    if message.quote().is_some() {
        height += 54.0;
    }
    if let Some(forwarded) = &message.forwarded {
        let chars = forwarded.body.to_plain().chars().count() as f32;
        height += 22.0 + (chars / per_line).ceil().max(1.0) * 20.0;
        height += forwarded.body.images().count() as f32 * 180.0;
    }
    height += message.body.images().count() as f32 * 180.0;
    for attachment in &message.attachments {
        if attachment.kind == AttachmentKind::Card {
            height += match attachment.content.as_deref().and_then(crate::cards::parse) {
                Some(card) => {
                    40.0 + 24.0 * card.body.len() as f32 + 32.0 * card.actions.len() as f32
                }
                None => 24.0,
            };
        }
    }
    height
}

pub(super) fn history(app: &mut App, ui: &mut egui::Ui, conversation: &ConversationId) {
    let palette = app.palette;
    let channel = conversation.is_channel();
    let empty = app
        .conversation(conversation)
        .is_none_or(|c| c.messages.is_empty());
    if empty {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if channel && matches!(app.channel_access, Access::NeedsConsent | Access::Forbidden) {
                channel_consent(app, ui, conversation);
            } else if app
                .loading
                .contains(&crate::sync::Resource::Messages(conversation.clone()))
            {
                widgets::empty_state(ui, &palette, Icon::Loader, "Loading messages…", "");
            } else {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::Chat,
                    "No messages yet",
                    "Say hello below.",
                );
            }
        });
        return;
    }
    let me = app.me().to_owned();
    let now = crate::time::now();
    let mut actions: Vec<Action> = Vec::new();
    // A chat that was not drawn last frame is opening. Its first frames
    // start at the top and settle (at the end, or at a jumped-to message)
    // as rows get measured; they stay invisible until the view stops
    // moving, so the chat appears once, where it will stay.
    let key = conversation.key();
    let frame = ui.ctx().cumulative_frame_nr();
    let shown_id = egui::Id::new("chaat-history-shown");
    let opening = ui
        .ctx()
        .data(|d| d.get_temp::<(String, u64)>(shown_id))
        .is_none_or(|(shown, at)| shown != key || at + 1 < frame);
    ui.ctx()
        .data_mut(|d| d.insert_temp(shown_id, (key.clone(), frame)));
    let mut jump = app.jump_to.take();
    // Opening at the newest message (a notification, usually) is opening
    // at the end: centering it would cut off the bottom of the chat.
    if opening
        && jump.is_some()
        && jump.as_ref()
            == app
                .conversations
                .get(conversation)
                .and_then(|view| view.messages.last())
                .map(|m| &m.id)
    {
        jump = None;
        app.scroll_to_end = app.scroll_to_end.max(4);
    }
    // A jump to a loaded message wins over the end-scroll of an opening.
    if jump.as_ref().is_some_and(|id| {
        app.conversations
            .get(conversation)
            .is_some_and(|view| view.messages.iter().any(|m| &m.id == id))
    }) {
        app.scroll_to_end = 0;
    }
    let hover_id = egui::Id::new(("chaat-hover-row", conversation.key()));
    let previous_hover: Option<(String, egui::Rect)> = ui.ctx().data(|d| d.get_temp(hover_id));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let menu_id = egui::Id::new(("chaat-message-menu", conversation.key()));
    let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id)
        || egui::Popup::is_id_open(ui.ctx(), menu_id.with("react-popup"));
    let mut hovered: Option<(usize, egui::Rect, egui::Rect, bool)> = None;
    let scroll_to_end = app.scroll_to_end > 0;
    app.scroll_to_end = app.scroll_to_end.saturating_sub(1);

    let ticks = super::message::shows_ticks(app, conversation);
    let typing_room = super::typing_line::has_room(app, conversation);
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let Some(view) = app.conversations.get_mut(conversation) else {
            return;
        };
        let more = view.more;
        let mut restore = std::mem::take(&mut view.restore_history_anchor)
            .then(|| view.history_anchor.clone())
            .flatten();
        let previous_anchor = view.history_anchor.clone();
        let at_end_id = egui::Id::new(("chaat-history-at-end", conversation.key()));
        let at_end = ui.ctx().data(|d| d.get_temp(at_end_id)).unwrap_or(true);
        // A chat that was not drawn last frame is opening. Its first frames
        // start at the top and settle at the end as rows get measured; keep
        // them invisible until the view stops moving, so the chat appears
        // once, where it will stay.
        let settle_id = egui::Id::new(("chaat-history-settle", key.as_str()));
        // Not only while the end-scroll runs: a chat's messages often
        // arrive from the disk cache a few frames after the click.
        // An opening at the end draws its first frame at the end (below);
        // one that jumps to a message is hidden until it settles there.
        let open_at_end = opening && jump.is_none();
        if opening && jump.is_some() {
            ui.ctx().data_mut(|d| d.insert_temp(settle_id, 0u8));
        }
        let settling: Option<u8> = ui.ctx().data(|d| d.get_temp(settle_id));
        // Read before the ScrollArea, which consumes the scroll delta.
        let person_scrolled = ui.input(|i| {
            i.smooth_scroll_delta.y != 0.0
                || i.pointer.any_down()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::PageUp
                                | egui::Key::PageDown
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Home
                                | egui::Key::End,
                            pressed: true,
                            ..
                        }
                    )
                })
        });
        let jumped_id = egui::Id::new(("chaat-history-jumped", key.as_str()));
        let time = ui.input(|i| i.time);
        let jumping = jump.is_some()
            || ui
                .ctx()
                .data(|d| d.get_temp::<f64>(jumped_id))
                .is_some_and(|at| time - at < 0.5);
        let mut anchor = None;
        let mut heights = std::mem::take(&mut view.heights);
        let mut layout = std::mem::take(&mut view.layout);
        let expanded = view.expanded.clone();
        let divider = if channel {
            None
        } else {
            view.place_divider(&me)
        };
        let messages = std::mem::take(&mut view.messages);
        let app_ro: &App = app;
        // Opening a conversation shows its newest messages; from then on egui
        // keeps the view at the end while it is there.
        // Where this frame's shapes start, to move the history's rows
        // after the fact in an opening frame.
        let layer = ui.layer_id();
        let first_shape = ui.ctx().graphics(|g| {
            g.get(layer)
                .map_or(egui::layers::ShapeIdx(0), |list| list.next_idx())
        });
        let mut drawn_offset = 0.0;
        let mut last_shape = first_shape;
        let mut view_clip = egui::Rect::NOTHING;
        let output = egui::ScrollArea::vertical()
            .id_salt(("history", conversation.key()))
            .auto_shrink([false, false])
            .stick_to_bottom(jump.is_none())
            .show(ui, |ui| {
                if settling.is_some() {
                    ui.multiply_opacity(0.0);
                }
                let clip = ui.clip_rect();
                // The offset these rows are drawn at.
                drawn_offset = clip.top() - ui.max_rect().top();
                view_clip = clip;
                // Rows outside the clip are not painted, and an opening
                // frame paints the end rows before moving them into view.
                if open_at_end {
                    ui.set_clip_rect(clip.expand2(vec2(0.0, 1.0e6)));
                }
                let scroll_spacing = ui.spacing().item_spacing.y;
                let margin = (clip.height() * 2.0).max(600.0);
                Frame::new()
                    .inner_margin(Margin {
                        left: 16,
                        // Read ticks take part of this margin's place,
                        // clear of the scroll bar (14 points when pointed at).
                        right: if ticks { 14 } else { 20 },
                        top: 12,
                        // The typing line floats here, over the history.
                        bottom: if typing_room {
                            super::typing_line::ROOM
                        } else {
                            12
                        },
                    })
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // A new width measures every row again, and the
                        // estimates above the view would move it. Away
                        // from the end, keep the first visible row where
                        // it was; at the end, egui keeps the end.
                        if restore.is_none()
                            && !at_end
                            && layout.resized(width, theme::font_revision(ui.ctx()))
                        {
                            restore = previous_anchor.clone();
                        }
                        // Where the first visible row sits in the content,
                        // independent of scrolling: when it moves, rows
                        // above it changed height.
                        let content_top = ui.cursor().top();
                        let anchor_y_id =
                            egui::Id::new(("chaat-history-anchor-y", conversation.key()));
                        let previous_y: Option<(String, f32)> =
                            ui.ctx().data(|d| d.get_temp(anchor_y_id));
                        let mut anchor_y: Option<(String, f32)> = None;
                        // Where last frame's first visible row is now.
                        let mut moved_y: Option<f32> = None;
                        if more {
                            ui.vertical_centered(|ui| {
                                let response = widgets::secondary_button(
                                    ui,
                                    &palette,
                                    "Load earlier messages",
                                );
                                widgets::on_click(
                                    &response,
                                    &mut actions,
                                    Action::LoadOlder(conversation.clone()),
                                );
                                // Reaching the top loads more on its own.
                                if ui.is_rect_visible(response.rect)
                                    && !app_ro.loading.contains(&crate::sync::Resource::Messages(
                                        conversation.clone(),
                                    ))
                                    && ui.input(|i| i.smooth_scroll_delta.y > 0.0)
                                {
                                    actions.push(Action::LoadOlder(conversation.clone()));
                                }
                            });
                            ui.add_space(12.0);
                        }
                        let hidden: HashSet<&str> = hidden_recording_events(&messages)
                            .into_iter()
                            .map(|index| messages[index].id.as_str())
                            .collect();
                        layout.prepare(
                            &messages,
                            width,
                            theme::font_revision(ui.ctx()),
                            channel,
                            &mut heights,
                            |message, grouped| {
                                if hidden.contains(message.id.as_str()) {
                                    0.0
                                } else {
                                    estimate(message, width, grouped)
                                }
                            },
                        );
                        let origin = ui.cursor().top();
                        // An opening frame lays out the rows at the end,
                        // where the view is about to be, not those at the
                        // top where a new scroll area starts.
                        let visible = if open_at_end {
                            let end = layout.total();
                            layout.visible(end - clip.height() - margin, end + margin)
                        } else {
                            layout.visible(
                                clip.top() - origin - margin,
                                clip.bottom() - origin + margin,
                            )
                        };
                        let target_id =
                            jump.as_ref().or_else(|| restore.as_ref().map(|(id, _)| id));
                        let target_index =
                            target_id.and_then(|id| messages.iter().position(|m| &m.id == id));
                        let mut ranges = vec![visible];
                        if let Some(index) = target_index {
                            ranges.push(index..index + 1);
                        }
                        ranges.sort_by_key(|range| range.start);
                        let mut end = 0;
                        for range in ranges {
                            let start = range.start.max(end);
                            if start >= range.end {
                                continue;
                            }
                            let skipped = layout.prefix(start) - (ui.cursor().top() - origin);
                            if skipped > 0.0 {
                                ui.add_space(skipped);
                            }
                            for (index, message) in
                                messages.iter().enumerate().take(range.end).skip(start)
                            {
                                let (new_day, grouped) = layout.flags(index);
                                if new_day {
                                    day_divider(ui, app_ro, message.created, now);
                                }
                                let top = ui.cursor().top();
                                // The divider is part of the row's measured
                                // height, and starts a new group.
                                let grouped = if divider == Some(index) {
                                    unread_divider(ui, &palette);
                                    false
                                } else {
                                    grouped
                                };
                                if hidden.contains(message.id.as_str()) {
                                    // Nothing to draw, nothing to measure.
                                    heights.insert(message.id.clone(), 0.0);
                                    layout.measure(index, 0.0);
                                    continue;
                                }
                                let (rect, bubble) = if channel {
                                    let rect = thread_card(
                                        ui,
                                        app_ro,
                                        conversation,
                                        message,
                                        &me,
                                        now,
                                        expanded.contains(&message.id),
                                        &mut actions,
                                    );
                                    (rect, None)
                                } else {
                                    let (rect, bubble) = message_row(
                                        ui,
                                        app_ro,
                                        conversation,
                                        message,
                                        &me,
                                        grouped,
                                        super::message::flash_strength(ui.ctx(), &message.id),
                                        width,
                                        &mut actions,
                                    );
                                    (rect, Some(bubble))
                                };
                                let measured = ui.cursor().top() - top;
                                heights.insert(message.id.clone(), measured);
                                layout.measure(index, measured);
                                if jump.as_deref() == Some(message.id.as_str()) {
                                    super::message::start_flash(ui.ctx(), &message.id);
                                    // In an opening chat, at once: it is
                                    // hidden while it settles, and a glide
                                    // from the top would cross the history.
                                    if opening {
                                        ui.scroll_to_rect_animation(
                                            rect,
                                            Some(Align::Center),
                                            egui::style::ScrollAnimation::none(),
                                        );
                                    } else {
                                        ui.scroll_to_rect(rect, Some(Align::Center));
                                    }
                                }
                                if let Some((id, offset)) = &restore
                                    && id == &message.id
                                {
                                    ui.scroll_to_rect_animation(
                                        egui::Rect::from_min_size(
                                            // ScrollArea adds item spacing to an
                                            // aligned target; cancel that here.
                                            rect.min - vec2(0.0, *offset - scroll_spacing),
                                            vec2(1.0, clip.height()),
                                        ),
                                        Some(Align::TOP),
                                        egui::style::ScrollAnimation::none(),
                                    );
                                }
                                // Only while it is still in view: after a
                                // jump elsewhere it no longer matters.
                                if previous_y.as_ref().is_some_and(|(id, _)| id == &message.id)
                                    && rect.bottom() >= clip.top()
                                    && rect.top() <= clip.bottom()
                                {
                                    moved_y = Some(rect.top() - content_top);
                                }
                                if anchor.is_none()
                                    && rect.bottom() >= clip.top()
                                    && rect.top() <= clip.bottom()
                                {
                                    anchor = Some((message.id.clone(), rect.top() - clip.top()));
                                    anchor_y = Some((message.id.clone(), rect.top() - content_top));
                                }
                                if !message.system && !message.deleted {
                                    // The toolbar, and its menu while open,
                                    // keep their message hovered.
                                    let keep =
                                        previous_hover.as_ref().is_some_and(|(id, toolbar)| {
                                            id == &message.id
                                                && (menu_open
                                                    || pointer.is_some_and(|p| toolbar.contains(p)))
                                        });
                                    let kept = hovered.is_some_and(|(i, ..)| {
                                        menu_open
                                            && previous_hover
                                                .as_ref()
                                                .is_some_and(|(id, _)| id == &messages[i].id)
                                    });
                                    if keep
                                        || (!kept
                                            && pointer.is_some_and(|p| {
                                                // In chats only the bubble itself.
                                                bubble.unwrap_or(rect).contains(p)
                                                    && clip.contains(p)
                                            }))
                                    {
                                        hovered = Some((
                                            index,
                                            rect,
                                            bubble.unwrap_or(rect),
                                            message.is_from(&me),
                                        ));
                                    }
                                }
                            }
                            end = range.end;
                        }
                        let remaining = layout.total() - (ui.cursor().top() - origin);
                        if remaining > 0.0 {
                            ui.add_space(remaining);
                        }
                        ui.add_space(4.0);
                        // A row above the view grew or shrank (an image
                        // arrived, a message was edited, the earlier-messages
                        // button went): scroll by the same amount so the
                        // rows being read stay still. At the end, egui keeps
                        // the end instead.
                        // A jump scrolls with an animation (up to 0.3 s);
                        // correcting during it would stop it short.
                        let jumped_id = egui::Id::new(("chaat-history-jumped", conversation.key()));
                        let time = ui.input(|i| i.time);
                        if jump.is_some() {
                            ui.ctx().data_mut(|d| d.insert_temp(jumped_id, time));
                        }
                        let settling = ui
                            .ctx()
                            .data(|d| d.get_temp::<f64>(jumped_id))
                            .is_some_and(|at| time - at < 0.5);
                        if let (Some((_, y0)), Some(y1)) = (&previous_y, moved_y)
                            && (y1 - y0).abs() > 0.5
                            && restore.is_none()
                            && jump.is_none()
                            && !settling
                            && !at_end
                            && !scroll_to_end
                        {
                            ui.scroll_with_delta_animation(
                                vec2(0.0, y0 - y1),
                                egui::style::ScrollAnimation::none(),
                            );
                        }
                        ui.ctx().data_mut(|d| {
                            if let Some(value) = anchor_y {
                                d.insert_temp(anchor_y_id, value);
                            } else {
                                d.remove::<(String, f32)>(anchor_y_id);
                            }
                        });
                        // The bar waits until the pointer rests on a
                        // message, so scrolling past bubbles shows nothing.
                        // A bar already showing stays.
                        let since_id = egui::Id::new(("chaat-hover-since", conversation.key()));
                        let now = ui.input(|i| i.time);
                        let scrolling = ui.input(|i| i.smooth_scroll_delta.y != 0.0);
                        let hovered = hovered.filter(|(index, ..)| {
                            let id = &messages[*index].id;
                            if !scrolling
                                && previous_hover
                                    .as_ref()
                                    .is_some_and(|(shown, _)| shown == id)
                            {
                                return true;
                            }
                            let since: Option<(String, f64)> =
                                ui.ctx().data(|d| d.get_temp(since_id));
                            match since {
                                Some((resting, at)) if &resting == id && !scrolling => {
                                    let waited = now - at;
                                    if waited < HOVER_DELAY {
                                        ui.ctx().request_repaint_after(
                                            std::time::Duration::from_secs_f64(
                                                HOVER_DELAY - waited,
                                            ),
                                        );
                                    }
                                    waited >= HOVER_DELAY
                                }
                                _ => {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(since_id, (id.clone(), now));
                                    });
                                    ui.ctx().request_repaint_after(
                                        std::time::Duration::from_secs_f64(HOVER_DELAY),
                                    );
                                    false
                                }
                            }
                        });
                        if let Some((index, rect, anchor, mine)) = &hovered {
                            let message = &messages[*index];
                            let id = &message.id;
                            let toolbar = hover_toolbar(
                                ui,
                                app_ro,
                                conversation,
                                id,
                                Some(message),
                                Placement {
                                    row: *rect,
                                    bubble: (!channel).then_some(*anchor),
                                },
                                *mine,
                                menu_id,
                                &mut actions,
                            );
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(hover_id, (id.clone(), toolbar)));
                        } else {
                            ui.ctx()
                                .data_mut(|d| d.remove::<(String, egui::Rect)>(hover_id));
                        }
                    });
                if scroll_to_end && jump.is_none() {
                    // Aim at the very end of the content, bottom margin
                    // included, and a little past it: egui clamps the
                    // offset to its maximum, and only an offset exactly
                    // there turns stick_to_bottom on, which then follows
                    // the messages Graph adds after the cached ones.
                    // ScrollArea adds item spacing to an aligned target;
                    // cancel that here.
                    let bottom = ui.min_rect().bottom() - scroll_spacing + 0.5;
                    ui.scroll_to_rect_animation(
                        egui::Rect::from_min_max(
                            egui::pos2(ui.min_rect().left(), bottom - 1.0),
                            egui::pos2(ui.min_rect().left() + 1.0, bottom),
                        ),
                        Some(Align::BOTTOM),
                        egui::style::ScrollAnimation::none(),
                    );
                }
                // The rows end here; the scroll bar and fades come after.
                last_shape = ui.ctx().graphics(|g| {
                    g.get(layer)
                        .map_or(egui::layers::ShapeIdx(0), |list| list.next_idx())
                });
            });
        // At the end last frame and still meant to be: snap to it. egui
        // follows growing content only from an offset exactly at the end,
        // so a view that settled a fraction of a point short would let a
        // row that grows later (read ticks, a font, a quote) push the
        // newest message out of view.
        let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
        let mut offset = output.state.offset.y;
        // An opening frame: its rows were measured where they are, so the
        // end is now known exactly. Move what was painted to show the end
        // and keep that offset, so the chat appears once, in place.
        if open_at_end {
            let shift = drawn_offset - max_offset;
            if shift.abs() > 0.01 {
                ui.ctx().graphics_mut(|g| {
                    let list = g.entry(layer);
                    for index in first_shape.0..last_shape.0 {
                        list.mutate_shape(egui::layers::ShapeIdx(index), |clipped| {
                            clipped.shape.translate(vec2(0.0, shift));
                            clipped.clip_rect = clipped
                                .clip_rect
                                .translate(vec2(0.0, shift))
                                .intersect(view_clip);
                        });
                    }
                });
            }
            let mut state = output.state;
            state.offset.y = max_offset;
            state.store(ui.ctx(), output.id);
            offset = max_offset;
        } else if at_end && !jumping && !person_scrolled && offset < max_offset - 0.25 {
            let mut state = output.state;
            state.offset.y = max_offset;
            state.store(ui.ctx(), output.id);
            offset = max_offset;
            ui.ctx().request_repaint();
        }
        // Whether the view sits at the end, for the next frame.
        let at_end = offset + output.inner_rect.height() >= output.content_size.y - 2.0;
        ui.ctx().data_mut(|d| d.insert_temp(at_end_id, at_end));
        // An opening chat shows once it holds still at the end, or after a
        // few frames whatever happens.
        let still_id = egui::Id::new(("chaat-history-still", key.as_str()));
        let now_at = (offset, output.content_size.y);
        let still = ui
            .ctx()
            .data(|d| d.get_temp::<(f32, f32)>(still_id))
            .is_some_and(|(o, c)| (o - now_at.0).abs() < 0.5 && (c - now_at.1).abs() < 0.5);
        ui.ctx().data_mut(|d| d.insert_temp(still_id, now_at));
        if let Some(count) = settling {
            if still || count >= SETTLE_FRAMES {
                ui.ctx().data_mut(|d| d.remove::<u8>(settle_id));
                ui.ctx().request_repaint();
            } else {
                ui.ctx().data_mut(|d| d.insert_temp(settle_id, count + 1));
                ui.ctx().request_repaint();
            }
        }
        let far = settling.is_none()
            && find::jump_visible(output.content_size.y, offset, output.inner_rect.height());
        // Messages from others that arrived since the view left the end.
        let seen_id = egui::Id::new(("chaat-history-seen", conversation.key()));
        let new = if at_end {
            if let Some(last) = messages.last() {
                let last = last.id.clone();
                ui.ctx().data_mut(|d| d.insert_temp(seen_id, last));
            }
            0
        } else {
            let seen: Option<String> = ui.ctx().data(|d| d.get_temp(seen_id));
            find::unseen(&messages, seen.as_deref(), &me)
        };
        super::typing_line::typing_overlay(app_ro, ui, conversation, output.inner_rect);
        find::jump_button(
            ui,
            &palette,
            conversation,
            output.inner_rect,
            far || (settling.is_none() && new > 0),
            new,
            &mut actions,
        );
        if let Some(view) = app.conversations.get_mut(conversation) {
            if view.messages.is_empty() {
                view.messages = messages;
            } else {
                // Messages arrived while drawing (they cannot: actions run
                // after the frame), keep both to be safe.
                let mut merged = messages;
                merged.append(&mut view.messages);
                view.messages = merged;
            }
            view.heights = heights;
            view.layout = layout;
            if restore.is_none() {
                view.history_anchor = anchor;
            }
        }
    });
    app.actions.extend(actions);
}

fn day_divider(ui: &mut egui::Ui, app: &App, at: i64, now: i64) {
    let palette = &app.palette;
    ui.add_space(10.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        crate::time::day_label(at, now),
        theme::regular(12.0),
        palette.secondary,
    );
    ui.add_space(6.0);
}

/// "Last read" over a line, before the first message the person had not
/// seen when they opened the chat.
fn unread_divider(ui: &mut egui::Ui, palette: &theme::Palette) {
    ui.add_space(12.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let galley = ui
        .ctx()
        .fonts_mut(|f| f.layout_no_wrap("Last read".into(), theme::semibold(12.0), palette.accent));
    let center = rect.center();
    let half = galley.size().x / 2.0 + 16.0;
    let stroke = Stroke::new(1.0, palette.outline);
    ui.painter()
        .hline(rect.left() + GUTTER..=center.x - half, center.y, stroke);
    ui.painter()
        .hline(center.x + half..=rect.right(), center.y, stroke);
    ui.painter()
        .galley(center - galley.size() / 2.0, galley, palette.accent);
    ui.add_space(2.0);
}

/// A system event's icon and words, as Teams shows them: people added or
/// removed by name, and calls with their time and, in bold, how long they
/// lasted. Names Graph left out are looked up.
pub(super) fn system_line(
    app: &App,
    message: &Message,
    wrap: f32,
    actions: &mut Vec<Action>,
) -> (Option<Icon>, egui::text::LayoutJob) {
    use crate::model::MemberChange;
    let palette = &app.palette;
    let format = |font: egui::FontId, color: egui::Color32| egui::TextFormat {
        font_id: font,
        color,
        valign: Align::Center,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let words = format(theme::regular(13.0), palette.secondary);
    if let Some(membership) = &message.membership {
        let unknown: Vec<String> = membership
            .unnamed()
            .filter(|id| app.needs_name(id))
            .map(str::to_owned)
            .collect();
        if !unknown.is_empty() {
            actions.push(Action::LookUpNames(unknown));
        }
        job.append(&membership.describe(|id| app.person_name(id)), 0.0, words);
        let icon = match membership.change {
            MemberChange::Added | MemberChange::Joined => Icon::UserPlus,
            MemberChange::Removed | MemberChange::Left => Icon::UserMinus,
        };
        return (Some(icon), job);
    }
    if let Some(call) = &message.call {
        let now = crate::time::now();
        let at = crate::time::at_label(message.created, now);
        job.append(&at, 0.0, format(theme::regular(12.0), palette.dim));
        let what = if call.meeting { "Meeting" } else { "Call" };
        let words_text = if message.missed_call {
            "Missed call".to_owned()
        } else if call.ended {
            format!("{what} ended")
        } else {
            format!("{what} started")
        };
        job.append(&words_text, 12.0, words.clone());
        if let Some(duration) = call.duration.as_deref().filter(|_| !message.missed_call) {
            job.append(duration, 6.0, format(theme::semibold(13.0), palette.text));
        }
        let icon = if call.meeting {
            Icon::Video
        } else {
            Icon::Phone
        };
        return (Some(icon), job);
    }
    job.append(&message.body.to_plain(), 0.0, words);
    (None, job)
}

/// Whom "Call back" on a missed call rings: everyone else in the chat, as
/// the chat header's call buttons do. Empty outside chats or without
/// addresses, which hides the button.
pub(super) fn missed_call_back(app: &App, conversation: &ConversationId, me: &str) -> Vec<String> {
    let ConversationId::Chat(id) = conversation else {
        return Vec::new();
    };
    app.chat(id).map_or_else(Vec::new, |chat| {
        chat.members
            .iter()
            .filter(|m| m.user_id != me)
            .filter_map(|m| m.email.clone())
            .collect()
    })
}
