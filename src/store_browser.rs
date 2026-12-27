//! A document open grants the image, not necessarily the surrounding folder.
//! Wait for an explicit browse/edit action before asking for more access.
use super::{PickKind, Viewer, files::FileAction, panel_ui};
use crate::{i18n::tr, mac_store::Access};
use eframe::egui;
use std::path::{Path, PathBuf};

pub(super) enum Request {
    Browse(super::Visit),
    Navigate(bool),
    Grid,
    Favourite,
    Manage(FileAction),
    Destination,
}

pub(super) struct StoreBrowser {
    pub(super) access: Access,
    pub(super) denied: bool,
    // Match the folder scan and document. A Finder open can supersede the
    // pending request while the system panel or scan is in progress.
    pub(super) after_scan: Option<(u64, u64, bool)>,
}

impl StoreBrowser {
    pub(super) fn new() -> Self {
        Self {
            access: Access::load(),
            denied: false,
            after_scan: None,
        }
    }
}

pub(super) fn denied(path: &Path) -> bool {
    std::fs::read_dir(path).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

impl Viewer {
    pub(super) fn request_access(&mut self, folder: PathBuf, action: Request) {
        self.pick(PickKind::Access(folder, self.image_request, action));
    }

    pub(super) fn resume_access(
        &mut self,
        ctx: &egui::Context,
        expected: PathBuf,
        image: u64,
        action: Request,
        selected: PathBuf,
    ) {
        if image != self.image_request {
            return;
        }
        if (selected != expected
            && !std::fs::canonicalize(&expected)
                .is_ok_and(|p| std::fs::canonicalize(&selected).is_ok_and(|s| s == p)))
            || denied(&expected)
        {
            // Never replay a file operation against a different selection.
            self.report(Err(format!(
                "{} · {}",
                tr("Allow folder access"),
                expected.display()
            )));
            return;
        }
        if self.favourites.folders().contains(&expected)
            && let Err(e) = self.store.access.remember(&expected, true)
        {
            self.report(Err(e.to_string()));
        }
        if self.folder.as_ref() == Some(&expected) {
            if let Some(file) = &self.file
                && !self.browse.private
                && self.recents.paths().contains(file)
            {
                self.store.access.record_image(file);
            }
            self.refresh_folder();
        }
        match action {
            Request::Browse(visit) => self.visit_folder(expected, visit),
            Request::Navigate(forward) => {
                self.store.after_scan = Some((self.folder_request, image, forward));
            }
            Request::Grid => self.toggle_grid(),
            Request::Favourite => self.set_favourite(&expected, true),
            Request::Manage(action) => self.manage_file(ctx, action),
            Request::Destination => self.transfer_to_folder(ctx, expected),
        }
    }

    pub(super) fn access_panel(&mut self, ui: &mut egui::Ui) -> bool {
        if self.folder.is_some() && !self.store.denied {
            return false;
        }
        crate::i18n::paragraph(ui, "Open a folder to browse its images.", true);
        ui.add_space(6.);
        let label = if self.store.denied {
            "Allow folder access"
        } else {
            "Open Folder…"
        };
        if panel_ui::dialog_button(ui, panel_ui::Glyph::Folder, label, true).clicked() {
            if let Some(folder) = &self.folder {
                self.request_access(folder.clone(), Request::Browse(super::Visit::Open));
            } else {
                self.pick(PickKind::Folder);
            }
        }
        true
    }

    pub(super) fn prune_access(&mut self) {
        self.store.access.protect_picks(&self.browse.picks);
        let mut recents = [self.recents.paths(), self.recent_projects.paths()].concat();
        recents.extend(self.extras.appearance.edit_folder.clone());
        self.store.access.prune(self.favourites.folders(), &recents);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Reply, TransitionStyle};
    use std::time::{Duration, Instant};

    fn viewer(ctx: &egui::Context) -> Viewer {
        Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        )
    }

    #[test]
    fn single_file_keeps_its_picture_and_navigates_after_folder_consent() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx);
        assert!(v.folder.is_none());
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().to_owned();
        let first = dir.join("1.png");
        let next = dir.join("2.png");
        for path in [&first, &next] {
            image::RgbaImage::new(4, 2).save(path).unwrap();
        }
        v.folder = Some(dir.clone());
        v.load_file(first.clone(), TransitionStyle::Instant, true);
        let wait = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
        };
        wait(&mut v);
        v.sender
            .send(Reply::FolderDenied(v.folder_request))
            .unwrap();
        v.receive(&ctx);
        assert!(v.store.denied && v.picture.is_some() && v.entries.is_empty());
        assert!(v.can_navigate(true));
        v.navigate(true);
        assert!(matches!(
            v.picker.as_ref().map(|p| &p.kind),
            Some(PickKind::Access(_, _, Request::Navigate(true)))
        ));
        // Simulate cancel, then allow the folder on the second attempt.
        v.picker = None;
        assert_eq!(v.file.as_ref(), Some(&first));
        assert!(v.picture.is_some());
        v.resume_access(
            &ctx,
            dir.clone(),
            v.image_request,
            Request::Navigate(true),
            dir,
        );
        let start = Instant::now();
        while v.store.after_scan.is_some() {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        wait(&mut v);
        assert_eq!(v.file, Some(next));
        assert!(!v.store.denied && v.picture.is_some());
        assert_eq!(v.entries.len(), 2);
    }

    #[test]
    fn wrong_folder_or_stale_picker_cannot_replay_a_file_operation() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx);
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().to_owned();
        let image = folder.join("a.png");
        image::RgbaImage::new(2, 3).save(&image).unwrap();
        v.file = Some(image.clone());
        v.folder = Some(folder.clone());
        v.resume_access(
            &ctx,
            folder.clone(),
            v.image_request,
            Request::Manage(FileAction::Duplicate),
            folder.join("other"),
        );
        assert!(v.error && !v.file_controls.modal_open());
        v.resume_access(
            &ctx,
            folder.clone(),
            v.image_request + 1,
            Request::Manage(FileAction::Duplicate),
            folder.clone(),
        );
        assert!(!v.file_controls.modal_open());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(v.file, Some(image));
    }
}
