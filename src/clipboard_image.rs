//! A pasted image has pixels but no source file until a full-size Save As succeeds.
use super::{Canvas, Decoded, Destination, Loaded, Viewer, decode, egui, tr};
use image::RgbaImage;
use std::sync::Arc;

fn pixels(data: arboard::ImageData<'_>) -> Result<RgbaImage, String> {
    let (Ok(w), Ok(h)) = (u32::try_from(data.width), u32::try_from(data.height)) else {
        return Err(tr("No image on the clipboard").into());
    };
    decode::validate_dimensions(w, h)?;
    if data.bytes.len() != w as usize * h as usize * 4 {
        return Err(tr("No image on the clipboard").into());
    }
    RgbaImage::from_raw(w, h, data.bytes.into_owned())
        .ok_or_else(|| tr("No image on the clipboard").into())
}

impl Viewer {
    pub(super) fn pasted(&self) -> bool {
        self.file.is_none() && self.picture.is_some()
    }

    pub(super) fn can_paste(&self) -> bool {
        !self.image_dialog_open()
            && !self.settings_open
            && self.tools.grid.is_none()
            && !self.editing_image
            && !self.saving_image
            && !self.info.saving
            && !self.copying
            && self.slideshow.is_none()
    }

    pub(super) fn paste_requested(ctx: &egui::Context) -> bool {
        ctx.input_mut(|input| {
            input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::V,
            )) || input
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_)))
        })
    }

    pub(super) fn can_paste_into_area(&self) -> bool {
        self.crop
            .as_ref()
            .is_some_and(|crop| crop.selection.accepts_paste())
            && self.preview_exit.is_none()
            && !self.copying
    }

    pub(super) fn paste_image(&mut self, ctx: &egui::Context) {
        if !self.can_paste() && !self.can_paste_into_area() {
            return;
        }
        let mut read = || -> Result<_, String> {
            if self.clipboard.is_none() {
                self.clipboard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
            }
            let data = self
                .clipboard
                .as_mut()
                .unwrap()
                .get_image()
                .map_err(|_| tr("No image on the clipboard").to_owned())?;
            pixels(data)
        };
        let result = read();
        if self.can_paste_into_area() {
            self.paste_into_area(ctx, result);
            return;
        }
        match result {
            Ok(image) => self.accept_paste(ctx, image),
            Err(e) => self.report(Err(e)),
        }
    }

    pub(super) fn accept_paste(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        let image = Arc::new(Decoded {
            pixels,
            format: tr("Clipboard image").into(),
        });
        if !self.guard_edits(Destination::Paste(image.clone())) {
            self.show_paste(ctx, image);
        }
    }

    pub(super) fn show_paste(&mut self, ctx: &egui::Context, image: Arc<Decoded>) {
        self.end_review();
        self.reference = None;
        self.transition = None;
        self.file = None;
        self.preview_folder_image = false;
        self.clear_image_edits();
        self.clear_info();
        self.canvas = Canvas::default();
        self.image_request = self.image_request.wrapping_add(1);
        self.loading = false;
        self.browse.loading_since = None;
        self.error = false;
        self.status.clear();
        self.boundary_hint = None;
        self.reset_view_feedback();
        let loaded = Loaded::new(image.clone(), self.max_texture_side);
        let texture = self.texture(ctx, &loaded);
        self.tools.original = Some(texture.clone());
        self.original = Some(image.clone());
        self.picture = Some((image, texture));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Size, TransitionStyle, files::FileAction};
    use std::time::{Duration, Instant};

    #[test]
    fn accepts_only_well_formed_rgba_within_display_limits() {
        let bytes = [8, 20, 128, 255, 90, 70, 63, 110];
        let data = |width, height| arboard::ImageData {
            width,
            height,
            bytes: std::borrow::Cow::Borrowed(&bytes),
        };
        assert_eq!(pixels(data(2, 1)).unwrap().as_raw(), &bytes);
        for invalid in [data(1, 1), data(3, 1), data(0, 2), data(usize::MAX, 1)] {
            assert!(pixels(invalid).is_err());
        }
    }

    #[test]
    fn paste_edit_cancel_save_and_open_preserve_pixels_and_pending_edits() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let settle = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading || v.saving_image || v.editing_image {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(!v.error, "{}", v.status);
        };
        let src = dir.path().join("source.png");
        RgbaImage::new(2, 2).save(&src).unwrap();
        v.load_file(src.clone(), TransitionStyle::Instant, true);
        settle(&mut v);
        v.canvas.angle = 90.;
        let input = RgbaImage::from_fn(12, 8, |x, y| image::Rgba([x as u8, y as u8, 30, 200]));
        v.accept_paste(&ctx, input.clone());
        assert!(matches!(v.pending_leave, Some(Destination::Paste(_))));
        assert_eq!(v.file.as_ref(), Some(&src));
        v.cancel_leaving();
        assert_eq!(v.canvas.angle, 90.);
        v.accept_paste(&ctx, input.clone());
        v.continue_leaving(&ctx);
        assert!(v.pasted() && v.can_transform_image());
        assert!(!v.can_manage_file(FileAction::Trash) && !v.can_save_image());
        assert!(v.guard_edits(Destination::Close));
        v.cancel_leaving();
        v.flip_image(&ctx, true);
        settle(&mut v);
        let target = dir.path().join("paste.png");
        let result = v.output_image().unwrap();
        assert!(result.path.as_os_str().is_empty());
        v.save_as(
            &ctx,
            result,
            Size::Original,
            Default::default(),
            target.clone(),
        );
        settle(&mut v);
        assert_eq!(v.file, Some(target.clone()));
        assert!(!v.pasted() && !v.guard_edits(Destination::Close));
        assert_eq!(
            decode::decode(&target).unwrap().pixels,
            image::imageops::flip_horizontal(&input)
        );
        assert_eq!(image::image_dimensions(src).unwrap(), (2, 2));
    }
}
