//! Manual and opt-in daily checks. No network request is made by the UI thread.
use super::{Edition, RELEASES_URL};
use crate::{
    i18n::tr,
    viewer::panel_ui::{Glyph, dialog_button},
};
use eframe::egui;
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(35);
#[derive(Debug)]
pub(super) enum Update {
    #[cfg(any(windows, feature = "github-updates", test))]
    Current,
    #[cfg(any(feature = "github-updates", test))]
    Available {
        version: String,
        build: Option<u64>,
        url: String,
    },
    #[cfg(any(windows, test))]
    StoreUpdateAvailable,
    #[cfg(any(windows, test))]
    StoreInstallRequired,
}

type Result = std::result::Result<Update, String>;

impl Edition {
    fn supported(self) -> bool {
        match self {
            Self::Direct => cfg!(feature = "github-updates"),
            #[cfg(any(windows, test))]
            Self::Microsoft => true,
            #[cfg(any(windows, test))]
            Self::Sideloaded => false,
            #[cfg(windows)]
            Self::Identifying => false,
        }
    }

    fn check(self, _parent: Option<isize>) -> Result {
        match self {
            #[cfg(feature = "github-updates")]
            Self::Direct => super::github::check(),
            #[cfg(not(feature = "github-updates"))]
            Self::Direct => Err("Update checks are disabled.".into()),
            #[cfg(windows)]
            Self::Microsoft => super::windows::check(_parent),
            #[cfg(all(test, not(windows)))]
            Self::Microsoft => Err("Microsoft Store requires Windows.".into()),
            #[cfg(any(windows, test))]
            Self::Sideloaded => Ok(Update::StoreInstallRequired),
            #[cfg(windows)]
            Self::Identifying => Err("Unknown edition".into()),
        }
    }
}

// The lock covers the whole request, including in another viewer window.
// Mark an attempt *before* contacting the service, even if the check fails.
fn claim(path: &Path, automatic: bool, now: SystemTime) -> std::io::Result<Option<File>> {
    fs::create_dir_all(path.parent().unwrap())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock()?;
    let stamp = file.metadata()?;
    if automatic
        && stamp.len() != 0
        && now.duration_since(stamp.modified()?).unwrap_or_default() < DAY
    {
        return Ok(None);
    }
    if stamp.len() == 0 {
        file.set_len(1)?;
    }
    file.set_modified(now)?;
    Ok(Some(file))
}

pub(crate) struct Check {
    edition: Edition,
    lock: Option<PathBuf>,
    pending: Option<(Instant, mpsc::Receiver<Result>)>,
    result: Option<Result>,
    dismissed: bool,
    automatic: bool,
    next: Instant,
    pref_error: bool,
    pub(crate) requested: bool,
}

impl Check {
    pub(crate) fn new(edition: Edition) -> Self {
        let lock = edition
            .supported()
            .then(|| {
                crate::path_list::config_path(if edition == Edition::Direct {
                    "github-check"
                } else {
                    "store-check"
                })
            })
            .flatten();
        Self {
            automatic: lock
                .as_ref()
                .is_some_and(|p| p.with_extension("enabled").is_file()),
            lock,
            edition,
            pending: None,
            result: None,
            dismissed: false,
            next: Instant::now() + Duration::from_secs(15),
            pref_error: false,
            requested: false,
        }
    }

    fn set_automatic(&mut self, enabled: bool) -> std::io::Result<()> {
        let Some(lock) = self.lock.as_deref() else {
            return Ok(());
        };
        fs::create_dir_all(lock.parent().unwrap())?;
        let pref = lock.with_extension("enabled");
        if enabled {
            File::create(&pref)?;
        } else if pref.exists() {
            fs::remove_file(&pref)?;
        }
        self.automatic = enabled;
        self.next = Instant::now();
        Ok(())
    }

    fn start(&mut self, ctx: &egui::Context, _frame: &eframe::Frame, automatic: bool) {
        if self.pending.is_some() {
            return;
        }
        let edition = self.edition;
        if !edition.supported() {
            self.result = Some(edition.check(None));
            return;
        }
        let claim = if let Some(path) = self.lock.as_ref() {
            match claim(path, automatic, SystemTime::now()) {
                Ok(Some(file)) => Some(file),
                Ok(None) => return,
                Err(_) if automatic => return,
                Err(_) => {
                    self.result = Some(Err("Could not reserve the update check.".into()));
                    return;
                }
            }
        } else if automatic {
            return;
        } else {
            None
        };
        #[cfg(windows)]
        let parent = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            _frame
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                    _ => None,
                })
        };
        #[cfg(not(windows))]
        let parent = None;
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        self.result = None;
        match std::thread::Builder::new()
            .name("seyir-update-check".into())
            .spawn(move || {
                let result = edition.check(parent);
                drop(claim);
                let _ = tx.send(result);
                repaint.request_repaint();
            }) {
            Ok(_) => {
                self.pending = Some((Instant::now(), rx));
                ctx.request_repaint_after(TIMEOUT);
            }
            Err(_) => self.result = Some(Err("Could not start the update check.".into())),
        }
    }

    fn poll(&mut self, now: Instant) {
        let Some((start, rx)) = &self.pending else {
            return;
        };
        self.result = Some(match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) if now.duration_since(*start) < TIMEOUT => return,
            Err(_) => Err("The update check stopped. Try again.".into()),
        });
        self.pending = None;
    }

    pub(crate) fn tick(&mut self, ctx: &egui::Context, frame: &eframe::Frame, idle: bool) {
        let now = Instant::now();
        self.poll(now);
        #[cfg(windows)]
        if self.edition == Edition::Identifying {
            return;
        }
        if self.requested {
            self.requested = false;
            self.start(ctx, frame, false);
        } else if self.automatic && idle {
            if now >= self.next {
                self.next = now + Duration::from_secs(60 * 15);
                self.automatic = self
                    .lock
                    .as_ref()
                    .is_some_and(|p| p.with_extension("enabled").is_file());
                if self.automatic {
                    self.start(ctx, frame, true);
                }
            }
            if self.automatic {
                ctx.request_repaint_after(self.next.saturating_duration_since(now));
            }
        }
    }

    pub(crate) fn badge(&self) -> bool {
        if self.dismissed {
            return false;
        }
        match self.result {
            #[cfg(any(feature = "github-updates", test))]
            Some(Ok(Update::Available { .. })) => true,
            #[cfg(any(windows, test))]
            Some(Ok(Update::StoreUpdateAvailable)) => true,
            _ => false,
        }
    }

    pub(crate) fn dismiss(&mut self) {
        self.dismissed = true;
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        ui.strong(tr(self.edition.check_detail()));
        ui.add_space(5.);
        if self.pending.is_some() || self.requested {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(tr("Checking for updates…"));
            });
        } else {
            let failed = matches!(self.result, Some(Err(_)));
            #[cfg(any(feature = "github-updates", test))]
            let mut url = RELEASES_URL;
            #[cfg(not(any(feature = "github-updates", test)))]
            let url = RELEASES_URL;
            match &self.result {
                #[cfg(any(windows, feature = "github-updates", test))]
                Some(Ok(Update::Current)) => {
                    ui.label(tr("Seyir is up to date."));
                }
                #[cfg(any(feature = "github-updates", test))]
                Some(Ok(Update::Available {
                    version,
                    build,
                    url: link,
                })) => {
                    url = link;
                    let suffix = build
                        .map(|b| format!(" · {} {b}", tr("Build")))
                        .unwrap_or_default();
                    ui.strong(format!(
                        "{} · Seyir {version}{suffix}",
                        tr("Update available")
                    ));
                }
                #[cfg(any(windows, test))]
                Some(Ok(Update::StoreUpdateAvailable)) => {
                    ui.strong(tr("A Seyir update is available in Microsoft Store."));
                }
                #[cfg(any(windows, test))]
                Some(Ok(Update::StoreInstallRequired)) => {
                    crate::i18n::paragraph(
                        ui,
                        "In-app update detection requires a Microsoft Store installation of Seyir.",
                        false,
                    );
                }
                Some(Err(_)) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        tr("Unable to check for updates."),
                    );
                }
                None => {}
            }
            ui.add_space(6.);
            if self.edition.supported()
                && dialog_button(
                    ui,
                    Glyph::Refresh,
                    if failed {
                        "Retry"
                    } else {
                        "Check for Updates…"
                    },
                    true,
                )
                .clicked()
            {
                self.requested = true;
                ui.ctx().request_repaint();
            }
            if self.edition == Edition::Direct {
                if dialog_button(ui, Glyph::Reveal, "View release", false).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            } else {
                #[cfg(any(windows, test))]
                if dialog_button(ui, Glyph::Reveal, "View Seyir in Microsoft Store", false)
                    .clicked()
                {
                    super::open_microsoft(ui.ctx(), false);
                }
            }
        }
        if self.edition.supported() && self.lock.is_some() {
            ui.separator();
            let mut enabled = self.automatic;
            if ui
                .checkbox(&mut enabled, tr("Check automatically once a day"))
                .changed()
            {
                self.pref_error = self.set_automatic(enabled).is_err();
            }
            if self.pref_error {
                ui.colored_label(ui.visuals().error_fg_color, tr("Could not save settings."));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opt_in_and_daily_attempts_are_shared_including_failures_and_clock_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test-check");
        let mut check = Check::new(Edition::Microsoft);
        assert!(!check.automatic);
        check.lock = Some(path.clone());
        check.set_automatic(true).unwrap();
        assert!(path.with_extension("enabled").is_file());
        let now = SystemTime::UNIX_EPOCH + DAY * 20000;
        let request = claim(&path, true, now).unwrap().unwrap();
        assert!(
            claim(&path, false, now).is_err(),
            "another window holds the lock"
        );
        // A crashed or failed request must still count for the day.
        drop(request);
        for then in [now - DAY, now, now + DAY - Duration::from_secs(1)] {
            assert!(claim(&path, true, then).unwrap().is_none());
        }
        assert!(claim(&path, true, now + DAY).unwrap().is_some());
        assert!(claim(&path, false, now + DAY).unwrap().is_some());
        check.set_automatic(false).unwrap();
        assert!(!path.with_extension("enabled").exists() && !check.automatic);
    }

    #[test]
    fn timeouts_disconnects_retry_and_availability_have_distinct_results() {
        let ctx = egui::Context::default();
        let mut check = Check::new(Edition::Microsoft);
        let frame = eframe::Frame::_new_kittest();
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        check.pending = Some((now, rx));
        check.requested = true;
        check.tick(&ctx, &frame, false);
        assert!(check.pending.is_some() && check.result.is_none() && !check.requested);
        check.poll(now + TIMEOUT);
        assert!(matches!(check.result, Some(Err(_))) && !check.badge());
        assert!(tx.send(Ok(Update::Current)).is_err());
        let (tx, rx) = mpsc::channel();
        check.pending = Some((now, rx));
        drop(tx);
        check.poll(now);
        assert!(matches!(check.result, Some(Err(_))));
        for result in [Ok(Update::Current), Ok(Update::StoreUpdateAvailable)] {
            let available = matches!(result, Ok(Update::StoreUpdateAvailable));
            let (tx, rx) = mpsc::channel();
            check.pending = Some((now, rx));
            tx.send(result).unwrap();
            check.poll(now);
            assert_eq!(check.badge(), available);
        }
        check.dismiss();
        assert!(!check.badge());
        assert!(matches!(
            check.result,
            Some(Ok(Update::StoreUpdateAvailable))
        ));
        assert!(matches!(
            Edition::Sideloaded.check(None),
            Ok(Update::StoreInstallRequired)
        ));
        assert!(!Edition::Sideloaded.supported());
    }

    #[test]
    fn status_text_links_and_retry_follow_the_checked_edition() {
        let ctx = egui::Context::default();
        let draw = |check: &mut Check, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| check.show(ui));
                },
            )
        };
        for (edition, result, expected, link) in [
            (
                Edition::Direct,
                Ok(Update::Available {
                    version: "5.1.0".into(),
                    build: Some(106),
                    url: RELEASES_URL.into(),
                }),
                "Update available",
                "View release",
            ),
            (
                Edition::Direct,
                Ok(Update::Current),
                "Seyir is up to date.",
                "View release",
            ),
            (
                Edition::Microsoft,
                Ok(Update::StoreUpdateAvailable),
                "A Seyir update is available",
                "View Seyir in Microsoft Store",
            ),
            (
                Edition::Sideloaded,
                Ok(Update::StoreInstallRequired),
                "requires a Microsoft Store",
                "View Seyir in Microsoft Store",
            ),
            (
                Edition::Microsoft,
                Err("offline".into()),
                "Unable to check for updates.",
                "Retry",
            ),
        ] {
            let mut check = Check::new(edition);
            check.result = Some(result);
            let out = draw(&mut check, vec![]);
            assert!(out.platform_output.commands.is_empty());
            let texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(
                texts.iter().any(|t| t.galley.text().contains(expected)),
                "{expected}"
            );
            let target = texts
                .iter()
                .find(|t| t.galley.text() == link)
                .unwrap_or_else(|| panic!("{link}"));
            if link == "Retry" {
                assert!(!texts.iter().any(|t| t.galley.text().contains("up to date")));
                let pos = target.visual_bounding_rect().center();
                for pressed in [true, false] {
                    draw(
                        &mut check,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                assert!(check.requested);
            }
        }
    }
}
