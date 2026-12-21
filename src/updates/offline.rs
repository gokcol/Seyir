//! The Mac App Store handles updates. Keep the offline What's New card.
use eframe::egui;

#[path = "version.rs"]
mod version;
pub(crate) use version::version_number;

#[derive(Default)]
pub(crate) struct State {}

impl State {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, _frame: &eframe::Frame) {
        ui.strong(concat!("Seyir ", env!("CARGO_PKG_VERSION")));
        #[cfg(mac_app_store)]
        ui.weak(format!(
            "{} · Mac App Store",
            crate::i18n::tr("Update source")
        ));
    }
}
