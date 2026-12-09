//! Draws a parsed Adaptive Card (display only).

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, vec2};

use crate::cards::markdown::{self, ListKind, Span};
use crate::cards::{Card, CardAction, Element, TextSize};
use crate::model::Action;
use crate::theme;
use crate::ui::widgets;

const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;
const HINT: &str = "Open in Teams to use this part";

/// Draws `card` in `width` points; links push actions.
pub fn show(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let inner = (width - 2.0 * PADDING - 2.0).max(40.0);
    Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(PADDING as i8))
        .show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(GAP, 6.0);
            for (i, element) in card.body.iter().enumerate() {
                ui.push_id(i, |ui| element_ui(ui, palette, element, actions));
            }
            if !card.actions.is_empty() {
                ui.push_id("card-actions", |ui| {
                    action_row(ui, palette, &card.actions, actions)
                });
            }
        });
}

/// Point size of a card text size.
fn size_points(size: TextSize) -> f32 {
    match size {
        TextSize::Small => 12.0,
        TextSize::Default => 13.0,
        TextSize::Medium => 15.0,
        TextSize::Large => 18.0,
        TextSize::ExtraLarge => 20.0,
    }
}

fn text_ui(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    text: &str,
    points: f32,
    bold: bool,
    subtle: bool,
) {
    let font = if bold {
        theme::bold(points)
    } else {
        theme::regular(points)
    };
    let color = if subtle {
        palette.secondary
    } else {
        palette.text
    };
    ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap());
}

/// Draws a TextBlock's text with the Markdown subset Teams documents: bold,
/// italic, links, and bulleted and numbered lists with a hanging indent.
/// Links push the same `Action::OpenUrl` the card's buttons do.
fn markdown_ui(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    text: &str,
    points: f32,
    bold: bool,
    subtle: bool,
    actions: &mut Vec<Action>,
) {
    let lines = markdown::parse(text);
    if lines.is_empty() {
        text_ui(ui, palette, "", points, bold, subtle);
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, line) in lines.iter().enumerate() {
            ui.push_id(i, |ui| {
                if line.is_blank() {
                    ui.add_space(4.0);
                    return;
                }
                let color = if subtle {
                    palette.secondary
                } else {
                    palette.text
                };
                let marker = match line.list {
                    ListKind::None => {
                        spans_ui(ui, palette, &line.spans, points, bold, subtle, actions);
                        return;
                    }
                    ListKind::Bullet => "\u{2022}".to_owned(),
                    ListKind::Number(n) => format!("{n}."),
                };
                let font = theme::regular(points);
                let marker_width = ui
                    .painter()
                    .layout_no_wrap(marker.clone(), font.clone(), color)
                    .size()
                    .x;
                let indent = (marker_width + 6.0).max(16.0).ceil();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        vec2(indent, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(indent);
                            ui.add(
                                egui::Label::new(RichText::new(marker).font(font).color(color))
                                    .extend(),
                            );
                        },
                    );
                    ui.vertical(|ui| {
                        spans_ui(ui, palette, &line.spans, points, bold, subtle, actions)
                    });
                });
            });
        }
    });
}

/// One wrapped line of spans; a link under the pointer opens on click.
fn spans_ui(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    spans: &[Span],
    points: f32,
    bold: bool,
    subtle: bool,
    actions: &mut Vec<Action>,
) {
    let base = if subtle {
        palette.secondary
    } else {
        palette.text
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let mut links: Vec<(usize, usize, &str)> = Vec::new();
    let mut chars = 0;
    for span in spans {
        let font = if bold {
            theme::bold(points)
        } else if span.bold {
            theme::semibold(points)
        } else {
            theme::regular(points)
        };
        let color = if span.link.is_some() {
            palette.link
        } else {
            base
        };
        let count = span.text.chars().count();
        if let Some(url) = &span.link {
            links.push((chars, chars + count, url));
        }
        chars += count;
        job.append(
            &span.text,
            0.0,
            TextFormat {
                font_id: font,
                color,
                italics: span.italic,
                underline: if span.link.is_some() {
                    Stroke::new(1.0, color.gamma_multiply(0.6))
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
    }
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
    let mut label = egui::Label::new(galley.clone()).selectable(true);
    if !links.is_empty() {
        label = label.sense(Sense::click());
    }
    let response = ui.add(label);
    let Some(pointer) = response.hover_pos().filter(|_| !links.is_empty()) else {
        return;
    };
    let local = pointer - response.rect.min;
    if !galley.rect.contains(local.to_pos2()) {
        return;
    }
    // The character under the pointer, not the gap after it.
    let cursor = galley.cursor_from_pos(local);
    let glyph = galley.pos_from_cursor(cursor);
    let index = if local.x < glyph.min.x {
        cursor.index.0.saturating_sub(1)
    } else {
        cursor.index.0
    };
    if let Some((_, _, url)) = links
        .iter()
        .find(|(start, end, _)| (*start..*end).contains(&index))
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        response.clone().on_hover_text_at_pointer(*url);
        if response.clicked() {
            actions.push(Action::OpenUrl((*url).to_owned()));
        }
    }
}

fn hint_ui(ui: &mut egui::Ui, palette: &theme::Palette) {
    text_ui(ui, palette, HINT, 12.0, false, true);
}

fn is_web(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn element_ui(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    element: &Element,
    actions: &mut Vec<Action>,
) {
    match element {
        Element::Text {
            text,
            size,
            bold,
            subtle,
            markdown,
        } => {
            let points = size_points(*size);
            if *markdown {
                markdown_ui(ui, palette, text, points, *bold, *subtle, actions);
            } else {
                text_ui(ui, palette, text, points, *bold, *subtle);
            }
        }
        Element::Facts(facts) => {
            // Two columns laid out in one pass: titles take the widest
            // title's width (up to half the card), values wrap in the rest.
            // An egui Grid learns its column widths over a few frames, and
            // the card's height changed meanwhile.
            let title_font = theme::bold(13.0);
            let widest = facts
                .iter()
                .map(|(title, _)| {
                    ui.painter()
                        .layout_no_wrap(title.clone(), title_font.clone(), palette.text)
                        .size()
                        .x
                })
                .fold(0.0_f32, f32::max);
            let title_width = widest.min(ui.available_width() / 2.0).ceil();
            ui.spacing_mut().item_spacing.y = 4.0;
            for (i, (title, value)) in facts.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.allocate_ui_with_layout(
                            vec2(title_width, 18.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(title_width);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(title)
                                            .font(title_font.clone())
                                            .color(palette.text),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.vertical(|ui| {
                            ui.set_min_height(18.0);
                            markdown_ui(ui, palette, value, 13.0, false, false, actions);
                        });
                    });
                });
            }
        }
        Element::Container(children) => {
            for (i, child) in children.iter().enumerate() {
                ui.push_id(i, |ui| element_ui(ui, palette, child, actions));
            }
        }
        Element::Columns(columns) => {
            if columns.is_empty() {
                return;
            }
            let count = columns.len() as f32;
            let each = ((ui.available_width() - GAP * (count - 1.0)) / count).max(20.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (c, column) in columns.iter().enumerate() {
                    ui.push_id(c, |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(each, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(each);
                                for (i, child) in column.iter().enumerate() {
                                    ui.push_id(i, |ui| element_ui(ui, palette, child, actions));
                                }
                            },
                        );
                    });
                }
            });
        }
        Element::Image { alt, url } => {
            let label = alt.as_deref().filter(|a| !a.is_empty()).unwrap_or("Image");
            let size = vec2(ui.available_width().min(240.0), 72.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(6),
                palette.panel,
                Stroke::new(1.0, palette.outline),
                egui::StrokeKind::Inside,
            );
            let galley = ui.painter().layout(
                label.to_owned(),
                theme::regular(12.0),
                palette.secondary,
                (rect.width() - 12.0).max(10.0),
            );
            let pos = rect.center() - galley.size() / 2.0;
            ui.painter().galley(pos, galley, palette.secondary);
            if let Some(url) = url.as_deref().filter(|u| is_web(u)) {
                let response = widgets::text_button(ui, palette, "Open image", theme::medium(12.0));
                widgets::on_click(&response, actions, Action::OpenUrl(url.to_owned()));
            }
        }
        Element::Actions(list) => action_row(ui, palette, list, actions),
        Element::Unsupported(_) => hint_ui(ui, palette),
    }
}

fn action_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    list: &[CardAction],
    actions: &mut Vec<Action>,
) {
    let mut unsupported = false;
    // One button a row: side by side,
    // long titles squeezed the last button into a column a letter wide.
    ui.vertical(|ui| {
        for action in list {
            match action {
                CardAction::OpenUrl { title, url } => {
                    let label = if title.is_empty() { "Open" } else { title };
                    let response = widgets::secondary_button(ui, palette, label);
                    widgets::on_click(&response, actions, Action::OpenUrl(url.clone()));
                }
                CardAction::Unsupported { .. } => unsupported = true,
            }
        }
    });
    if unsupported {
        hint_ui(ui, palette);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::Shape;

    fn text(t: &str) -> Element {
        Element::Text {
            text: t.into(),
            size: TextSize::Default,
            bold: false,
            subtle: false,
            markdown: true,
        }
    }

    fn flatten<'a>(shape: &'a Shape, out: &mut Vec<&'a Shape>) {
        if let Shape::Vec(list) = shape {
            list.iter().for_each(|s| flatten(s, out));
        } else {
            out.push(shape);
        }
    }

    struct Frame1 {
        shapes: Vec<Shape>,
        textures: usize,
    }

    fn run(
        ctx: &egui::Context,
        card: &Card,
        events: Vec<egui::Event>,
        actions: &mut Vec<Action>,
    ) -> Frame1 {
        let palette = theme::Palette::dark();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(600.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show(ui, &palette, card, 400.0, actions);
        });
        let textures = out
            .textures_delta
            .set
            .iter()
            .filter(|(id, _)| **id != egui::TextureId::Managed(0))
            .count();
        out.textures_delta.clear();
        Frame1 {
            textures,
            shapes: out.shapes.into_iter().map(|c| c.shape).collect(),
        }
    }

    fn new_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx, true);
        ctx
    }

    fn texts(frame: &Frame1) -> Vec<(String, f32)> {
        let mut flat = Vec::new();
        frame.shapes.iter().for_each(|s| flatten(s, &mut flat));
        flat.into_iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some((
                    t.galley.job.text.clone(),
                    t.galley.job.sections[0].format.font_id.size,
                )),
                _ => None,
            })
            .collect()
    }

    fn pos_of(frame: &Frame1, wanted: &str) -> Option<egui::Pos2> {
        let mut flat = Vec::new();
        frame.shapes.iter().for_each(|s| flatten(s, &mut flat));
        flat.into_iter().find_map(|s| match s {
            Shape::Text(t) if t.galley.job.text == wanted => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
    }

    fn click(ctx: &egui::Context, card: &Card, at: egui::Pos2, actions: &mut Vec<Action>) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            ctx,
            card,
            vec![egui::Event::PointerMoved(at), button(true)],
            actions,
        );
        run(ctx, card, vec![button(false)], actions);
    }

    #[test]
    fn openurl_button_pushes_open_action() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![],
            actions: vec![CardAction::OpenUrl {
                title: "Go there".into(),
                url: "https://example.com/x".into(),
            }],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let at = pos_of(&frame, "Go there").expect("button label painted");
        click(&ctx, &card, at, &mut actions);
        assert!(matches!(
            actions.as_slice(),
            [Action::OpenUrl(u)] if u == "https://example.com/x"
        ));
    }

    #[test]
    fn actions_stack_one_a_row() {
        let ctx = new_ctx();
        let open = |title: &str| CardAction::OpenUrl {
            title: title.into(),
            url: "https://example.com/x".into(),
        };
        let card = Card {
            body: vec![],
            actions: vec![
                open("Open: Reset a forgotten passw…"),
                open("Open: CorpVPN account locked…"),
                open("Open: Move MFA to a new phone…"),
            ],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let rows: Vec<egui::Pos2> = [
            "Open: Reset a forgotten passw…",
            "Open: CorpVPN account locked…",
            "Open: Move MFA to a new phone…",
        ]
        .iter()
        .map(|t| pos_of(&frame, t).expect("each title painted on one line"))
        .collect();
        assert!(rows[0].y < rows[1].y && rows[1].y < rows[2].y, "{rows:?}");
    }

    #[test]
    fn image_draws_placeholder_not_fetch() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Image {
                alt: Some("Team photo".into()),
                url: Some("https://example.com/a.png".into()),
            }],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&frame);
        assert!(painted.iter().any(|(t, _)| t == "Team photo"));
        assert!(painted.iter().any(|(t, _)| t == "Open image"));
        assert_eq!(frame.textures, 0);
        let mut flat = Vec::new();
        frame.shapes.iter().for_each(|s| flatten(s, &mut flat));
        assert!(!flat.iter().any(|s| matches!(s, Shape::Mesh(_))));
        assert!(actions.is_empty());
    }

    #[test]
    fn image_without_web_url_has_no_open_link() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Image {
                alt: None,
                url: Some("data:image/png;base64,AAAA".into()),
            }],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        assert!(painted.iter().any(|(t, _)| t == "Image"));
        assert!(!painted.iter().any(|(t, _)| t == "Open image"));
    }

    #[test]
    fn unsupported_shows_open_in_teams_hint() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Unsupported("Input.Text".into())],
            actions: vec![CardAction::Unsupported {
                title: "Submit".into(),
            }],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        let hints = painted.iter().filter(|(t, _)| t == HINT).count();
        assert_eq!(hints, 2);
        assert!(!painted.iter().any(|(t, _)| t == "Submit"));
    }

    #[test]
    fn sizes_map_to_points() {
        assert_eq!(size_points(TextSize::Small), 12.0);
        assert_eq!(size_points(TextSize::Default), 13.0);
        assert_eq!(size_points(TextSize::Medium), 15.0);
        assert_eq!(size_points(TextSize::Large), 18.0);
        assert_eq!(size_points(TextSize::ExtraLarge), 20.0);

        let ctx = new_ctx();
        let sized = |t: &str, size| Element::Text {
            text: t.into(),
            size,
            bold: false,
            subtle: false,
            markdown: true,
        };
        let card = Card {
            body: vec![
                sized("s", TextSize::Small),
                sized("d", TextSize::Default),
                sized("m", TextSize::Medium),
                sized("l", TextSize::Large),
                sized("x", TextSize::ExtraLarge),
                text("plain"),
            ],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        let size_of = |t: &str| painted.iter().find(|(p, _)| p == t).unwrap().1;
        assert_eq!(size_of("s"), 12.0);
        assert_eq!(size_of("d"), 13.0);
        assert_eq!(size_of("m"), 15.0);
        assert_eq!(size_of("l"), 18.0);
        assert_eq!(size_of("x"), 20.0);
    }

    #[test]
    fn facts_columns_and_containers_draw_their_text() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![
                Element::Facts(vec![("Owner".into(), "Ana".into())]),
                Element::Columns(vec![vec![text("left")], vec![text("right")]]),
                Element::Container(vec![text("inside")]),
            ],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        for want in ["Owner", "Ana", "left", "right", "inside"] {
            assert!(painted.iter().any(|(t, _)| t == want), "{want}");
        }
    }
}
