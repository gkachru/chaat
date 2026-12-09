//! The unread count on Chaat's dock icon, through the launcher entry
//! interface Ubuntu Dock reads (`com.canonical.Unity.LauncherEntry`). It
//! carries a count only, so the status stays on the tray item.

use std::collections::HashMap;
use std::sync::mpsc;

/// The desktop entry the dock matches the count to (packaging/linux).
const APP_URI: &str = "application://chaat.desktop";
const PATH: &str = "/app/chaat/Chaat/LauncherEntry";
const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";

/// Sends counts to the session bus from a thread of its own, so the
/// interface never waits on D-Bus.
pub struct Dock {
    counts: Option<mpsc::Sender<usize>>,
    shown: Option<usize>,
}

impl Dock {
    pub fn new() -> Self {
        Self {
            counts: None,
            shown: None,
        }
    }

    /// Shows `unread` on the dock icon when it changed.
    pub fn show(&mut self, unread: usize) {
        if self.shown == Some(unread) {
            return;
        }
        self.shown = Some(unread);
        if self.counts.is_none() {
            self.counts = spawn();
        }
        if let Some(counts) = &self.counts
            && counts.send(unread).is_err()
        {
            self.counts = None;
        }
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn() -> Option<mpsc::Sender<usize>> {
    let (sender, receiver) = mpsc::channel::<usize>();
    std::thread::Builder::new()
        .name("chaat-dock".into())
        .spawn(move || {
            let connection = match zbus::blocking::Connection::session() {
                Ok(connection) => connection,
                Err(_) => {
                    log::debug!("dock count: no session bus");
                    return;
                }
            };
            while let Ok(mut unread) = receiver.recv() {
                // Only the newest count matters.
                while let Ok(newer) = receiver.try_recv() {
                    unread = newer;
                }
                let count = i64::try_from(unread).unwrap_or(i64::MAX);
                let properties: HashMap<&str, zbus::zvariant::Value> = HashMap::from([
                    ("count", zbus::zvariant::Value::from(count)),
                    ("count-visible", zbus::zvariant::Value::from(unread > 0)),
                ]);
                if connection
                    .emit_signal(
                        None::<&str>,
                        PATH,
                        INTERFACE,
                        "Update",
                        &(APP_URI, properties),
                    )
                    .is_err()
                {
                    log::debug!("dock count not sent");
                }
            }
        })
        .ok()?;
    Some(sender)
}
