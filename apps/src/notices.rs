// Transient messages belong to the window, never to session history.
use super::{AppWindow, Notice};
use slint::{Model, SharedString, VecModel};
use std::rc::Rc;

pub(super) fn bind(ui: &AppWindow) {
    let cards = Rc::new(VecModel::<Notice>::default());
    ui.set_notices(cards.clone().into());
    let queue = cards.clone();
    ui.on_notify(move |text, error| {
        if text.is_empty() {
            return;
        }
        // A persistent failure (e.g. a failed autosave) needs one card.
        if let Some(i) = queue
            .iter()
            .position(|n| n.body == text && n.failed == error)
        {
            queue.remove(i);
        }
        if queue.row_count() >= 3 {
            queue.remove(2);
        }
        queue.insert(
            0,
            Notice {
                preview: text.lines().next().unwrap_or_default().into(),
                body: text,
                failed: error,
            },
        );
    });
    ui.on_dismiss_notice(move |i| {
        if (i as usize) < cards.row_count() {
            cards.remove(i as usize);
        }
    });
}

impl AppWindow {
    pub(crate) fn info(&self, text: SharedString) {
        self.invoke_notify(text, false);
    }
    pub(crate) fn warn(&self, text: SharedString) {
        self.invoke_notify(text, true);
    }
}
