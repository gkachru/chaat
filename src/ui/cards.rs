//! Draws a parsed Adaptive Card (display only).

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2, vec2};

use crate::cards::markdown::{self, ListKind, Span};
use crate::cards::{Card, CardAction, Column, ColumnWidth, Element, TextSize};
use crate::model::Action;
use crate::theme;
use crate::ui::widgets;

const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;
const HINT: &str = "Open in Teams to use this part";
/// The hover text of a button Chaat can't run, which opens the message.
const IN_TEAMS: &str = "Opens in Teams";
/// The note under buttons that open the message in Teams.
const IN_TEAMS_ALL: &str =
    "These buttons work only in Teams. Clicking one opens this message there.";
const IN_TEAMS_ONE: &str = "This button works only in Teams. Clicking it opens this message there.";
/// Space a column without a natural width (facts, actions) asks for.
const MIN_COLUMN: f32 = 20.0;

/// Draws `card` in `width` points; links push actions. `teams_link` opens
/// the message in Teams: buttons Chaat can't run (submit, show card) open
/// it, the way the card's own client would let the person use them.
pub fn show(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    card: &Card,
    width: f32,
    teams_link: Option<&str>,
    actions: &mut Vec<Action>,
) {
    let ctx = Ctx {
        palette,
        teams_link,
    };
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
                ui.push_id(i, |ui| element_ui(ui, &ctx, element, actions));
            }
            if !card.actions.is_empty() {
                ui.push_id("card-actions", |ui| {
                    action_row(ui, &ctx, &card.actions, actions)
                });
            }
        });
}

struct Ctx<'a> {
    palette: &'a theme::Palette,
    teams_link: Option<&'a str>,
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

fn element_ui(ui: &mut egui::Ui, ctx: &Ctx, element: &Element, actions: &mut Vec<Action>) {
    let palette = ctx.palette;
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
                ui.push_id(i, |ui| element_ui(ui, ctx, child, actions));
            }
        }
        Element::Columns(columns) => {
            if columns.is_empty() {
                return;
            }
            let widths = column_widths(ui, columns, ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (c, (column, each)) in columns.iter().zip(widths).enumerate() {
                    if each <= 0.0 {
                        continue;
                    }
                    ui.push_id(c, |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(each, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(each);
                                for (i, child) in column.items.iter().enumerate() {
                                    ui.push_id(i, |ui| element_ui(ui, ctx, child, actions));
                                }
                            },
                        );
                    });
                }
            });
        }
        Element::Image {
            alt,
            url,
            width,
            height,
        } => image_ui(
            ui,
            palette,
            alt.as_deref(),
            url.as_deref(),
            *width,
            *height,
            actions,
        ),
        Element::Actions(list) => action_row(ui, ctx, list, actions),
        Element::Unsupported(_) => hint_ui(ui, palette),
    }
}

/// Point size of an Image without a declared size, like a photo.
const IMAGE_DEFAULT: Vec2 = vec2(240.0, 72.0);

/// An image is never fetched: a box of its declared size stands in for it,
/// labelled when there is room, and opens the image in the browser on a
/// click. A small one, like a logo beside a line, stays small.
fn image_ui(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    alt: Option<&str>,
    url: Option<&str>,
    width: Option<u16>,
    height: Option<u16>,
    actions: &mut Vec<Action>,
) {
    let label = alt.filter(|a| !a.is_empty()).unwrap_or("Image");
    let size = image_box(width, height, ui.available_width());
    let web = url.filter(|u| is_web(u));
    let sense = if web.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let radius = if size.y < 32.0 { 4 } else { 6 };
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        palette.panel,
        Stroke::new(1.0, palette.outline),
        egui::StrokeKind::Inside,
    );
    if size.y >= 32.0 && size.x >= 48.0 {
        let galley = ui.painter().layout(
            label.to_owned(),
            theme::regular(12.0),
            palette.secondary,
            (rect.width() - 12.0).max(10.0),
        );
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter()
            .with_clip_rect(rect)
            .galley(pos, galley, palette.secondary);
    }
    match web {
        Some(url) => {
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{label}. Click to open it in the browser."));
            widgets::on_click(&response, actions, Action::OpenUrl(url.to_owned()));
        }
        None => {
            response.on_hover_text(label);
        }
    }
}

/// The placeholder's size: the declared size (one side alone makes a
/// square), else [`IMAGE_DEFAULT`], never wider than `available`.
fn image_box(width: Option<u16>, height: Option<u16>, available: f32) -> Vec2 {
    let size = match (width, height) {
        (Some(w), Some(h)) => vec2(w.into(), h.into()),
        (Some(s), None) | (None, Some(s)) => vec2(s.into(), s.into()),
        (None, None) => IMAGE_DEFAULT,
    };
    let fit = available.max(1.0);
    if size.x > fit {
        vec2(fit, (size.y * fit / size.x).max(1.0))
    } else {
        size
    }
}

/// The width an element asks for when its column is `auto`: its text on
/// one line, or its image's declared size. `None` when it has none (facts,
/// buttons), and the column then shares what is left like `stretch`.
fn natural_width(ui: &egui::Ui, element: &Element) -> Option<f32> {
    match element {
        Element::Text {
            text,
            size,
            bold,
            markdown: md,
            ..
        } => {
            let points = size_points(*size);
            let font = if *bold {
                theme::bold(points)
            } else {
                theme::regular(points)
            };
            let text = if *md {
                markdown::plain(text)
            } else {
                text.clone()
            };
            let widest = text
                .lines()
                .map(|line| {
                    ui.painter()
                        .layout_no_wrap(line.to_owned(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                })
                .fold(0.0_f32, f32::max);
            // A rounding pixel, so the line does not wrap at its own width.
            Some(widest.ceil() + 1.0)
        }
        Element::Image { width, height, .. } => Some(image_box(*width, *height, f32::MAX).x),
        Element::Container(items) => items
            .iter()
            .map(|e| natural_width(ui, e))
            .try_fold(0.0_f32, |w, e| e.map(|e| w.max(e))),
        Element::Columns(columns) => columns
            .iter()
            .map(|c| {
                c.items
                    .iter()
                    .map(|e| natural_width(ui, e))
                    .try_fold(0.0_f32, |w, e| e.map(|e| w.max(e)))
            })
            .try_fold(0.0_f32, |w, c| c.map(|c| w + c + GAP))
            .map(|w| (w - GAP).max(0.0)),
        _ => None,
    }
}

/// Column widths in one pass, the way Adaptive Cards lays them out: fixed
/// and `auto` columns take their width, weighted ones share the rest. When
/// fixed and `auto` columns overflow, `auto` ones shrink in proportion and
/// their text wraps. Columns with no weighted sibling leave the rest empty.
fn column_widths(ui: &egui::Ui, columns: &[Column], available: f32) -> Vec<f32> {
    let room = (available - GAP * (columns.len() as f32 - 1.0)).max(0.0);
    let mut widths = vec![0.0_f32; columns.len()];
    let mut weights = vec![0.0_f32; columns.len()];
    let mut fixed = 0.0;
    let mut auto = 0.0;
    for (i, column) in columns.iter().enumerate() {
        match column.width {
            ColumnWidth::Pixels(px) => {
                widths[i] = f32::from(px);
                fixed += widths[i];
            }
            ColumnWidth::Auto => {
                let natural = column
                    .items
                    .iter()
                    .map(|e| natural_width(ui, e))
                    .try_fold(0.0_f32, |w, e| e.map(|e| w.max(e)));
                match natural {
                    Some(w) => {
                        widths[i] = w.max(1.0);
                        auto += widths[i];
                    }
                    None => weights[i] = 1.0,
                }
            }
            ColumnWidth::Weight(w) => weights[i] = f32::from(w),
        }
    }
    let total_weight: f32 = weights.iter().sum();
    let reserve = if total_weight > 0.0 { MIN_COLUMN } else { 0.0 };
    let over = fixed + auto + reserve - room;
    if over > 0.0 {
        // Auto columns give way first, then fixed ones.
        let auto_scale = if auto > 0.0 {
            ((auto - over) / auto).max(0.0)
        } else {
            0.0
        };
        let fixed_scale = if auto_scale == 0.0 && fixed > 0.0 {
            ((room - reserve) / fixed).clamp(0.0, 1.0)
        } else {
            1.0
        };
        for (i, column) in columns.iter().enumerate() {
            match column.width {
                ColumnWidth::Auto if weights[i] == 0.0 => {
                    widths[i] = (widths[i] * auto_scale).max(MIN_COLUMN.min(widths[i]))
                }
                ColumnWidth::Pixels(_) => widths[i] *= fixed_scale,
                _ => {}
            }
        }
    }
    let used: f32 = widths.iter().sum();
    let left = (room - used).max(0.0);
    if total_weight > 0.0 {
        for (w, weight) in widths.iter_mut().zip(&weights) {
            if *weight > 0.0 {
                *w = (left * weight / total_weight).max(MIN_COLUMN.min(left));
            }
        }
    }
    widths.iter().map(|w| w.floor()).collect()
}

/// The card's buttons side by side, wrapping to a new row the way Teams
/// does; a title wider than the card is cut short, never squeezed into a
/// column a letter wide. Buttons Chaat can't run open the message in Teams;
/// with no link to the message, they become the hint line.
fn action_row(ui: &mut egui::Ui, ctx: &Ctx, list: &[CardAction], actions: &mut Vec<Action>) {
    let palette = ctx.palette;
    let mut unsupported = false;
    let mut buttons: Vec<(&str, Action, Option<&str>)> = Vec::new();
    for action in list {
        match action {
            CardAction::OpenUrl { title, url } => {
                let label = if title.is_empty() { "Open" } else { title };
                buttons.push((label, Action::OpenUrl(url.clone()), None));
            }
            CardAction::Unsupported { title } => match ctx.teams_link {
                Some(link) if !title.trim().is_empty() => {
                    buttons.push((title, Action::OpenUrl(link.to_owned()), Some(IN_TEAMS)));
                }
                _ => unsupported = true,
            },
        }
    }
    if !buttons.is_empty() {
        let font = theme::medium(13.0);
        let pad = 2.0 * ui.spacing().button_padding.x + 2.0;
        let room = ui.available_width();
        let widths: Vec<f32> = buttons
            .iter()
            .map(|(label, ..)| {
                let text = ui
                    .painter()
                    .layout_no_wrap((*label).to_owned(), font.clone(), palette.text)
                    .size()
                    .x;
                (text + pad).ceil()
            })
            .collect();
        let mut rows: Vec<std::ops::Range<usize>> = Vec::new();
        let mut start = 0;
        let mut line = 0.0;
        for (i, w) in widths.iter().enumerate() {
            let need = if i == start { *w } else { line + GAP + w };
            if i > start && need > room {
                rows.push(start..i);
                start = i;
                line = *w;
            } else {
                line = need;
            }
        }
        rows.push(start..buttons.len());
        ui.vertical(|ui| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for i in row {
                        let (label, action, hover) = &buttons[i];
                        let response = ui
                            .push_id(i, |ui| widgets::secondary_button(ui, palette, label))
                            .inner;
                        let response = match hover {
                            Some(text) => response.on_hover_text(*text),
                            None => response,
                        };
                        widgets::on_click(&response, actions, action.clone());
                    }
                });
            }
        });
    }
    let in_teams: Vec<&str> = buttons
        .iter()
        .filter(|(_, _, hover)| hover.is_some())
        .map(|(label, ..)| *label)
        .collect();
    if !in_teams.is_empty() {
        let note = if in_teams.len() == buttons.len() {
            if in_teams.len() == 1 {
                IN_TEAMS_ONE.to_owned()
            } else {
                IN_TEAMS_ALL.to_owned()
            }
        } else {
            format!(
                "{} work only in Teams. Clicking one opens this message there.",
                and_list(&in_teams)
            )
        };
        text_ui(ui, palette, &note, 12.0, false, true);
    }
    if unsupported {
        hint_ui(ui, palette);
    }
}

/// `A`, `A and B`, `A, B and C`.
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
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
            show(ui, &palette, card, 400.0, Some(TEAMS), actions);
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

    const TEAMS: &str = "https://teams.microsoft.com/l/message/c/m";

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
                width: None,
                height: None,
            }],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let at = pos_of(&frame, "Team photo").expect("label painted");
        assert_eq!(frame.textures, 0);
        let mut flat = Vec::new();
        frame.shapes.iter().for_each(|s| flatten(s, &mut flat));
        assert!(!flat.iter().any(|s| matches!(s, Shape::Mesh(_))));
        assert!(actions.is_empty());
        // The placeholder itself opens the image in the browser.
        click(&ctx, &card, at, &mut actions);
        assert!(matches!(
            actions.as_slice(),
            [Action::OpenUrl(u)] if u == "https://example.com/a.png"
        ));
    }

    #[test]
    fn image_without_web_url_does_nothing_on_click() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Image {
                alt: None,
                url: Some("data:image/png;base64,AAAA".into()),
                width: None,
                height: None,
            }],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let at = pos_of(&frame, "Image").expect("label painted");
        click(&ctx, &card, at, &mut actions);
        assert!(actions.is_empty());
    }

    #[test]
    fn image_box_follows_declared_size() {
        assert_eq!(image_box(None, Some(20), 300.0), vec2(20.0, 20.0));
        assert_eq!(image_box(Some(40), Some(10), 300.0), vec2(40.0, 10.0));
        assert_eq!(image_box(None, None, 300.0), IMAGE_DEFAULT);
        assert_eq!(image_box(Some(600), Some(300), 300.0), vec2(300.0, 150.0));
    }

    #[test]
    fn small_image_has_no_label() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Image {
                alt: Some("logo".into()),
                url: None,
                width: None,
                height: Some(20),
            }],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        assert!(!painted.iter().any(|(t, _)| t == "logo"));
    }

    #[test]
    fn unsupported_body_shows_open_in_teams_hint() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![Element::Unsupported("Input.Text".into())],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        assert_eq!(painted.iter().filter(|(t, _)| t == HINT).count(), 1);
    }

    #[test]
    fn buttons_chaat_cannot_run_open_the_message_in_teams() {
        let ctx = new_ctx();
        let unsupported = |t: &str| CardAction::Unsupported { title: t.into() };
        let card = Card {
            body: vec![],
            actions: vec![
                unsupported("Resolve"),
                unsupported("Archive"),
                unsupported("Assign"),
            ],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&frame);
        assert!(!painted.iter().any(|(t, _)| t == HINT));
        assert!(painted.iter().any(|(t, _)| t == IN_TEAMS_ALL));
        let at: Vec<_> = ["Resolve", "Archive", "Assign"]
            .iter()
            .map(|t| pos_of(&frame, t).expect("button painted"))
            .collect();
        // One row, like Teams.
        assert!(at[0].x < at[1].x && at[1].x < at[2].x, "{at:?}");
        assert!((at[0].y - at[2].y).abs() < 0.5);
        click(&ctx, &card, at[1], &mut actions);
        assert!(matches!(actions.as_slice(), [Action::OpenUrl(u)] if u == TEAMS));
    }

    #[test]
    fn mixed_buttons_name_the_ones_that_open_teams() {
        let ctx = new_ctx();
        let card = Card {
            body: vec![],
            actions: vec![
                CardAction::OpenUrl {
                    title: "View".into(),
                    url: "https://example.com".into(),
                },
                CardAction::Unsupported {
                    title: "Resolve".into(),
                },
                CardAction::Unsupported {
                    title: "Assign".into(),
                },
            ],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let painted = texts(&run(&ctx, &card, vec![], &mut actions));
        assert!(painted.iter().any(|(t, _)| t
            == "Resolve and Assign work only in Teams. Clicking one opens this message there."));
        assert_eq!(and_list(&["A", "B", "C"]), "A, B and C");
    }

    #[test]
    fn without_a_message_link_unsupported_buttons_are_a_hint() {
        let ctx = new_ctx();
        let palette = theme::Palette::dark();
        let card = Card {
            body: vec![],
            actions: vec![CardAction::Unsupported {
                title: "Submit".into(),
            }],
        };
        let mut actions = Vec::new();
        let mut painted = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &palette, &card, 400.0, None, &mut actions);
            });
            out.textures_delta.clear();
            painted = out.shapes;
        }
        let frame = Frame1 {
            shapes: painted.into_iter().map(|c| c.shape).collect(),
            textures: 0,
        };
        let texts = texts(&frame);
        assert!(texts.iter().any(|(t, _)| t == HINT));
        assert!(!texts.iter().any(|(t, _)| t == "Submit"));
    }

    #[test]
    fn auto_columns_take_their_text_width_and_stretch_takes_the_rest() {
        let ctx = new_ctx();
        let col = |width, items| Column { width, items };
        let card = Card {
            body: vec![Element::Columns(vec![
                col(
                    ColumnWidth::Auto,
                    vec![Element::Image {
                        alt: None,
                        url: None,
                        width: None,
                        height: Some(20),
                    }],
                ),
                col(ColumnWidth::Auto, vec![text("short")]),
                col(ColumnWidth::Weight(1), vec![text("rest")]),
            ])],
            actions: vec![],
        };
        let mut actions = Vec::new();
        run(&ctx, &card, vec![], &mut actions);
        let frame = run(&ctx, &card, vec![], &mut actions);
        let short = pos_of(&frame, "short").unwrap();
        let rest = pos_of(&frame, "rest").unwrap();
        // "short" starts right after the 20-point image, not a third in.
        assert!(short.x < 100.0, "{short:?}");
        assert!(rest.x > short.x && rest.x < 200.0, "{rest:?}");
    }

    #[test]
    fn column_widths_fit_the_room() {
        let ctx = new_ctx();
        let col = |width| Column {
            width,
            items: vec![text("a fairly long line of text in an auto column")],
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let widths = column_widths(
                ui,
                &[
                    col(ColumnWidth::Auto),
                    col(ColumnWidth::Auto),
                    col(ColumnWidth::Weight(1)),
                ],
                300.0,
            );
            let total: f32 = widths.iter().sum::<f32>() + 2.0 * GAP;
            assert!(total <= 300.0 + 0.5, "{widths:?}");
            assert!(widths.iter().all(|w| *w >= MIN_COLUMN), "{widths:?}");

            let widths = column_widths(
                ui,
                &[col(ColumnWidth::Weight(1)), col(ColumnWidth::Weight(3))],
                400.0 + GAP,
            );
            assert_eq!(widths, [100.0, 300.0]);
            let widths = column_widths(ui, &[col(ColumnWidth::Pixels(50))], 400.0);
            assert_eq!(widths, [50.0]);
        });
        out.textures_delta.clear();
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
                Element::Columns(vec![
                    Column {
                        width: ColumnWidth::Weight(1),
                        items: vec![text("left")],
                    },
                    Column {
                        width: ColumnWidth::Auto,
                        items: vec![text("right")],
                    },
                ]),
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
