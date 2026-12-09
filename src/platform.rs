//! Desktop integration: the app icon, the tray item, one running copy.

use std::sync::mpsc;

use crate::backend::Waker;

const ICON_SVG: &[u8] = include_bytes!("../packaging/icons/chaat.svg");
const TRAY_SVG: &[u8] = include_bytes!("../packaging/icons/tray-template.svg");

/// Rasterizes an SVG into square RGBA pixels.
fn rasterize(svg: &[u8], size: usize) -> Vec<u8> {
    let Some(pixmap) = render(svg, size) else {
        return vec![0; size * size * 4];
    };
    // tiny-skia stores premultiplied alpha; icons want straight alpha.
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// The app icon, `size` pixels square, to draw on (`app_icon`).
pub(crate) fn icon_pixmap(size: usize) -> Option<resvg::tiny_skia::Pixmap> {
    render(ICON_SVG, size)
}

fn render(svg: &[u8], size: usize) -> Option<resvg::tiny_skia::Pixmap> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg, &options).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size as u32, size as u32)?;
    let view = tree.size();
    let scale = size as f32 / view.width().max(view.height());
    let dx = (size as f32 - view.width() * scale) / 2.0;
    let dy = (size as f32 - view.height() * scale) / 2.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}

pub fn icon_rgba(size: usize) -> Vec<u8> {
    rasterize(ICON_SVG, size)
}

pub(crate) fn tray_template_rgba(size: usize) -> Vec<u8> {
    rasterize(TRAY_SVG, size)
}

pub fn window_icon() -> egui::IconData {
    let size = 256;
    egui::IconData {
        rgba: icon_rgba(size),
        width: size as u32,
        height: size as u32,
    }
}

/// The tray item: StatusNotifier on Linux, the notification area on
/// Windows, the menu bar on macOS.
pub fn tray(waker: &Waker) -> Option<fastframe_tray::Tray> {
    use fastframe_tray::{Config, MenuItem, Tray};
    let waker = waker.clone();
    Tray::spawn(
        Config {
            id: "chaat",
            title: "Chaat".into(),
            icon: icon_rgba,
            template_icon: Some(tray_template_rgba),
            // The icon changes with the person's status (`app_icon`); a
            // panel that has the icon's name would draw that instead.
            themed_icon: false,
            menu_on_click: false,
            menu: vec![
                MenuItem::action("show", "Open Chaat"),
                MenuItem::Separator,
                MenuItem::action("quit", "Quit Chaat"),
            ],
        },
        move || waker.wake(),
    )
}

/// One running copy per user. A second launch asks the first to show its
/// window and exits. Returns the guard to keep, and the requests the first
/// copy receives; `None` when another copy took the request.
pub fn single_instance(
    waker: &Waker,
) -> Option<(Option<fastframe_instance::Guard>, mpsc::Receiver<String>)> {
    use fastframe_instance::{Claim, Slot};
    let (sender, receiver) = mpsc::channel();
    let waker = waker.clone();
    let slot = Slot::new(crate::APP_ID);
    match slot.claim("show", move |request| {
        let _ = sender.send(request.to_owned());
        waker.wake();
        Some("ok".to_owned())
    }) {
        Claim::First(guard) => Some((Some(guard), receiver)),
        Claim::Running(_) | Claim::Declined | Claim::Unanswered => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icons_rasterize_with_opaque_pixels() {
        let pixels = super::icon_rgba(64);
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert!(pixels.chunks(4).any(|p| p[3] == 255));
        let tray = super::tray_template_rgba(32);
        assert!(tray.chunks(4).any(|p| p[3] > 0));
    }
}
