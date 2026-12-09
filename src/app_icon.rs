//! What the app's icon says outside the window, as Teams does: the number
//! of unread chats on the taskbar (Windows) or the dock (Ubuntu), the
//! person's status as a dot on the taskbar when nothing is unread, and the
//! status on the tray item.
//!
//! The state is plain data ([`AppIcon`]); the pictures are drawn here; the
//! platform parts (`taskbar` on Windows, `dock` on Linux) only hand them to the desktop.

use resvg::tiny_skia::{BlendMode, Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

use crate::model::Availability;

#[cfg(target_os = "linux")]
pub mod dock;
#[cfg(target_os = "windows")]
pub mod taskbar;

/// Unread chats across every account, and the active account's status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppIcon {
    pub unread: usize,
    pub status: Availability,
}

/// The one small picture Windows lays over the taskbar button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Unread(usize),
    Status(Availability),
}

impl AppIcon {
    /// Unread wins, as in Teams; then the status, when Chaat knows it.
    pub fn overlay(self) -> Overlay {
        if self.unread > 0 {
            Overlay::Unread(self.unread)
        } else if self.status == Availability::Unknown {
            Overlay::None
        } else {
            Overlay::Status(self.status)
        }
    }

    /// The tray item's tooltip: its title, then what it shows.
    pub fn tooltip(self) -> String {
        let mut detail = Vec::new();
        if self.status != Availability::Unknown {
            detail.push(self.status.label().to_owned());
        }
        match self.unread {
            0 => {}
            1 => detail.push("1 unread chat".to_owned()),
            n => detail.push(format!("{n} unread chats")),
        }
        if detail.is_empty() {
            "Chaat".to_owned()
        } else {
            format!("Chaat\n{}", detail.join(" · "))
        }
    }

    /// Words for screen readers on the taskbar overlay.
    pub fn overlay_description(self) -> String {
        match self.overlay() {
            Overlay::None => String::new(),
            Overlay::Unread(1) => "1 unread chat".to_owned(),
            Overlay::Unread(n) => format!("{n} unread chats"),
            Overlay::Status(status) => status.label().to_owned(),
        }
    }
}

/// How a status dot looks: its colour and the mark inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Solid,
    /// Do not disturb: a white bar across.
    Bar,
    /// Offline: a ring.
    Ring,
}

fn dot_style(status: Availability) -> Option<(Color, Mark)> {
    let palette = crate::theme::Palette::dark();
    let mark = match status {
        Availability::DoNotDisturb => Mark::Bar,
        Availability::Offline => Mark::Ring,
        Availability::Unknown => return None,
        _ => Mark::Solid,
    };
    let c = palette.presence(status);
    Some((Color::from_rgba8(c.r(), c.g(), c.b(), 255), mark))
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    paint
}

fn circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, paint: &Paint) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        pixmap.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Draws a status dot centred at (`cx`, `cy`).
fn draw_dot(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, status: Availability) {
    let Some((color, mark)) = dot_style(status) else {
        return;
    };
    circle(pixmap, cx, cy, r, &paint(color));
    let white = paint(Color::WHITE);
    match mark {
        Mark::Solid => {}
        Mark::Bar => {
            // A path, not fill_rect: see the badge digits.
            if let Some(bar) = Rect::from_xywh(cx - r * 0.55, cy - r * 0.16, r * 1.1, r * 0.32) {
                pixmap.fill_path(
                    &PathBuilder::from_rect(bar),
                    &white,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        Mark::Ring => circle(pixmap, cx, cy, r * 0.55, &white),
    }
}

/// Straight-alpha RGBA, as the desktops take it.
fn rgba(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// The app icon with a status dot in its lower right corner, cut out of
/// the icon so it reads on any background.
pub fn icon_with_status(size: usize, status: Availability) -> Vec<u8> {
    let Some(mut pixmap) = crate::platform::icon_pixmap(size) else {
        return vec![0; size * size * 4];
    };
    let s = size as f32;
    let r = s * 0.22;
    let (cx, cy) = (s - r - s * 0.02, s - r - s * 0.02);
    if dot_style(status).is_some() {
        let clear = Paint {
            blend_mode: BlendMode::Clear,
            anti_alias: true,
            ..Paint::default()
        };
        circle(&mut pixmap, cx, cy, r + s * 0.06, &clear);
        draw_dot(&mut pixmap, cx, cy, r, status);
    }
    rgba(&pixmap)
}

/// 3×5 digits and a plus, a row of three bits each, top row first.
const GLYPHS: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b010, 0b010, 0b010], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
    [0b000, 0b010, 0b111, 0b010, 0b000], // +
];

/// What the badge spells: the count up to 9, then "9+".
pub fn badge_text(count: usize) -> String {
    if count > 9 {
        "9+".to_owned()
    } else {
        count.to_string()
    }
}

/// The taskbar overlay, `size` pixels square: a red badge with the count,
/// or a status dot. `None` for no overlay.
pub fn overlay_rgba(overlay: Overlay, size: usize) -> Option<Vec<u8>> {
    let mut pixmap = Pixmap::new(size as u32, size as u32)?;
    let s = size as f32;
    match overlay {
        Overlay::None => return None,
        Overlay::Status(status) => {
            dot_style(status)?;
            draw_dot(&mut pixmap, s / 2.0, s / 2.0, s / 2.0, status);
        }
        Overlay::Unread(count) => {
            let red = crate::theme::Palette::dark().danger;
            circle(
                &mut pixmap,
                s / 2.0,
                s / 2.0,
                s / 2.0,
                &paint(Color::from_rgba8(red.r(), red.g(), red.b(), 255)),
            );
            let glyphs: Vec<usize> = badge_text(count)
                .chars()
                .map(|c| c.to_digit(10).map_or(10, |d| d as usize))
                .collect();
            let columns = (glyphs.len() * 4 - 1) as f32;
            // Whole pixels: sharper, and tiny-skia trips on anti-aliased
            // rectangles with fractional edges this small.
            let cell = (s * 0.56 / 5.0).min(s * 0.74 / columns).floor().max(1.0);
            let left = ((s - columns * cell) / 2.0).round();
            let top = ((s - 5.0 * cell) / 2.0).round();
            let mut white = paint(Color::WHITE);
            white.anti_alias = false;
            for (index, glyph) in glyphs.iter().enumerate() {
                for (row, bits) in GLYPHS[*glyph].iter().enumerate() {
                    for column in 0..3 {
                        if bits & (0b100 >> column) == 0 {
                            continue;
                        }
                        let x = left + (index * 4 + column) as f32 * cell;
                        let y = top + row as f32 * cell;
                        if let Some(rect) = Rect::from_xywh(x, y, cell, cell) {
                            pixmap.fill_rect(rect, &white, Transform::identity(), None);
                        }
                    }
                }
            }
        }
    }
    Some(rgba(&pixmap))
}

/// The tray's icon for a status: one function each, since the tray takes
/// plain function pointers.
pub fn tray_icon(status: Availability) -> fastframe_tray::DrawIcon {
    fn available(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::Available)
    }
    fn busy(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::Busy)
    }
    fn do_not_disturb(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::DoNotDisturb)
    }
    fn be_right_back(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::BeRightBack)
    }
    fn away(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::Away)
    }
    fn offline(size: usize) -> Vec<u8> {
        icon_with_status(size, Availability::Offline)
    }
    match status {
        Availability::Available => available,
        Availability::Busy => busy,
        Availability::DoNotDisturb => do_not_disturb,
        Availability::BeRightBack => be_right_back,
        Availability::Away => away,
        Availability::Offline => offline,
        Availability::Unknown => crate::platform::icon_rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn unread_wins_over_the_status_on_the_taskbar() {
        let busy = AppIcon {
            unread: 0,
            status: Availability::Busy,
        };
        assert_eq!(busy.overlay(), Overlay::Status(Availability::Busy));
        let unread = AppIcon { unread: 3, ..busy };
        assert_eq!(unread.overlay(), Overlay::Unread(3));
        assert_eq!(AppIcon::default().overlay(), Overlay::None);
    }

    #[test]
    fn the_tooltip_says_the_status_and_the_unread_chats() {
        assert_eq!(AppIcon::default().tooltip(), "Chaat");
        let icon = AppIcon {
            unread: 2,
            status: Availability::Away,
        };
        assert_eq!(icon.tooltip(), "Chaat\nAway · 2 unread chats");
        assert_eq!(icon.overlay_description(), "2 unread chats");
        let one = AppIcon {
            unread: 1,
            status: Availability::Unknown,
        };
        assert_eq!(one.tooltip(), "Chaat\n1 unread chat");
    }

    #[test]
    fn the_badge_counts_to_nine() {
        assert_eq!(badge_text(4), "4");
        assert_eq!(badge_text(9), "9");
        assert_eq!(badge_text(10), "9+");
    }

    #[test]
    fn the_unread_badge_is_red_with_white_digits() {
        let size = 32;
        let rgba = overlay_rgba(Overlay::Unread(12), size).unwrap();
        assert_eq!(rgba.len(), size * size * 4);
        let red = crate::theme::Palette::dark().danger;
        assert_eq!(pixel(&rgba, size, 16, 3), [red.r(), red.g(), red.b(), 255]);
        assert!(
            rgba.chunks(4).any(|p| p == [255, 255, 255, 255]),
            "the digits are drawn"
        );
        assert_eq!(pixel(&rgba, size, 0, 0)[3], 0, "the corners stay clear");
        assert!(overlay_rgba(Overlay::None, size).is_none());
        assert!(overlay_rgba(Overlay::Status(Availability::Unknown), size).is_none());
    }

    #[test]
    fn the_status_dot_takes_the_presence_colour() {
        let size = 64;
        let green = crate::theme::Palette::dark().presence(Availability::Available);
        let icon = icon_with_status(size, Availability::Available);
        let centre = size - (size as f32 * 0.24) as usize;
        assert_eq!(
            pixel(&icon, size, centre, centre),
            [green.r(), green.g(), green.b(), 255]
        );
        let busy = overlay_rgba(Overlay::Status(Availability::Busy), 16).unwrap();
        let red = crate::theme::Palette::dark().presence(Availability::Busy);
        assert_eq!(pixel(&busy, 16, 8, 3), [red.r(), red.g(), red.b(), 255]);
        let dnd = overlay_rgba(Overlay::Status(Availability::DoNotDisturb), 32).unwrap();
        assert_eq!(pixel(&dnd, 32, 16, 16), [255, 255, 255, 255], "the bar");
    }

    #[test]
    fn every_picture_draws_at_every_size() {
        // tiny-skia asserts on some anti-aliased shapes; Windows asks for
        // its small icon size, which follows the display scale.
        let statuses = [
            Availability::Available,
            Availability::Busy,
            Availability::DoNotDisturb,
            Availability::BeRightBack,
            Availability::Away,
            Availability::Offline,
        ];
        for size in 8..=64 {
            for count in [1, 7, 9, 10, 250] {
                assert!(overlay_rgba(Overlay::Unread(count), size).is_some());
            }
            for status in statuses {
                assert!(overlay_rgba(Overlay::Status(status), size).is_some());
                assert_eq!(icon_with_status(size, status).len(), size * size * 4);
            }
        }
    }

    #[test]
    fn an_unknown_status_leaves_the_icon_alone() {
        assert_eq!(
            icon_with_status(32, Availability::Unknown),
            crate::platform::icon_rgba(32)
        );
        for status in [
            Availability::Available,
            Availability::Busy,
            Availability::DoNotDisturb,
            Availability::BeRightBack,
            Availability::Away,
            Availability::Offline,
        ] {
            assert_eq!(tray_icon(status)(24), icon_with_status(24, status));
        }
    }
}
