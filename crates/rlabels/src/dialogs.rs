//! Native file dialogs (rfd: the xdg portal on Linux), at most one at a time: asking for another
//! while one is open does nothing.

use crate::Message;
use iced::Task;
use rfd::AsyncFileDialog;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static OPEN: AtomicBool = AtomicBool::new(false);

/// Clears [`OPEN`] when the dialog's future ends or is dropped.
struct Closed;

impl Drop for Closed {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
    }
}

/// Asks for a file to open; `to` turns the answer (`None`: cancelled) into a message.
pub fn pick_file(dialog: AsyncFileDialog, to: impl FnOnce(Option<PathBuf>) -> Message + Send + 'static) -> Task<Message> {
    run(dialog, false, to)
}

/// Asks where to save; `to` turns the answer (`None`: cancelled) into a message.
pub fn save_file(dialog: AsyncFileDialog, to: impl FnOnce(Option<PathBuf>) -> Message + Send + 'static) -> Task<Message> {
    run(dialog, true, to)
}

fn run(dialog: AsyncFileDialog, save: bool, to: impl FnOnce(Option<PathBuf>) -> Message + Send + 'static) -> Task<Message> {
    if OPEN.swap(true, Ordering::SeqCst) {
        return Task::none();
    }
    let guard = Closed;
    Task::perform(
        async move {
            let _guard = guard;
            let file = if save { dialog.save_file().await } else { dialog.pick_file().await };
            file.map(|f| f.path().to_owned())
        },
        to,
    )
}
