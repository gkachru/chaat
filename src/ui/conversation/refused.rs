//! The line under the header for a chat Microsoft Graph will not read.

use super::*;

/// The notice for a chat Graph refused (403). Meeting chats that another
/// organization owns are the usual case: Graph reads only chats in the
/// signed-in person's own organization, so they open in Teams instead.
pub(super) const NOTICE: &str =
    "Microsoft Graph doesn't allow reading this chat. It may belong to another organization.";

/// One line under the header with the reason and Open in Teams, while
/// the chat is one Graph refused.
pub(super) fn refused_banner(app: &mut App, ui: &mut egui::Ui, conversation: &ConversationId) {
    let ConversationId::Chat(chat) = conversation else {
        return;
    };
    if !app.unreadable.contains(chat) {
        return;
    }
    let palette = app.palette;
    let url = app
        .chats
        .iter()
        .find(|c| &c.id == chat)
        .and_then(|c| c.web_url.clone());
    let mut open = false;
    egui::Panel::top(egui::Id::new(("refused-banner", chat)))
        .exact_size(34.0)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(palette.window)
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show(ui, |ui| {
            let rect = ui.max_rect();
            ui.painter().hline(
                rect.x_range().expand(16.0),
                rect.bottom(),
                Stroke::new(1.0, palette.outline),
            );
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                Icon::Lock.image(palette.secondary, 14.0).paint_at(ui, icon);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if url.is_some()
                        && widgets::text_button(ui, &palette, "Open in Teams", theme::regular(12.0))
                            .clicked()
                    {
                        open = true;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(NOTICE)
                                    .font(theme::regular(12.0))
                                    .color(palette.secondary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(NOTICE);
                    });
                });
            });
        });
    if open && let Some(url) = url {
        app.actions.push(Action::OpenUrl(url));
    }
}
