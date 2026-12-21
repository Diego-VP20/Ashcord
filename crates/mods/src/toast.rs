//! Toasts from Discord's own threads.
//!
//! Showing a toast writes to the overlay's pipe, which could wait if the
//! overlay is busy. Mods that run on Discord's networking or UI threads hand
//! their toasts to one thread of Ashcord's instead, so Discord never waits.

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use ashcord_ui::protocol::Toast;

static QUEUE: Mutex<Option<Sender<Toast>>> = Mutex::new(None);

/// Shows `toast` soon, without waiting.
pub fn show(toast: Toast) {
    log::debug!(
        "toast: queued one ({} + {} chars)",
        toast.title.chars().count(),
        toast.body.chars().count()
    );
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let sender = queue.get_or_insert_with(|| {
        let (send, receive) = channel::<Toast>();
        let started = std::thread::Builder::new()
            .name("ashcord-toasts".into())
            .spawn(move || {
                for toast in receive {
                    ashcord_ui::ui().toast(toast);
                }
            });
        if let Err(e) = started {
            log::warn!("toast: no thread for toasts: {e}");
        }
        send
    });
    if sender.send(toast).is_err() {
        log::warn!("toast: the toast thread is gone");
        *queue = None;
    }
}
