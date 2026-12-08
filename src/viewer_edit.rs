//! Crop and flip the working image without changing the disk source.
use super::{
    Canvas, Decoded, ExportImage, ExportKind, Loaded, Reply, Size, Viewer, canvas, egui, output,
    post,
};
use crate::crop::{CropAction, CropSelection};
use std::{collections::VecDeque, sync::Arc};

pub(super) struct CropSession {
    preview: Arc<Decoded>,
    texture: egui::TextureHandle,
    selection: CropSelection,
}

type Picture = (Arc<Decoded>, egui::TextureHandle);

enum EditStep {
    Rotation(f32),
    Pixels { picture: Picture, canvas: Canvas },
}

impl EditStep {
    fn bytes(&self) -> usize {
        match self {
            Self::Rotation(_) => 0,
            Self::Pixels {
                picture: (image, texture),
                ..
            } => image.pixels.as_raw().len() + texture.byte_size(),
        }
    }

    fn swap(&mut self, current: &mut Picture, view: &mut Canvas) {
        match self {
            Self::Rotation(angle) => std::mem::swap(angle, &mut view.angle),
            Self::Pixels { picture, canvas } => {
                std::mem::swap(picture, current);
                std::mem::swap(canvas, view);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct EditHistory {
    undo: VecDeque<EditStep>,
    redo: VecDeque<EditStep>,
    rotation_start: Option<f32>,
}

impl EditHistory {
    fn push(stack: &mut VecDeque<EditStep>, step: EditStep) {
        stack.push_back(step);
        // Keep at least the last edit, even for an unusually large image.
        let mut bytes: usize = stack.iter().map(EditStep::bytes).sum();
        while stack.len() > 1 && (stack.len() > 64 || bytes > 128 * 1024 * 1024) {
            bytes -= stack.pop_front().unwrap().bytes();
        }
    }

    fn record(&mut self, step: EditStep) {
        self.redo.clear();
        Self::push(&mut self.undo, step);
    }

    pub(super) fn finish_rotation(&mut self, angle: f32) {
        if let Some(start) = self.rotation_start.take()
            && start != angle
        {
            self.record(EditStep::Rotation(start));
        }
    }

    fn before_saved_image_reload(&mut self, picture: &Picture, canvas: &Canvas) {
        self.finish_rotation(canvas.angle);
        // Saving bakes the current angle into new pixels. The adjacent rotation
        // steps must still refer to the pixels they originally rotated.
        for stack in [&mut self.undo, &mut self.redo] {
            if let Some(EditStep::Rotation(angle)) = stack.back() {
                let mut view = canvas.clone();
                view.angle = *angle;
                stack.pop_back();
                Self::push(
                    stack,
                    EditStep::Pixels {
                        picture: picture.clone(),
                        canvas: view,
                    },
                );
            }
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

impl Viewer {
    pub(super) fn clear_image_edits(&mut self) {
        self.original = None;
        self.edit_history = EditHistory::default();
        self.editing_image = false;
        self.crop = None;
        if self
            .export
            .as_ref()
            .is_some_and(|options| matches!(options.kind, ExportKind::Resize))
        {
            self.export = None;
        }
        self.light_color = None;
    }

    pub(super) fn reload_saved_image(&mut self, path: std::path::PathBuf) {
        let mut history = std::mem::take(&mut self.edit_history);
        if let Some(picture) = self.picture.take() {
            history.before_saved_image_reload(&picture, &self.canvas);
        }
        self.open_file(path);
        self.edit_history = history;
    }

    pub(super) fn has_pixel_edits(&self) -> bool {
        self.original
            .as_ref()
            .zip(self.picture.as_ref())
            .is_some_and(|(original, (image, _))| !Arc::ptr_eq(original, image))
    }

    pub(super) fn can_transform_image(&self) -> bool {
        self.picture.is_some() && !self.editing_image && !self.saving_image && !self.info.saving
    }

    pub(super) fn start_crop(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() {
            return;
        }
        self.stop_slideshow(ctx);
        if let Some((image, texture)) = &self.picture {
            self.editing_image = true;
            self.crop = Some(CropSession {
                preview: image.clone(),
                texture: texture.clone(),
                selection: CropSelection::new(self.canvas.angle),
            });
        }
    }

    pub(super) fn show_crop(&mut self, ctx: &egui::Context) {
        let Some(crop) = &mut self.crop else {
            return;
        };
        let size = [crop.preview.pixels.width(), crop.preview.pixels.height()];
        let Some(action) = crop.selection.show(ctx, crop.texture.id(), size) else {
            return;
        };
        let crop = self.crop.take().expect("active crop");
        let CropAction::Apply {
            x,
            y,
            width,
            height,
        } = action
        else {
            self.editing_image = false;
            return;
        };
        let max_side = self.max_texture_side;
        let token = self.image_request;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let source = &crop.preview.pixels;
            let angle = crop.selection.angle();
            let crop_pixels = |image: &image::RgbaImage| {
                image::imageops::crop_imm(image, x, y, width, height).to_image()
            };
            let pixels = if angle == 0. {
                Ok(crop_pixels(source))
            } else {
                canvas::oriented_pixels(source, angle).map(|image| crop_pixels(&image))
            };
            let result = pixels.map(|pixels| {
                Loaded::new(
                    Arc::new(Decoded {
                        pixels,
                        format: crop.preview.format.clone(),
                    }),
                    max_side,
                )
            });
            post(Reply::ImageEdited {
                token,
                result,
                keep_view: false,
            });
        });
    }

    pub(super) fn resize_image(&mut self, ctx: &egui::Context, image: ExportImage, size: Size) {
        self.editing_image = true;
        let token = self.image_request;
        let max_side = self.max_texture_side;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = output::render(&image.source.pixels, image.angle, size).map(|pixels| {
                Loaded::new(
                    Arc::new(Decoded {
                        pixels,
                        format: image.source.format.clone(),
                    }),
                    max_side,
                )
            });
            post(Reply::ImageEdited {
                token,
                result,
                keep_view: false,
            });
        });
    }

    pub(super) fn flip_image(&mut self, ctx: &egui::Context, horizontal: bool) {
        if !self.can_transform_image() {
            return;
        }
        let Some(image) = self.output_image() else {
            return;
        };
        self.editing_image = true;
        let token = self.image_request;
        let max_side = self.max_texture_side;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result =
                canvas::oriented_pixels(&image.source.pixels, image.angle).map(|mut pixels| {
                    if horizontal {
                        image::imageops::flip_horizontal_in_place(&mut pixels);
                    } else {
                        image::imageops::flip_vertical_in_place(&mut pixels);
                    }
                    Loaded::new(
                        Arc::new(Decoded {
                            pixels,
                            format: image.source.format.clone(),
                        }),
                        max_side,
                    )
                });
            post(Reply::ImageEdited {
                token,
                result,
                keep_view: false,
            });
        });
    }

    pub(super) fn receive_image_edit(
        &mut self,
        ctx: &egui::Context,
        result: Result<Loaded, String>,
        keep_view: bool,
    ) {
        self.editing_image = false;
        self.light_color = None;
        match result {
            Ok(loaded) => {
                let texture = self.texture(ctx, &loaded);
                let previous = self.picture.replace((loaded.image, texture));
                let canvas = if keep_view {
                    self.canvas.clone()
                } else {
                    std::mem::take(&mut self.canvas)
                };
                if let Some(picture) = previous {
                    self.edit_history.finish_rotation(canvas.angle);
                    self.edit_history
                        .record(EditStep::Pixels { picture, canvas });
                }
                self.transition = None;
                self.report(Ok("Image edit applied.".into()));
            }
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn finish_edit_controls(
        &mut self,
        ctx: &egui::Context,
        before: f32,
        action: Option<crate::chrome::EditAction>,
    ) {
        if self.canvas.angle != before {
            self.edit_history.rotation_start.get_or_insert(before);
        }
        if action.is_some() || !ctx.input(|input| input.pointer.primary_down()) {
            self.edit_history.finish_rotation(self.canvas.angle);
        }
        if let Some(action) = action {
            self.apply_image_edit(ctx, action);
        }
    }

    pub(super) fn step_edit_history(&mut self, redo: bool) {
        if !self.can_transform_image() {
            return;
        }
        self.edit_history.finish_rotation(self.canvas.angle);
        let history = &mut self.edit_history;
        let (from, to) = if redo {
            (&mut history.redo, &mut history.undo)
        } else {
            (&mut history.undo, &mut history.redo)
        };
        if let Some(mut step) = from.pop_back() {
            step.swap(
                self.picture.as_mut().expect("loaded image"),
                &mut self.canvas,
            );
            EditHistory::push(to, step);
            self.transition = None;
            self.report(Ok(if redo {
                "Image edit redone."
            } else {
                "Image edit undone."
            }
            .into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn settle(viewer: &mut Viewer, ctx: &egui::Context) {
        let start = Instant::now();
        while viewer.loading || viewer.editing_image {
            viewer.receive(ctx);
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{}",
                viewer.status
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn key(viewer: &mut Viewer, ctx: &egui::Context, modifiers: egui::Modifiers, key: egui::Key) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let input = egui::RawInput {
            modifiers,
            events: vec![event(true), event(false)],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| viewer.shortcuts(ctx));
    }

    fn click_dialog(
        v: &mut Viewer,
        ctx: &egui::Context,
        show: fn(&mut Viewer, &egui::Context),
        label: &str,
    ) {
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(680., 420.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| show(v, ctx),
            )
        };
        frame(v, vec![]);
        let out = frame(v, vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"));
        frame(v, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                v,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn resize_applies_to_the_rotated_working_image_and_round_trips_history() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("photo.png");
        let pixels =
            image::RgbaImage::from_fn(20, 12, |x, y| image::Rgba([x as u8, y as u8, 22, 200]));
        pixels.save(&path).unwrap();
        viewer.open_file(path.clone());
        settle(&mut viewer, &ctx);
        viewer.canvas.rotate_by(90.);
        for apply in [false, true] {
            viewer.apply_image_edit(&ctx, crate::chrome::EditAction::Resize);
            click_dialog(&mut viewer, &ctx, Viewer::export_options, "Apply Resize");
            assert!(
                viewer.export.is_some(),
                "an unchanged size cannot be applied"
            );
            click_dialog(&mut viewer, &ctx, Viewer::export_options, "50%");
            click_dialog(
                &mut viewer,
                &ctx,
                Viewer::export_options,
                if apply { "Apply Resize" } else { "Cancel" },
            );
            assert!(viewer.export.is_none());
            settle(&mut viewer, &ctx);
            if !apply {
                assert!(!viewer.edit_history.can_undo());
                assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, pixels);
            }
        }
        let resized = viewer.picture.as_ref().unwrap().0.clone();
        assert_eq!(resized.pixels.dimensions(), (6, 10));
        assert_eq!(viewer.canvas.angle, 0.);
        viewer.step_edit_history(false);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, pixels);
        assert_eq!(viewer.canvas.angle, 90.);
        assert!(!viewer.edit_history.can_undo());
        viewer.step_edit_history(true);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, resized.pixels);
        assert_eq!(image::open(path).unwrap().to_rgba8(), pixels);
    }

    #[test]
    fn crop_dialog_trims_an_existing_rotation_as_one_undoable_edit() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_pixel(120, 80, image::Rgba([90, 70, 120, 255])),
            format: "PNG".into(),
        });
        viewer.original = Some(source.clone());
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        viewer.canvas.rotate_by(10.);
        for apply in [false, true] {
            viewer.start_crop(&ctx);
            click_dialog(&mut viewer, &ctx, Viewer::show_crop, "Trim empty corners");
            click_dialog(
                &mut viewer,
                &ctx,
                Viewer::show_crop,
                if apply { "Apply Crop" } else { "Cancel" },
            );
            assert!(viewer.crop.is_none());
            settle(&mut viewer, &ctx);
            if !apply {
                assert_eq!(viewer.canvas.angle, 10.);
                assert!(!viewer.edit_history.can_undo());
                assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));
            }
        }
        let result = &viewer.picture.as_ref().unwrap().0.pixels;
        assert!(result.width() < 120 && result.height() < 80);
        assert!(result.pixels().all(|p| p[3] == 255));
        assert_eq!(viewer.canvas.angle, 0.);
        viewer.step_edit_history(false);
        assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));
        assert_eq!(viewer.canvas.angle, 10.);
        assert!(!viewer.edit_history.can_undo());
    }

    #[test]
    fn undo_and_redo_cross_rotation_pixel_edits_and_saving() {
        use egui::{Key, Modifiers as M};
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.recents = Default::default();
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("photo.png");
        let pixels =
            image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        pixels.save(&file).unwrap();
        viewer.open_file(file.clone());
        settle(&mut viewer, &ctx);
        viewer.canvas.rotate_by(90.);
        viewer.finish_edit_controls(&ctx, 0., None);
        viewer.flip_image(&ctx, true);
        settle(&mut viewer, &ctx);
        let flipped = viewer.picture.as_ref().unwrap().0.clone();
        assert_eq!(flipped.pixels.dimensions(), (2, 3));
        key(&mut viewer, &ctx, M::CTRL, Key::Z);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, pixels);
        assert_eq!(viewer.canvas.angle, 90.);
        key(&mut viewer, &ctx, M::CTRL, Key::Z);
        assert_eq!(viewer.canvas.angle, 0.);
        key(&mut viewer, &ctx, M::CTRL, Key::Y);
        assert_eq!(viewer.canvas.angle, 90.);
        key(&mut viewer, &ctx, M::COMMAND | M::SHIFT, Key::Z);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, flipped.pixels);

        key(&mut viewer, &ctx, M::COMMAND, Key::Z);
        let export = viewer.output_image().unwrap();
        crate::output::save_original(
            &file,
            &export.original.pixels,
            &export.source.pixels,
            export.angle,
        )
        .unwrap();
        viewer.reload_saved_image(file.clone());
        settle(&mut viewer, &ctx);
        assert_eq!(viewer.canvas.angle, 0.);
        let saved = viewer.picture.as_ref().unwrap().0.clone();
        assert_eq!(saved.pixels.dimensions(), (2, 3));
        key(&mut viewer, &ctx, M::CTRL, Key::Z);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, pixels);
        key(&mut viewer, &ctx, M::CTRL, Key::Y);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, saved.pixels);
        key(&mut viewer, &ctx, M::CTRL, Key::Y);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, flipped.pixels);
        key(&mut viewer, &ctx, M::CTRL, Key::Z);
        viewer.canvas.rotate_by(-90.);
        viewer.finish_edit_controls(&ctx, 0., None);
        assert!(!viewer.edit_history.can_redo());
        assert_eq!(image::open(&file).unwrap().to_rgba8(), saved.pixels);
        viewer.open_file(temp.path().join("next.png"));
        assert!(!viewer.edit_history.can_undo() && !viewer.edit_history.can_redo());
    }
}
