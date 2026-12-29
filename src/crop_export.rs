//! Save independent PNGs from one immutable, oriented working photo. Keep
//! the editor and its selections until the last copy has been published.
use super::{Viewer, canvas, egui, output};
use crate::{
    crop::CropSet,
    i18n::tr,
    viewer::{Glyph, PreviewExit, panel_ui},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(super) enum Export {
    Saving(mpsc::Receiver<Result<usize, String>>),
    Failed(String),
}

fn next_path(folder: &Path, stem: &str, index: usize) -> Result<PathBuf, String> {
    let base = format!("{stem}-crop-{index:02}");
    for n in 1..=1000 {
        let name = if n == 1 {
            format!("{base}.png")
        } else {
            format!("{base}-{n}.png")
        };
        let path = folder.join(name);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(format!("{base}.png · {}", tr("Choose destination folder")))
}

fn save_set(
    source: &image::RgbaImage,
    angle: f32,
    set: CropSet,
    folder: &Path,
    stem: &str,
) -> Result<usize, String> {
    let oriented;
    let image = if angle == 0. {
        source
    } else {
        oriented = canvas::oriented_pixels(source, angle)?;
        &oriented
    };
    let count = set.parts.len();
    for (i, ([x, y, w, h], shape)) in set.parts.into_iter().enumerate() {
        let save = || {
            let path = next_path(folder, stem, i + 1)?;
            let mut pixels = image::imageops::crop_imm(image, x, y, w, h).to_image();
            shape.cut_out(&mut pixels);
            output::save_crop_png(&path, &pixels)
        };
        save().map_err(|e| format!("{i} / {count} PNG · {e}"))?;
    }
    Ok(count)
}

impl Viewer {
    pub(in crate::viewer) fn separate_crops(&self) -> bool {
        self.crop
            .as_ref()
            .is_some_and(|c| c.selection.separate_crops())
    }

    pub(in crate::viewer) fn saving_crops(&self) -> bool {
        matches!(
            self.crop.as_ref().and_then(|c| c.export.as_ref()),
            Some(Export::Saving(_))
        )
    }

    pub(in crate::viewer) fn export_crops(&mut self, ctx: &egui::Context, folder: PathBuf) {
        let Some(crop) = self.crop.as_mut() else {
            return;
        };
        if !crop.selection.separate_crops() || crop.export.is_some() {
            return;
        }
        let photo = crop.preview.clone();
        let size = [photo.pixels.width(), photo.pixels.height()];
        let Some(set) = crop.selection.crop_set(size) else {
            return;
        };
        let angle = crop.selection.angle();
        let stem = self
            .file
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .map(|s| s.trim_start_matches('.'))
            .filter(|s| !s.is_empty())
            .unwrap_or("Seyir");
        let stem = stem[..stem.floor_char_boundary(210)].to_owned();
        let (tx, rx) = mpsc::channel();
        crop.export = Some(Export::Saving(rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = save_set(&photo.pixels, angle, set, &folder, &stem);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_crop_export(&mut self, ctx: &egui::Context) -> bool {
        let Some(crop) = &mut self.crop else {
            return false;
        };
        if matches!(
            self.picker.as_ref().map(|p| &p.kind),
            Some(crate::viewer::PickKind::CropFolder)
        ) {
            return true;
        }
        if let Some(Export::Saving(rx)) = &crop.export {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(tr("Could not save image").into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            match result {
                Some(Ok(count)) => {
                    let quit = matches!(
                        self.preview_exit,
                        Some(PreviewExit::Exporting { quit: true })
                    );
                    self.finish_preview_exit(ctx, quit);
                    self.report(Ok(format!("{} PNG · {count}", tr("Saved"))));
                    self.refresh_folder();
                    return true;
                }
                Some(Err(e)) => {
                    self.preview_exit = None;
                    crop.export = Some(Export::Failed(e));
                }
                None => {}
            }
        }
        let Some(export) = &crop.export else {
            return false;
        };
        let dialog = egui::Modal::new("crop-export".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(240., 340.));
                match export {
                    Export::Saving(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("{}  PNG", tr("Saving…")));
                        });
                    }
                    Export::Failed(e) => {
                        panel_ui::dialog_title(ui, Glyph::Save, "Could not save image", None);
                        ui.label(e);
                        if panel_ui::dialog_button(ui, Glyph::Undo, "Keep editing", true).clicked()
                        {
                            ui.close();
                        }
                    }
                }
            });
        if matches!(export, Export::Failed(_)) && dialog.should_close() {
            crop.export = None;
            self.preview_exit = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Decoded, PickKind, load_texture};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    fn fixture(ctx: &egui::Context, file: PathBuf) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let photo = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(200, 100, |x, y| {
                image::Rgba([x as u8, y as u8, 108, 138])
            }),
            format: "PNG".into(),
        });
        v.picture = Some((photo.clone(), load_texture(ctx, "original", &photo.pixels)));
        v.original = Some(photo);
        v.file = Some(file);
        v.canvas.rotate_by(90.);
        v.start_crop(ctx);
        v.crop.as_mut().unwrap().selection.test_multi_crop();
        v
    }

    #[test]
    fn multi_crop_combined_apply_keeps_rotated_pixels_and_replays_in_one_step() {
        let ctx = egui::Context::default();
        let mut v = fixture(&ctx, "test.png".into());
        let original = v.original.clone().unwrap();
        let rotated = canvas::oriented_pixels(&original.pixels, 90.).unwrap();
        super::super::click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply Crop");
        super::super::tests::settle(&mut v, &ctx);
        let result = v.picture.as_ref().unwrap().0.pixels.clone();
        assert_eq!(result.dimensions(), (85, 150));
        for (x, y) in [(8, 10), (72, 24), (20, 110), (63, 142)] {
            assert_eq!(result[(x, y)], rotated[(x + 5, y + 20)]);
        }
        for pos in [(62, 0), (42, 5), (0, 140), (82, 103), (42, 94)] {
            assert_eq!(result[pos].0, [0; 4]);
        }
        v.copy_edits();
        assert_eq!(
            super::super::replay(&original.pixels, &v.copied_edits).unwrap(),
            result
        );
        v.step_edit_history(false);
        assert_eq!(v.canvas.angle, 90.);
        assert!(!v.edit_history.can_undo());
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &original));
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, result);
    }

    #[test]
    fn multi_crop_folder_cancel_failure_retry_and_safe_png_names() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let input = folder.join("Blue.png");
        let ctx = egui::Context::default();
        let mut v = fixture(&ctx, input.clone());
        let source = v.original.clone().unwrap();
        source.pixels.save(&input).unwrap();
        let initial = std::fs::read(&input).unwrap();
        let existing = folder.join("Blue-crop-01.png");
        std::fs::write(&existing, b"keep me").unwrap();
        let click =
            |v: &mut Viewer, label| super::super::click_dialog(v, &ctx, Viewer::show_crop, label);
        click(&mut v, "Separate images");
        assert!(v.separate_crops());
        let draft = v.crop.as_ref().unwrap().selection.draft();
        let pick = |v: &mut Viewer, path: Option<PathBuf>| {
            click(v, "Save Crops…");
            let picker = v.picker.as_mut().unwrap();
            assert!(matches!(picker.kind, PickKind::CropFolder));
            picker.file = Box::pin(async move { path.map(|p| vec![p]) });
            v.poll_picker(&ctx);
            let start = Instant::now();
            while v.saving_crops() {
                let _ = ctx.run(Default::default(), |ctx| v.show_crop(ctx));
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        pick(&mut v, None);
        assert!(v.crop.as_ref().unwrap().selection.draft() == draft);
        pick(&mut v, Some(input.clone()));
        assert!(matches!(
            v.crop.as_ref().unwrap().export,
            Some(Export::Failed(_))
        ));
        click(&mut v, "Keep editing");
        assert!(v.crop.as_ref().unwrap().selection.draft() == draft);
        pick(&mut v, Some(folder.to_owned()));
        assert!(v.crop.is_none() && !v.editing_image);
        assert!(Arc::ptr_eq(&source, &v.picture.as_ref().unwrap().0));
        assert_eq!(v.canvas.angle, 90.);
        assert_eq!(std::fs::read(input).unwrap(), initial);
        assert_eq!(std::fs::read(existing).unwrap(), b"keep me");
        let rotated = canvas::oriented_pixels(&source.pixels, 90.).unwrap();
        for (name, x, y, point, clear) in [
            ("01-2", 5, 20, (0, 0), None),
            ("02", 65, 20, (12, 24), Some((0, 0))),
            ("03", 5, 120, (20, 10), Some((0, 49))),
            ("04", 65, 120, (4, 39), Some((24, 0))),
        ] {
            let image = image::open(folder.join(format!("Blue-crop-{name}.png")))
                .unwrap()
                .to_rgba8();
            assert_eq!(image.dimensions(), (25, 50));
            assert_eq!(image[point], rotated[(point.0 + x, point.1 + y)]);
            if let Some(p) = clear {
                assert_eq!(image[p].0, [0; 4]);
            }
        }
    }
}
