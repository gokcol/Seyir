//! The Mac App Store handles updates. Keep the offline What's New card.
use eframe::egui;

#[path = "version.rs"]
mod version;
pub(crate) use version::version_number;

#[derive(Default)]
pub(crate) struct State {}

impl State {
    pub(crate) fn show(&mut self, _ui: &mut egui::Ui, _frame: &eframe::Frame) {
        #[cfg(mac_app_store)]
        _ui.small(format!(
            "{} · Mac App Store",
            crate::i18n::tr("Update source")
        ));
    }
}
