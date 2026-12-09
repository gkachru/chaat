//! The overlay on Chaat's taskbar button (`ITaskbarList3::SetOverlayIcon`).

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};
use windows::core::PCWSTR;

use super::{AppIcon, Overlay};

/// One window's taskbar button. Made again for each new window.
pub struct Taskbar {
    window: HWND,
    list: Option<ITaskbarList3>,
    /// What the button shows; `None` until a change went through.
    shown: Option<Overlay>,
}

impl Taskbar {
    /// `window` is the raw `HWND` of Chaat's window.
    pub fn new(window: isize) -> Self {
        Self {
            window: HWND(window as *mut _),
            list: None,
            shown: None,
        }
    }

    /// Shows `icon`'s overlay when it differs from what the button shows.
    /// A failed change is tried again on the next call: the button may not
    /// exist yet right after the window opens.
    pub fn show(&mut self, icon: AppIcon) {
        let overlay = icon.overlay();
        if self.shown == Some(overlay) {
            return;
        }
        if self.list.is_none() {
            self.list = connect();
        }
        let Some(list) = &self.list else { return };
        let size = usize::try_from(unsafe { GetSystemMetrics(SM_CXSMICON) })
            .ok()
            .filter(|s| (8..=256).contains(s))
            .unwrap_or(16);
        let picture = super::overlay_rgba(overlay, size).and_then(|rgba| make_icon(&rgba, size));
        let description: Vec<u16> = icon
            .overlay_description()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let result = unsafe {
            list.SetOverlayIcon(
                self.window,
                picture.unwrap_or_default(),
                PCWSTR(description.as_ptr()),
            )
        };
        if let Some(picture) = picture {
            // The taskbar keeps its own copy.
            let _ = unsafe { DestroyIcon(picture) };
        }
        match result {
            Ok(()) => self.shown = Some(overlay),
            Err(error) => log::debug!("taskbar overlay not set: {:#x}", error.code().0),
        }
    }
}

fn connect() -> Option<ITaskbarList3> {
    // winit has already made this an apartment thread; this only makes sure.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let list: ITaskbarList3 =
        match unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) } {
            Ok(list) => list,
            Err(error) => {
                log::warn!("taskbar unavailable: {:#x}", error.code().0);
                return None;
            }
        };
    unsafe { list.HrInit() }.ok()?;
    Some(list)
}

/// An icon from straight-alpha RGBA, `size` pixels square.
fn make_icon(rgba: &[u8], size: usize) -> Option<HICON> {
    // A 32-bit bitmap is BGRA, top row first.
    let bgra: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let side = i32::try_from(size).ok()?;
    unsafe {
        let color = CreateBitmap(side, side, 1, 32, Some(bgra.as_ptr().cast()));
        let mask = CreateBitmap(side, side, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}
