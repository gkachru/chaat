//! The line above the composer that says who is typing.

use std::time::Duration;

use super::*;
use crate::plugin::registry::Capability;

/// The line's height. While a plugin provides typing indicators, a chat's
/// history ends this much higher (`ROOM`), so the line floats in the
/// history's bottom padding and nothing moves when someone starts or stops
/// typing. Without such a plugin there is no extra padding.
pub(super) const ROW_HEIGHT: f32 = 20.0;
/// The history's bottom padding while a typing plugin runs: the line plus
/// a little air above the composer.
pub(super) const ROOM: i8 = 26;
const AVATAR_SIZE: f32 = 16.0;
const DOT: f32 = 2.0;
const DOT_STEP: f32 = 6.0;
/// The dots move about three times a second. This is the one animation that
/// repaints on a timer, and only while the line is drawn.
const FRAME: Duration = Duration::from_millis(333);

/// Which of the three dots is lit at `time` seconds.
fn lit_dot(time: f64) -> usize {
    ((time * 3.0).floor() as i64).rem_euclid(3) as usize
}

/// Whether a chat's history leaves room at its bottom for the typing line.
pub(super) fn has_room(app: &App, conversation: &ConversationId) -> bool {
    matches!(conversation, ConversationId::Chat(_))
        && app.owner_of(Capability::TypingIndicators).is_some()
}

/// When someone types, draws their avatar, who they are and the moving dots
/// over the bottom of the history (`area`, its visible rect), on a pill in
/// the window color so messages scrolling behind it stay out of the way.
/// Channels have no typing.
pub(super) fn typing_overlay(
    app: &App,
    ui: &mut egui::Ui,
    conversation: &ConversationId,
    area: egui::Rect,
) {
    let ConversationId::Chat(chat) = conversation else {
        return;
    };
    if !has_room(app, conversation) {
        return;
    }
    let typers = app.typing_names(chat);
    let Some((first_user, _)) = typers.first() else {
        return;
    };
    let palette = app.palette;
    let names: Vec<String> = typers.iter().map(|(_, name)| name.clone()).collect();
    let line = crate::typing::typing_line(&names);
    let rect = egui::Rect::from_min_max(
        egui::pos2(area.left() + 10.0, area.bottom() - ROW_HEIGHT - 4.0),
        egui::pos2(area.right() - 10.0, area.bottom() - 4.0),
    );
    let mut pill = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    Frame::new()
        .fill(palette.window)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(6, 0))
        .show(&mut pill, |row| {
            row.set_height(ROW_HEIGHT);
            row.spacing_mut().item_spacing.x = 6.0;
            typing_content(app, row, first_user, &typers[0].1, line);
        });
}

/// The avatar, the line and the three dots.
fn typing_content(app: &App, row: &mut egui::Ui, first_user: &str, first_name: &str, line: String) {
    let palette = app.palette;
    widgets::avatar(row, app, Some(first_user), first_name, AVATAR_SIZE, false);
    row.add(
        egui::Label::new(
            egui::RichText::new(line)
                .font(theme::regular(13.0))
                .color(palette.secondary),
        )
        .truncate(),
    );
    let (dots, _) = row.allocate_exact_size(vec2(DOT_STEP * 3.0, ROW_HEIGHT), Sense::hover());
    let lit = lit_dot(row.input(|i| i.time));
    for n in 0..3 {
        let color = if n == lit {
            palette.secondary
        } else {
            palette.dim
        };
        let lift = if n == lit { 1.5 } else { 0.0 };
        row.painter().circle_filled(
            egui::pos2(
                dots.left() + DOT_STEP / 2.0 + n as f32 * DOT_STEP,
                dots.center().y + 3.0 - lift,
            ),
            DOT,
            color,
        );
    }
    if !app.window_hidden {
        row.ctx().request_repaint_after(FRAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_dot_is_lit_at_a_time_and_they_take_turns() {
        assert_eq!(lit_dot(0.0), 0);
        assert_eq!(lit_dot(0.34), 1);
        assert_eq!(lit_dot(0.67), 2);
        assert_eq!(lit_dot(1.0), 0);
        assert_eq!(lit_dot(-0.1), 2);
    }
}
