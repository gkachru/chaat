//! One message: bubble, body, attachments, reactions and the hover toolbar.

use super::history::{missed_call_back, system_line};
use super::pins::PIN_ICON;
use super::*;

/// One chat message as a bubble: on the right for the person's own
/// messages, on the left under the author's name and picture for everyone
/// else's. Returns the row's rect and the bubble's.
/// How long a message jumped to stays fully highlighted, then how long the
/// highlight takes to fade, in seconds.
const FLASH_HOLD: f64 = 0.8;
const FLASH_FADE: f64 = 1.2;

fn flash_id() -> egui::Id {
    egui::Id::new("chaat-history-flash")
}

/// Highlights the message jumped to (a quote, a pin, a search result).
pub(super) fn start_flash(ctx: &egui::Context, message: &str) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(flash_id(), (message.to_owned(), now)));
}

/// How strongly `message` is highlighted now, from 1 to 0. Repaints only
/// while the highlight runs (2 s).
pub(super) fn flash_strength(ctx: &egui::Context, message: &str) -> f32 {
    let Some((id, at)) = ctx.data(|d| d.get_temp::<(String, f64)>(flash_id())) else {
        return 0.0;
    };
    if id != message {
        return 0.0;
    }
    let strength = flash_curve(ctx.input(|i| i.time) - at);
    if strength > 0.0 {
        ctx.request_repaint();
    } else {
        ctx.data_mut(|d| d.remove::<(String, f64)>(flash_id()));
    }
    strength
}

/// Full for `FLASH_HOLD`, then easing out to nothing over `FLASH_FADE`.
fn flash_curve(elapsed: f64) -> f32 {
    if elapsed < FLASH_HOLD {
        1.0
    } else {
        let t = ((elapsed - FLASH_HOLD) / FLASH_FADE).clamp(0.0, 1.0);
        (1.0 - t * t) as f32
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn message_row(
    ui: &mut egui::Ui,
    app: &App,
    conversation: &ConversationId,
    message: &Message,
    me: &str,
    grouped: bool,
    flash: f32,
    width: f32,
    actions: &mut Vec<Action>,
) -> (egui::Rect, egui::Rect) {
    let palette = &app.palette;
    if let Some(recording) = &message.recording {
        return super::recording::recording_row(ui, app, message, recording, width, actions);
    }
    if message.system {
        let call_back = if message.missed_call {
            missed_call_back(app, conversation, me)
        } else {
            Vec::new()
        };
        // Leave room for Call back, so a long date (older than yesterday)
        // wraps instead of pushing the button out of the view.
        let button_width = if !call_back.is_empty() {
            CALL_BACK_GAP + widgets::pill_width(ui, "Call back")
        } else {
            0.0
        };
        // A pill is taller than the line, so lift the icon and words to its
        // vertical centre.
        let lift = if button_width > 0.0 {
            (widgets::PILL_HEIGHT - 20.0) / 2.0
        } else {
            0.0
        };
        let text_width = (width - GUTTER - 8.0 - button_width).max(80.0);
        let (icon, job) = system_line(app, message, text_width, actions);
        let response = ui.allocate_ui(vec2(width, 0.0), |ui| {
            ui.set_width(width);
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // The icon sits in the avatar column, the words where
                // messages start.
                let (gutter, _) = ui.allocate_exact_size(vec2(GUTTER, 20.0 + lift), Sense::hover());
                if let Some(icon) = icon {
                    icon.image(palette.dim, 18.0).paint_at(
                        ui,
                        egui::Rect::from_min_size(
                            gutter.min + vec2(7.0, 1.0 + lift),
                            egui::Vec2::splat(18.0),
                        ),
                    );
                }
                let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
                ui.vertical(|ui| {
                    ui.add_space(lift);
                    ui.add(egui::Label::new(galley))
                        .on_hover_text(crate::time::full_label(message.created));
                });
                if !call_back.is_empty() {
                    ui.add_space(CALL_BACK_GAP);
                    let response = widgets::pill(ui, palette, Icon::Phone, "Call back", false)
                        .on_hover_text("Call back in Microsoft Teams");
                    widgets::on_click(
                        &response,
                        actions,
                        Action::StartCall {
                            users: call_back,
                            video: false,
                        },
                    );
                }
            });
            ui.add_space(6.0);
        });
        let rect = response.response.rect;
        return (rect, rect);
    }
    let mentioned = message.body.blocks.iter().any(|block| match block {
        crate::html::Block::Paragraph(spans) => spans.iter().any(|s| s.style.mention),
        _ => false,
    }) && app
        .profile
        .as_ref()
        .is_some_and(|p| message.body.to_plain().contains(&p.display_name));
    let mine = message.is_from(me);
    let stroke = if message.importance_high {
        Stroke::new(1.0, palette.danger)
    } else if mentioned {
        Stroke::new(1.0, palette.accent)
    } else {
        Stroke::NONE
    };
    let fill = if mine {
        palette.bubble_mine()
    } else {
        palette.bubble()
    };
    let (bubble_max, text_width) = bubble_widths(width);
    // In a chat that shows read receipts, the person's messages leave room
    // on their right for the tick, all of them, so the column stays even.
    let inset = if mine && shows_ticks(app, conversation) {
        TICK_GAP + TICK
    } else {
        0.0
    };
    let start = ui.cursor().min;
    let behind = ui.painter().add(egui::Shape::Noop);
    let mut bubble = egui::Rect::NOTHING;
    let response = ui.allocate_ui(vec2(width, 0.0), |ui| {
        ui.set_width(width);
        ui.add_space(if grouped { 2.0 } else { 10.0 });
        ui.spacing_mut().item_spacing.y = 4.0;
        if mine {
            if !grouped {
                let (line, _) = ui.allocate_exact_size(vec2(width, HEADER), Sense::hover());
                let line = line.with_max_x(line.right() - inset);
                header_line(ui, palette, message, line, true);
            }
            bubble = right_aligned(
                ui,
                egui::Id::new(("chaat-bubble", &message.id)),
                bubble_max,
                inset,
                |ui| {
                    bubble_frame(
                        ui,
                        app,
                        conversation,
                        message,
                        (fill, stroke),
                        text_width,
                        actions,
                    )
                },
            );
            if !message.reactions.is_empty() {
                // The pills tuck 1 point into the bubble's bottom edge.
                ui.add_space(-(ui.spacing().item_spacing.y + REACTION_OVERLAP));
                right_aligned(
                    ui,
                    egui::Id::new(("chaat-reactions", &message.id)),
                    bubble_max,
                    inset,
                    |ui| reactions(ui, app, conversation, message, me, actions),
                );
            }
            let pills = crate::ui::agents::pending_reactions(app, conversation, &message.id);
            if !pills.is_empty() {
                right_aligned(
                    ui,
                    egui::Id::new(("chaat-agent-pills", &message.id)),
                    bubble_max,
                    inset,
                    |ui| crate::ui::agents::reaction_pills(ui, app, &pills, actions),
                );
            }
        } else {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (gutter, _) = ui.allocate_exact_size(
                    vec2(GUTTER, if grouped { 1.0 } else { HEADER + AVATAR }),
                    Sense::hover(),
                );
                if !grouped {
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                            gutter.min + vec2(0.0, HEADER + 2.0),
                            egui::Vec2::splat(AVATAR),
                        )));
                    widgets::avatar(
                        &mut child,
                        app,
                        message.author_id.as_deref(),
                        &message.author,
                        AVATAR,
                        true,
                    );
                }
                ui.vertical(|ui| {
                    ui.set_max_width(bubble_max);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if !grouped {
                        let (line, _) =
                            ui.allocate_exact_size(vec2(bubble_max, HEADER), Sense::hover());
                        header_line(ui, palette, message, line, false);
                    }
                    bubble = bubble_frame(
                        ui,
                        app,
                        conversation,
                        message,
                        (fill, stroke),
                        text_width,
                        actions,
                    );
                    if !message.reactions.is_empty() {
                        // The pills tuck 1 point into the bubble's bottom edge.
                        ui.add_space(-(ui.spacing().item_spacing.y + REACTION_OVERLAP));
                        reactions(ui, app, conversation, message, me, actions);
                    }
                    let pills =
                        crate::ui::agents::pending_reactions(app, conversation, &message.id);
                    if !pills.is_empty() {
                        crate::ui::agents::reaction_pills(ui, app, &pills, actions);
                    }
                });
            });
        }
        ui.add_space(1.0);
    });
    let rect = egui::Rect::from_min_max(
        start,
        egui::pos2(start.x + width, response.response.rect.bottom()),
    );
    if inset > 0.0 {
        read_tick(ui, app, conversation, message, bubble);
    }
    // A grouped message shows its time beside the bubble on hover.
    if grouped && ui.rect_contains_pointer(rect) {
        let (at, align) = if mine {
            (
                egui::pos2(bubble.left() - 8.0, bubble.center().y),
                egui::Align2::RIGHT_CENTER,
            )
        } else {
            (
                egui::pos2(rect.left() + 2.0, bubble.center().y),
                egui::Align2::LEFT_CENTER,
            )
        };
        let time = ui.painter().text(
            at,
            align,
            crate::time::clock(message.created),
            theme::regular(11.0),
            palette.dim,
        );
        ui.interact(
            time,
            egui::Id::new(("chaat-time", &message.id)),
            Sense::hover(),
        )
        .on_hover_text(crate::time::full_label(message.created));
    }
    if flash > 0.0 {
        ui.painter().set(
            behind,
            egui::Shape::rect_filled(
                rect.expand2(vec2(8.0, 0.0)),
                CornerRadius::same(6),
                palette.highlight.gamma_multiply(flash),
            ),
        );
    }
    find::outline_current(ui, app, &message.id, bubble);
    (rect, bubble)
}

/// The size of the read tick beside the person's own messages.
const TICK: f32 = 14.0;
/// The gap between the tick and the bubble.
const TICK_GAP: f32 = 4.0;

/// Whether the person's messages in `conversation` keep a column for read
/// ticks (see `App::receipts_gutter`).
pub(super) fn shows_ticks(app: &App, conversation: &ConversationId) -> bool {
    matches!(conversation, ConversationId::Chat(chat) if app.receipts_gutter(chat))
}

/// Draws how far others have read one of the person's messages, right of
/// its bottom corner: one check when sent, two once someone has read it (in
/// the accent colour once everyone has), with "Seen by ..." on hover. Only
/// sent messages get one.
fn read_tick(
    ui: &egui::Ui,
    app: &App,
    conversation: &ConversationId,
    message: &Message,
    bubble: egui::Rect,
) {
    let ConversationId::Chat(chat) = conversation else {
        return;
    };
    if message.deleted || message.delivery != Delivery::Sent || !bubble.is_positive() {
        return;
    }
    let Some(state) = app.read_state(chat, message.created) else {
        return;
    };
    let palette = &app.palette;
    let (icon, color) = match (state.seen, state.everyone) {
        (true, true) => (Icon::CheckCheck, palette.accent),
        (true, false) => (Icon::CheckCheck, palette.secondary),
        _ => (Icon::Check, palette.dim),
    };
    let rect = egui::Rect::from_min_size(
        egui::pos2(bubble.right() + TICK_GAP, bubble.bottom() - TICK - 4.0),
        egui::Vec2::splat(TICK),
    );
    icon.image(color, TICK).paint_at(ui, rect);
    ui.interact(
        rect,
        egui::Id::new(("chaat-read-tick", &message.id)),
        Sense::hover(),
    )
    .on_hover_text(state.label);
}

/// The author, time and importance over a group of messages. The person's
/// own messages show only the time, on the right.
fn header_line(
    ui: &egui::Ui,
    palette: &theme::Palette,
    message: &Message,
    line: egui::Rect,
    mine: bool,
) {
    let mut parts = Vec::new();
    if !mine {
        parts.push((
            message.author.clone(),
            theme::regular(12.0),
            palette.secondary,
        ));
    }
    parts.push((
        crate::time::clock(message.created),
        theme::regular(12.0),
        palette.dim,
    ));
    if message.importance_high {
        parts.push(("IMPORTANT".to_owned(), theme::bold(11.0), palette.danger));
    }
    let gap = 8.0;
    let galleys: Vec<_> = parts
        .into_iter()
        .map(|(text, font, color)| {
            (
                ui.ctx().fonts_mut(|f| f.layout_no_wrap(text, font, color)),
                color,
            )
        })
        .collect();
    let total = galleys.iter().map(|(g, _)| g.size().x).sum::<f32>()
        + gap * galleys.len().saturating_sub(1) as f32;
    let mut x = if mine {
        line.right() - total
    } else {
        line.left()
    };
    let time_index = usize::from(!mine);
    for (index, (galley, color)) in galleys.into_iter().enumerate() {
        let size = galley.size();
        let at = egui::pos2(x, line.bottom() - size.y - 2.0);
        if index == time_index {
            ui.interact(
                egui::Rect::from_min_size(at, size),
                egui::Id::new(("chaat-time", &message.id)),
                Sense::hover(),
            )
            .on_hover_text(crate::time::full_label(message.created));
        }
        ui.painter().galley(at, galley, color);
        x += size.x + gap;
    }
}

/// Lays `add` out against the right edge of `ui`, `inset` points in. Its width is known only
/// afterwards, so it comes from the frame before; the first time, `add` is
/// laid out invisibly to measure it, then again in place, so it shows from
/// its first frame.
fn right_aligned<R>(
    ui: &mut egui::Ui,
    id: egui::Id,
    max_width: f32,
    inset: f32,
    mut add: impl FnMut(&mut egui::Ui) -> R,
) -> R {
    let mut known: Option<f32> = ui.ctx().data(|d| d.get_temp(id));
    if known.is_none() {
        let mut measure = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with("measure"))
                .max_rect(egui::Rect::from_min_size(
                    ui.cursor().min,
                    vec2(max_width, 0.0),
                ))
                .layout(Layout::top_down(Align::Min))
                .invisible(),
        );
        add(&mut measure);
        let width = measure.min_rect().width();
        ui.ctx().data_mut(|d| d.insert_temp(id, width));
        known = Some(width);
    }
    let right = ui.max_rect().right() - inset;
    let left = right - known.unwrap_or(max_width).min(max_width);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(left, ui.cursor().top()),
                vec2(max_width, 0.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    let inner = add(&mut child);
    let used = child.min_rect();
    if known.is_none_or(|k| (k - used.width()).abs() > 0.5) {
        ui.ctx().data_mut(|d| d.insert_temp(id, used.width()));
        ui.ctx().request_repaint();
    }
    // Content wider than the row (for a frame, before it is measured) must
    // not widen the history: every later row would take that width.
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(
        used.min,
        egui::pos2(used.max.x.min(right), used.max.y),
    ));
    inner
}

/// A message's bubble. Returns its rect.
#[allow(clippy::too_many_arguments)]
fn bubble_frame(
    ui: &mut egui::Ui,
    app: &App,
    conversation: &ConversationId,
    message: &Message,
    (fill, stroke): (egui::Color32, Stroke),
    text_width: f32,
    actions: &mut Vec<Action>,
) -> egui::Rect {
    Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(BUBBLE_PAD)
        .show(ui, |ui| {
            body(ui, app, conversation, message, text_width, actions);
        })
        .response
        .rect
}

/// A forwarded message inside the bubble: "Forwarded", who wrote it and
/// when, then its text beside an accent bar, like a quote but whole.
fn forwarded_block(
    ui: &mut egui::Ui,
    app: &App,
    forwarded: &crate::model::Forwarded,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = &app.palette;
    let author = forwarded.author.clone().or_else(|| {
        let id = forwarded.author_id.as_deref()?;
        if app.needs_name(id) {
            actions.push(Action::LookUpNames(vec![id.to_owned()]));
        }
        app.person_name(id)
    });
    let mut line = String::from("Forwarded");
    if let Some(author) = &author {
        line.push_str(" · ");
        line.push_str(author);
    }
    if let Some(sent) = forwarded.sent {
        line.push_str(" · ");
        line.push_str(&crate::time::short_label(sent, crate::time::now()));
    }
    ui.label(
        egui::RichText::new(line)
            .font(theme::regular(12.0))
            .color(palette.secondary),
    );
    let look = rich::Look {
        size: 14.0,
        color: palette.text,
        jumbo: false,
    };
    let response = Frame::new()
        .inner_margin(Margin {
            left: 10,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            rich::show(ui, app, &forwarded.body, &look, width - 10.0, actions);
        })
        .response;
    let bar = egui::Rect::from_min_max(
        response.rect.left_top(),
        egui::pos2(response.rect.left() + 3.0, response.rect.bottom()),
    );
    ui.painter()
        .rect_filled(bar, CornerRadius::same(2), palette.accent);
}

/// A message's content below its header: quote, text, attachments,
/// delivery state. Reactions go below it.
pub(super) fn body(
    ui: &mut egui::Ui,
    app: &App,
    conversation: &ConversationId,
    message: &Message,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = &app.palette;
    if message.deleted {
        ui.label(
            egui::RichText::new("This message was deleted.")
                .italics()
                .color(palette.dim),
        );
        return;
    }
    if let Some(quote) = message.quote()
        && let AttachmentKind::Quote {
            author,
            preview,
            message_id,
        } = &quote.kind
    {
        let response = rich::quote_block(ui, palette, author.as_deref(), preview, width.min(560.0));
        let response = response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        widgets::hover_wash(ui, palette, &response, 6);
        if response.clicked() {
            actions.push(Action::OpenMessage {
                conversation: conversation.clone(),
                message: message_id.clone(),
            });
        }
    }
    if let Some(forwarded) = &message.forwarded {
        forwarded_block(ui, app, forwarded, width, actions);
    }
    let look = rich::Look {
        size: 14.0,
        color: if message.delivery == Delivery::Sent {
            palette.text
        } else {
            palette.secondary
        },
        // Quotes, files and cards make it an ordinary message.
        jumbo: message.attachments.is_empty() && rich::body_is_emoji_only(&message.body),
    };
    rich::show(ui, app, &message.body, &look, width, actions);
    for attachment in &message.attachments {
        match &attachment.kind {
            AttachmentKind::File => file_chip(ui, app, attachment, actions),
            AttachmentKind::Card => {
                if let Some(card) = attachment.content.as_deref().and_then(crate::cards::parse) {
                    crate::ui::cards::show(ui, palette, &card, width, actions);
                    continue;
                }
                ui.label(
                    egui::RichText::new(
                        "A card Chaat can't show yet. Open the message in Teams to see it.",
                    )
                    .font(theme::regular(12.0))
                    .color(palette.dim),
                );
            }
            _ => {}
        }
    }
    if message.edited {
        ui.label(
            egui::RichText::new("Edited")
                .font(theme::regular(11.0))
                .color(palette.dim),
        );
    }
    match message.delivery {
        Delivery::Sending => {
            ui.label(
                egui::RichText::new("Sending…")
                    .font(theme::regular(11.0))
                    .color(palette.dim),
            );
        }
        Delivery::Failed => {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Not sent.")
                        .font(theme::regular(12.0))
                        .color(palette.danger),
                );
                if ui
                    .link(egui::RichText::new("Retry").font(theme::semibold(12.0)))
                    .clicked()
                {
                    actions.push(Action::RetrySend {
                        conversation: conversation.clone(),
                        local_id: message.id.clone(),
                    });
                }
                ui.label(
                    egui::RichText::new("·")
                        .font(theme::regular(12.0))
                        .color(palette.dim),
                );
                if ui
                    .link(egui::RichText::new("Delete").font(theme::semibold(12.0)))
                    .clicked()
                {
                    actions.push(Action::DeleteFailed {
                        conversation: conversation.clone(),
                        local_id: message.id.clone(),
                    });
                }
            });
        }
        Delivery::Sent => {}
    }
}

fn file_chip(
    ui: &mut egui::Ui,
    app: &App,
    attachment: &crate::model::Attachment,
    actions: &mut Vec<Action>,
) {
    let palette = &app.palette;
    let name = attachment
        .name
        .clone()
        .unwrap_or_else(|| "Attachment".into());
    let response = Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            // Icon, name and link icon share the middle of a row as tall as
            // the two text lines, so nothing sits against the top edge.
            let row = vec2(ui.available_width(), 34.0);
            let center = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(row, center, |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add(widgets::file_icon(palette, &name, 24.0));
                // A long name ends in "…" inside the bubble, keeping room
                // for the link icon; it must not widen the history. The
                // type goes under it (Graph gives no size).
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - 32.0).max(40.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&name)
                                    .font(theme::medium(13.0))
                                    .color(palette.text),
                            )
                            .truncate(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(crate::files::type_line(&name))
                                    .font(theme::regular(11.0))
                                    .color(palette.dim),
                            )
                            .truncate(),
                        );
                    });
                });
                if attachment.url.is_some() {
                    ui.add_space(4.0);
                    theme::icon(ui, Icon::ExternalLink, 13.0, palette.dim);
                }
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open in your browser");
    widgets::hover_wash(ui, palette, &response, 8);
    if response.clicked()
        && let Some(url) = &attachment.url
    {
        actions.push(Action::OpenUrl(url.clone()));
    }
}

/// How far reaction pills overlap the bottom edge of a chat bubble.
const REACTION_OVERLAP: f32 = 1.0;

/// Reactions under a message: the emoji, with a count when more than one
/// person reacted, the person's own outlined in the accent; then a button
/// to add one.
pub(super) fn reactions(
    ui: &mut egui::Ui,
    app: &App,
    conversation: &ConversationId,
    message: &Message,
    me: &str,
    actions: &mut Vec<Action>,
) {
    let palette = &app.palette;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for reaction in &message.reactions {
            let mine = reaction.users.iter().any(|u| u == me);
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &reaction.emoji,
                0.0,
                egui::TextFormat {
                    font_id: theme::regular(18.0),
                    color: palette.text,
                    valign: Align::Center,
                    ..Default::default()
                },
            );
            let count = reaction.users.len();
            if count > 1 {
                job.append(
                    &count.to_string(),
                    5.0,
                    egui::TextFormat {
                        font_id: theme::medium(12.0),
                        color: if mine {
                            palette.accent
                        } else {
                            palette.secondary
                        },
                        valign: Align::Center,
                        ..Default::default()
                    },
                );
            }
            let button = egui::Button::new(job)
                .stroke(Stroke::new(
                    1.0,
                    if mine {
                        palette.accent
                    } else {
                        palette.outline
                    },
                ))
                .corner_radius(CornerRadius::same(13))
                .min_size(vec2(32.0, 26.0));
            let names: Vec<String> = reaction
                .users
                .iter()
                .map(|u| {
                    if u == me {
                        "You".to_owned()
                    } else {
                        app.chats
                            .iter()
                            .flat_map(|c| c.members.iter())
                            .find(|m| &m.user_id == u)
                            .map(|m| m.display_name.clone())
                            .unwrap_or_else(|| "Someone".into())
                    }
                })
                .collect();
            let response = widgets::with_fills(ui, palette.bubble(), palette.surface_hover, |ui| {
                // Snug around the emoji: a little room at the sides, almost
                // none above and below.
                ui.spacing_mut().button_padding = vec2(6.0, 0.0);
                ui.add(button)
            })
            .on_hover_text(names.join(", "));
            if response.clicked() {
                actions.push(Action::React {
                    conversation: conversation.clone(),
                    message: message.id.clone(),
                    emoji: reaction.emoji.clone(),
                    on: !mine,
                });
            }
        }
        let add = widgets::with_fills(ui, palette.window, palette.surface_hover, |ui| {
            ui.add(
                egui::Button::image(Icon::Smile.image(palette.secondary, 16.0))
                    .stroke(Stroke::new(1.0, palette.outline))
                    .corner_radius(CornerRadius::same(13))
                    .min_size(vec2(34.0, 26.0)),
            )
        })
        .on_hover_text("Add a reaction");
        egui::Popup::menu(&add)
            .id(egui::Id::new(("chaat-add-reaction", &message.id)))
            .show(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for emoji in QUICK_REACTIONS {
                        let on = message
                            .reactions
                            .iter()
                            .any(|r| r.emoji == emoji && r.users.iter().any(|u| u == me));
                        let response = emoji_button(
                            ui,
                            palette,
                            emoji,
                            vec2(36.0, 34.0),
                            20.0,
                            palette.text,
                            on,
                        );
                        if response.clicked() {
                            actions.push(Action::React {
                                conversation: conversation.clone(),
                                message: message.id.clone(),
                                emoji: emoji.to_owned(),
                                on: !on,
                            });
                        }
                    }
                });
            });
    });
}

/// Where the hover toolbar goes: over a chat bubble's top edge, or at the
/// right end of a channel post.
pub(super) struct Placement {
    pub(super) row: egui::Rect,
    pub(super) bubble: Option<egui::Rect>,
}

/// How many of `QUICK_REACTIONS` the hover bar shows: Like, Heart, Laugh
/// and Surprised. Sad and Angry stay in the Add a reaction popup.
const BAR_REACTIONS: usize = 4;

/// The actions shown over the hovered message: quick reactions, reply,
/// Edit on your own messages, and a menu with the rest. Returns the
/// toolbar's rect.
#[allow(clippy::too_many_arguments)]
pub(super) fn hover_toolbar(
    ui: &mut egui::Ui,
    app: &App,
    conversation: &ConversationId,
    id: &str,
    message: Option<&Message>,
    placement: Placement,
    mine: bool,
    menu_id: egui::Id,
    actions: &mut Vec<Action>,
) -> egui::Rect {
    let palette = &app.palette;
    let can_edit =
        mine && (!conversation.is_channel() || app.has_scope("ChannelMessage.ReadWrite"));
    let buttons = if can_edit { 3.0 } else { 2.0 };
    let size = vec2(
        BAR_REACTIONS as f32 * 32.0 + 28.0 + 9.0 + buttons * 28.0 + 6.0,
        36.0,
    );
    let clip = ui.clip_rect();
    let row = placement.row;
    let min = match placement.bubble {
        Some(bubble) => {
            // The bar lines up with the bubble edge nearest the middle:
            // the left of your own, the right of everyone else's.
            let x = if mine {
                bubble.left()
            } else {
                bubble.right() - size.x
            };
            egui::pos2(
                x.clamp(row.left(), (row.right() - size.x).max(row.left())),
                (bubble.top() - size.y + 1.0).max(clip.top() + 2.0),
            )
        }
        None => egui::pos2(
            row.right() - size.x - 4.0,
            (row.top() - 12.0).max(clip.top() + 2.0),
        ),
    };
    let rect = egui::Rect::from_min_size(min, size);
    // Pointing at one quick reaction dims the others. Worked out from the
    // pointer, since the buttons draw left to right before their hover is
    // known.
    let pointed = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|p| rect.contains(*p))
        .map(|p| ((p.x - rect.left() - 3.0) / 32.0).floor())
        .filter(|i| (0.0..BAR_REACTIONS as f32).contains(i))
        .map(|i| i as usize);
    let reacted = |emoji: &str| {
        message.is_some_and(|m| {
            m.reactions
                .iter()
                .any(|r| r.emoji == emoji && r.users.iter().any(|u| u == app.me()))
        })
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        Frame::new()
            .fill(palette.surface)
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(CornerRadius::same(8))
            // A deeper shadow lifts the bar off the message it overlaps.
            .shadow(egui::Shadow {
                offset: [0, 4],
                blur: 14,
                spread: 1,
                color: palette.shadow,
            })
            .inner_margin(Margin::same(3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (index, emoji) in
                        QUICK_REACTIONS[..BAR_REACTIONS].iter().copied().enumerate()
                    {
                        let on = reacted(emoji);
                        let color = if pointed.is_none_or(|p| p == index) {
                            palette.text
                        } else {
                            palette.text.gamma_multiply(0.35)
                        };
                        let response =
                            emoji_button(ui, palette, emoji, vec2(32.0, 30.0), 18.0, color, on)
                                .on_hover_text(QUICK_REACTION_NAMES[index]);
                        if response.clicked() {
                            actions.push(Action::React {
                                conversation: conversation.clone(),
                                message: id.to_owned(),
                                emoji: emoji.to_owned(),
                                on: !on,
                            });
                        }
                    }
                    let more_reactions = widgets::icon_button_sized(
                        ui,
                        palette,
                        Icon::Plus,
                        "More reactions",
                        28.0,
                        16.0,
                        palette.secondary,
                    );
                    if let Some(emoji) = composer_tools::emoji_popup(
                        palette,
                        &more_reactions,
                        menu_id.with("react-popup"),
                        menu_id.with("react-picker"),
                    ) {
                        let on = !reacted(&emoji);
                        actions.push(Action::React {
                            conversation: conversation.clone(),
                            message: id.to_owned(),
                            emoji,
                            on,
                        });
                    }
                    let (separator, _) = ui.allocate_exact_size(vec2(9.0, 30.0), Sense::hover());
                    ui.painter().vline(
                        separator.center().x,
                        separator.y_range().shrink(5.0),
                        Stroke::new(1.0, palette.outline),
                    );
                    let reply_label = if conversation.is_channel() {
                        "Reply in thread"
                    } else {
                        "Reply"
                    };
                    let reply = widgets::icon_button_sized(
                        ui,
                        palette,
                        Icon::Reply,
                        reply_label,
                        28.0,
                        16.0,
                        palette.secondary,
                    );
                    widgets::on_click(&reply, actions, Action::StartReply(id.to_owned()));
                    if can_edit {
                        let edit = widgets::icon_button_sized(
                            ui,
                            palette,
                            Icon::Pencil,
                            "Edit",
                            28.0,
                            16.0,
                            palette.secondary,
                        );
                        widgets::on_click(&edit, actions, Action::StartEdit(id.to_owned()));
                    }
                    let more = widgets::icon_button_sized(
                        ui,
                        palette,
                        Icon::More,
                        "More actions",
                        28.0,
                        16.0,
                        palette.secondary,
                    );
                    egui::Popup::menu(&more).id(menu_id).show(|ui| {
                        ui.set_min_width(160.0);
                        if can_edit {
                            if widgets::menu_item(ui, palette, Icon::Pencil, "Edit") {
                                actions.push(Action::StartEdit(id.to_owned()));
                            }
                            if widgets::menu_item(ui, palette, Icon::Trash, "Delete") {
                                actions.push(Action::Delete {
                                    conversation: conversation.clone(),
                                    message: id.to_owned(),
                                });
                            }
                        }
                        if widgets::menu_item(ui, palette, Icon::Copy, "Copy text")
                            && let Some(message) = message
                        {
                            actions.push(Action::CopyText(message.body.to_plain()));
                        }
                        if let ConversationId::Chat(chat) = conversation
                            && message.is_some_and(|m| !m.system)
                        {
                            let pin = app
                                .pins
                                .get(chat)
                                .and_then(|pins| pins.iter().find(|p| p.message_id == id));
                            match pin {
                                Some(pin) => {
                                    if widgets::menu_item(ui, palette, PIN_ICON, "Unpin") {
                                        actions.push(Action::UnpinMessage {
                                            chat: chat.clone(),
                                            pin: pin.id.clone(),
                                        });
                                    }
                                }
                                None => {
                                    if widgets::menu_item(ui, palette, PIN_ICON, "Pin") {
                                        actions.push(Action::PinMessage {
                                            chat: chat.clone(),
                                            message: id.to_owned(),
                                        });
                                    }
                                }
                            }
                        }
                        if let Some(message) = message
                            && !message.system
                            && crate::app::message_link(
                                conversation,
                                id,
                                message.web_url.as_deref(),
                            )
                            .is_some()
                            && widgets::menu_item(ui, palette, Icon::Link, "Copy link")
                        {
                            actions.push(Action::CopyMessageLink {
                                conversation: conversation.clone(),
                                message: id.to_owned(),
                            });
                        }
                    });
                });
            });
    });
    rect
}

/// A quick-reaction emoji: highlighted when the person has reacted with it,
/// and lit up under the pointer.
fn emoji_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    emoji: &str,
    size: egui::Vec2,
    font_size: f32,
    color: egui::Color32,
    on: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || response.has_focus();
        let fill = match (on, hovered) {
            (true, _) => Some(palette.highlight),
            (false, true) => Some(palette.surface_hover),
            (false, false) => None,
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        if on && hovered {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, palette.outline),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            emoji,
            egui::FontId::proportional(font_size),
            color,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::flash_curve;

    #[test]
    fn a_jump_flash_holds_then_fades_out() {
        assert_eq!(flash_curve(0.0), 1.0);
        assert_eq!(flash_curve(0.79), 1.0, "held long enough to notice");
        let midway = flash_curve(1.4);
        assert!(midway > 0.0 && midway < 1.0, "fading: {midway}");
        assert!(flash_curve(1.6) < midway);
        assert_eq!(flash_curve(2.0), 0.0);
        assert_eq!(flash_curve(10.0), 0.0);
    }
}
