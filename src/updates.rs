//! Release discovery runs off the UI thread. The user opens the update source.
use crate::i18n::tr;
use crate::viewer::panel_ui::{Glyph, dialog_button};
use eframe::egui;
use std::{sync::mpsc, thread};

#[cfg(target_os = "macos")]
mod github;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{open_review, store_install};

#[cfg(target_os = "macos")]
pub(crate) const RELEASES_URL: &str = "https://github.com/gokcol/Seyir/releases";
#[cfg(any(windows, test))]
const STORE_PRODUCT_ID: &str = "9N817551Z1JQ";

mod version;
pub(crate) use version::version_number;

#[derive(Debug)]
enum Update {
    Current,
    #[cfg(target_os = "macos")]
    Available {
        version: String,
        url: String,
    },
    #[cfg(any(windows, test))]
    StoreUpdateAvailable,
    #[cfg(any(windows, test))]
    StoreInstallRequired,
}

type CheckResult = Result<Update, String>;

#[derive(Default)]
pub(crate) struct State {
    pending: Option<mpsc::Receiver<CheckResult>>,
    result: Option<CheckResult>,
    #[cfg(target_os = "windows")]
    open_error: Option<String>,
}

impl State {
    fn start(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        #[cfg(target_os = "windows")]
        let parent = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            self.open_error = None;
            frame
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                    _ => None,
                })
        };
        #[cfg(not(target_os = "windows"))]
        let _ = frame;
        self.result = None;
        match thread::Builder::new()
            .name("seyir-update-check".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                let result = github::check();
                #[cfg(target_os = "windows")]
                let result = windows::check(parent);
                let _ = sender.send(result);
                ctx.request_repaint();
            }) {
            Ok(_) => self.pending = Some(receiver),
            Err(_) => self.result = Some(Err("Could not start the update check.".into())),
        }
    }

    fn poll(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        self.result = Some(match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The update check stopped. Try again.".into())
            }
        });
        self.pending = None;
    }

    #[cfg(any(windows, test))]
    fn store_button(&self, ui: &mut egui::Ui) -> Option<String> {
        if self.pending.is_some() || !matches!(self.result, Some(Ok(Update::StoreUpdateAvailable)))
        {
            return None;
        }
        ui.add_space(6.);
        dialog_button(ui, Glyph::Reveal, "View Seyir in Microsoft Store", true)
            .clicked()
            .then(|| format!("ms-windows-store://pdp/?ProductId={STORE_PRODUCT_ID}"))
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        self.poll();
        #[cfg(target_os = "macos")]
        let source = "GitHub Releases";
        #[cfg(target_os = "windows")]
        let source = "Microsoft Store";
        ui.small(format!("{} · {source}", tr("Update source")));
        ui.add_space(3.);
        if self.pending.is_some() {
            ui.spinner();
            ui.label(tr("Checking for updates…"));
        } else if dialog_button(ui, Glyph::Refresh, "Check for Updates", true).clicked() {
            self.start(ui.ctx(), frame);
        }

        if let Some(result) = &self.result {
            ui.add_space(6.);
            match result {
                Ok(Update::Current) => {
                    ui.label(tr("Seyir is up to date."));
                }
                #[cfg(target_os = "macos")]
                Ok(Update::Available { version, .. }) => {
                    ui.strong(format!("{} · Seyir {version}", tr("Update available")));
                }
                #[cfg(any(windows, test))]
                Ok(Update::StoreUpdateAvailable) => {
                    ui.strong(tr("A Seyir update is available in Microsoft Store."));
                }
                #[cfg(any(windows, test))]
                Ok(Update::StoreInstallRequired) => {
                    crate::i18n::paragraph(
                        ui,
                        "In-app update detection requires a Microsoft Store installation of Seyir.",
                        false,
                    );
                }
                Err(message) => {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
            }
        }

        #[cfg(target_os = "macos")]
        if let Some(Ok(Update::Available { url, .. })) = &self.result
            && dialog_button(ui, Glyph::Reveal, "View release", true).clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(uri) = self.store_button(ui) {
                self.open_error = windows::open_store_uri(&uri).err();
            }
            if let Some(message) = &self.open_error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use egui::{Event, Modifiers, PointerButton, Shape};

    // Exercise the same button as Windows without launching an external app.
    fn check_button(state: &State, label: &str, expected: &str) {
        let ctx = egui::Context::default();
        crate::theme::install_ui_font(&ctx, false);
        let frame = |events| {
            let mut link = None;
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(264.);
                        link = state.store_button(ui);
                    });
                },
            );
            (out, link)
        };
        let (out, link) = frame(vec![]);
        assert!(
            link.is_none(),
            "Checking must never launch the Store automatically"
        );
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == tr(label) => {
                    assert!(!t.galley.elided, "{}", tr(label));
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {}", tr(label)));
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        assert!(
            frame(vec![Event::PointerMoved(pos), button(true)])
                .1
                .is_none()
        );
        assert_eq!(frame(vec![button(false)]).1.as_deref(), Some(expected));
    }

    fn no_store_button(state: &State) {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let before = ui.cursor();
                assert!(state.store_button(ui).is_none());
                assert_eq!(before, ui.cursor());
            });
        });
    }

    #[test]
    fn store_update_opens_seyir_product_page_in_all_languages() {
        let (sender, receiver) = mpsc::channel();
        let mut state = State {
            pending: Some(receiver),
            ..Default::default()
        };
        state.poll();
        no_store_button(&state);
        sender.send(Ok(Update::StoreUpdateAvailable)).unwrap();
        state.poll();
        assert!(state.pending.is_none());
        for &language in Language::ALL {
            language.activate();
            check_button(
                &state,
                "View Seyir in Microsoft Store",
                "ms-windows-store://pdp/?ProductId=9N817551Z1JQ",
            );
        }
        Language::English.activate();
    }

    #[test]
    fn manual_check_status_and_retry_do_not_launch_an_update_source() {
        let ctx = egui::Context::default();
        let frame = eframe::Frame::_new_kittest();
        let draw = |state: &mut State| {
            let mut labels = Vec::new();
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(380.);
                    ui.vertical_centered(|ui| state.show(ui, &frame));
                });
            });
            assert!(
                !output
                    .platform_output
                    .commands
                    .iter()
                    .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
            );
            for shape in output.shapes {
                if let Shape::Text(t) = shape.shape {
                    labels.push(t.galley.text().to_string());
                }
            }
            labels
        };
        let mut state = State::default();
        let initial = draw(&mut state);
        assert!(state.pending.is_none());
        assert!(initial.iter().any(|s| s == tr("Check for Updates")));
        let (tx, rx) = mpsc::channel();
        state.pending = Some(rx);
        let pending = draw(&mut state);
        assert!(pending.iter().any(|s| s == tr("Checking for updates…")));
        assert!(!pending.iter().any(|s| s == tr("Check for Updates")));
        tx.send(Err("Offline".into())).unwrap();
        let failed = draw(&mut state);
        assert!(failed.iter().any(|s| s == "Offline"));
        assert!(failed.iter().any(|s| s == tr("Check for Updates")));
        state.result = Some(Ok(Update::Current));
        let current = draw(&mut state);
        assert!(current.iter().any(|s| s == tr("Seyir is up to date.")));
        assert!(!current.iter().any(|s| s == tr("View release")));
        #[cfg(target_os = "macos")]
        {
            state.result = Some(Ok(Update::Available {
                version: "9.0.0".into(),
                url: format!("{RELEASES_URL}/tag/v9.0.0"),
            }));
            let available = draw(&mut state);
            assert!(available.iter().any(|s| s.contains("9.0.0")));
            assert!(available.iter().any(|s| s == tr("View release")));
        }
    }

    #[test]
    fn no_store_link_without_a_confirmed_update() {
        for result in [
            None,
            Some(Ok(Update::Current)),
            Some(Ok(Update::StoreInstallRequired)),
            Some(Err("Offline".into())),
        ] {
            let state = State {
                result,
                ..Default::default()
            };
            no_store_button(&state);
        }
    }
}
