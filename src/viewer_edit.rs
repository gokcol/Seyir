//! Transform the working image without changing the disk source.
use super::{
    Canvas, Decoded, ExportImage, ExportKind, Loaded, Reply, Size, Viewer, canvas, egui, output,
    post,
};
use crate::crop::{CropAction, CropMask, CropSelection, InventoryAction};
use std::{collections::VecDeque, sync::Arc};

#[path = "crop_export.rs"]
mod crop_export;
#[path = "edit_history.rs"]
mod history;
#[path = "paste_edits.rs"]
mod paste;
#[path = "project_steps.rs"]
pub(super) mod steps;

enum AreaTransfer {
    Insert(image::RgbaImage),
    Lift(image::RgbaImage, egui::Rect),
}

pub(super) struct CropSession {
    revision: Option<steps::Revision>,
    export: Option<crop_export::Export>,
    import: Option<std::sync::mpsc::Receiver<Result<AreaTransfer, String>>>,
    // Re-edit starts from the group's original photo. Copy Edits must also
    // start at that boundary and replace, rather than repeat, its global look.
    base_recipe: Recipe,
    pub(super) preview: Arc<Decoded>,
    texture: egui::TextureHandle,
    pub(super) selection: CropSelection,
}

impl CropSession {
    pub(super) fn restored(
        preview: Arc<Decoded>,
        texture: egui::TextureHandle,
        selection: CropSelection,
    ) -> Self {
        Self {
            export: None,
            revision: None,
            preview,
            texture,
            selection,
            base_recipe: Recipe::default(),
            import: None,
        }
    }
    pub(super) fn accepts_paste(&self) -> bool {
        self.import.is_none() && self.selection.accepts_paste()
    }

    fn lift_selection(&mut self, ctx: &egui::Context) {
        if self.import.is_some() || !self.selection.can_extract() {
            return;
        }
        let selection = self.selection.editable_copy();
        let preview = self.preview.clone();
        let (send, receive) = std::sync::mpsc::channel();
        self.import = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = selection
                .extract_selection(&preview.pixels)
                .map(|(pixels, rect)| AreaTransfer::Lift(pixels, rect));
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn snapshot(&self) -> Self {
        Self {
            export: None,
            revision: None,
            import: None,
            base_recipe: self.base_recipe.clone(),
            preview: self.preview.clone(),
            texture: self.texture.clone(),
            selection: self.selection.editable_copy(),
        }
    }
}

type Picture = (Arc<Decoded>, egui::TextureHandle);
type Editable = Option<(std::sync::Weak<Decoded>, Box<CropSession>)>;

// A recipe contains only global operations. Pixel data, metadata and inserted
// content stay on their original photo. The current canvas angle is appended
// on Copy, or folded into the next operation that rasterizes it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Operation {
    Color(super::light_color::Adjustments),
    Filter {
        look: super::light_color::Adjustments,
        values: super::light_color::Adjustments,
    },
    Rotate(f32),
    Resize(Size),
    Flip(bool),
    Crop([f64; 4], CropMask),
    Perspective(super::perspective::Correction),
}
type Recipe = Arc<Vec<Operation>>;
impl Operation {
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Color(a) => a.valid(),
            Self::Filter { look, values } => look.valid() && values.valid(),
            Self::Rotate(a) => a.is_finite() && a.abs() <= 360.,
            Self::Resize(size) => output::scaled_dimensions((1, 1), *size).is_ok(),
            Self::Flip(_) => true,
            Self::Crop([x, y, r, b], mask) => {
                *x >= 0. && *y >= 0. && x < r && y < b && *r <= 1. && *b <= 1. && mask.valid()
            }
            Self::Perspective(c) => c.valid(),
        }
    }
}

fn crop_rect((w, h): (u32, u32), [l, t, r, b]: [f64; 4]) -> (u32, u32, u32, u32) {
    let scale = |v: f64, n: u32| (v * f64::from(n)).round() as u32;
    let x = scale(l, w).min(w - 1);
    let y = scale(t, h).min(h - 1);
    let width = scale(r, w).clamp(x + 1, w) - x;
    let height = scale(b, h).clamp(y + 1, h) - y;
    (x, y, width, height)
}

fn replay(source: &image::RgbaImage, steps: &[Operation]) -> Result<image::RgbaImage, String> {
    use std::borrow::Cow;
    let mut pixels = Cow::Borrowed(source);
    for step in steps {
        match *step {
            Operation::Rotate(angle) => {
                pixels = Cow::Owned(canvas::oriented_pixels(&pixels, angle)?)
            }
            Operation::Color(values) | Operation::Filter { values, .. } => {
                pixels = Cow::Owned(values.render(&pixels))
            }
            Operation::Flip(true) => image::imageops::flip_horizontal_in_place(pixels.to_mut()),
            Operation::Flip(false) => image::imageops::flip_vertical_in_place(pixels.to_mut()),
            Operation::Resize(size) => pixels = Cow::Owned(output::render(&pixels, 0., size)?),
            Operation::Perspective(correction) => {
                pixels = Cow::Owned(correction.render(&pixels)?);
            }
            Operation::Crop(bounds, ref shape) => {
                let (x, y, width, height) = crop_rect(pixels.dimensions(), bounds);
                pixels = Cow::Owned(crop_pixels(&pixels, (x, y, width, height), shape));
            }
        }
    }
    Ok(pixels.into_owned())
}

fn crop_pixels(
    image: &image::RgbaImage,
    (x, y, width, height): (u32, u32, u32, u32),
    shape: &CropMask,
) -> image::RgbaImage {
    let mut result = image::imageops::crop_imm(image, x, y, width, height).to_image();
    shape.cut_out(&mut result);
    result
}

// Keep the most recent step ready for instant undo. Older large frames
// can share their editable source and replay the recorded adjustments.
enum StoredPicture {
    Live(Picture),
    Cold {
        pixels: Option<Arc<Decoded>>,
        max_side: u32,
    },
}
enum EditStep {
    Rotation(f32),
    Pixels {
        label: &'static str,
        picture: StoredPicture,
        editable: Editable,
        recipe: Recipe,
        project: Option<steps::Chain>,
        canvas: Box<Canvas>,
    },
}

impl EditStep {
    fn compact(&mut self) {
        if let Self::Pixels {
            picture, editable, ..
        } = self
            && let StoredPicture::Live((source, texture)) = picture
            && source.pixels.as_raw().len() >= 8 * 1024 * 1024
        {
            let replay = editable
                .as_ref()
                .is_some_and(|(key, _)| key.ptr_eq(&Arc::downgrade(source)));
            *picture = StoredPicture::Cold {
                pixels: (!replay).then(|| source.clone()),
                max_side: texture.size().into_iter().max().unwrap_or(1) as u32,
            };
        }
    }
    fn bytes(&self, seen: &mut std::collections::HashSet<*const Decoded>) -> usize {
        let mut bytes = |im: &Arc<Decoded>, tex: usize| {
            if seen.insert(Arc::as_ptr(im)) {
                im.pixels.as_raw().len() + tex
            } else {
                0
            }
        };
        match self {
            Self::Rotation(_) => 0,
            Self::Pixels {
                picture,
                editable,
                project,
                ..
            } => {
                let frame = match picture {
                    StoredPicture::Live((im, tex)) => bytes(im, tex.byte_size()),
                    StoredPicture::Cold { pixels, .. } => {
                        pixels.as_ref().map_or(0, |im| bytes(im, 0))
                    }
                };
                frame
                    + project
                        .as_ref()
                        .map_or(0, |p| bytes(&p.source, 0) + p.insert_bytes())
                    + editable.as_ref().map_or(0, |(_, s)| {
                        bytes(&s.preview, s.texture.byte_size()) + s.selection.history_bytes()
                    })
            }
        }
    }

    fn swap(
        &mut self,
        current: &mut Picture,
        view: &mut Canvas,
        applied: &mut Recipe,
        areas: &mut Editable,
        chain: &mut Option<steps::Chain>,
        ctx: Option<&egui::Context>,
    ) -> Result<(), String> {
        match self {
            Self::Rotation(angle) => std::mem::swap(angle, &mut view.angle),
            Self::Pixels {
                picture,
                editable,
                canvas,
                project,
                recipe,
                ..
            } => {
                if let StoredPicture::Cold { pixels, max_side } = picture {
                    let ctx = ctx.ok_or("Image history unavailable")?;
                    let image = if let Some(p) = pixels {
                        p.clone()
                    } else {
                        let (key, session) =
                            editable.as_mut().ok_or("Image history unavailable")?;
                        let base = canvas::oriented_pixels(
                            &session.preview.pixels,
                            session.selection.angle(),
                        )?;
                        let image = Arc::new(Decoded {
                            pixels: session.selection.apply_areas(base),
                            format: session.preview.format.clone(),
                        });
                        *key = Arc::downgrade(&image);
                        image
                    };
                    let loaded = Loaded::new(image, *max_side);
                    let tex = super::load_texture(
                        ctx,
                        "History",
                        loaded.preview.as_ref().unwrap_or(&loaded.image.pixels),
                    );
                    *picture = StoredPicture::Live((loaded.image, tex));
                }
                let StoredPicture::Live(picture) = picture else {
                    unreachable!()
                };
                std::mem::swap(project, chain);
                std::mem::swap(recipe, applied);
                std::mem::swap(editable, areas);
                std::mem::swap(picture, current);
                std::mem::swap(canvas.as_mut(), view);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct EditHistory {
    context: Option<egui::Context>,
    undo: VecDeque<EditStep>,
    redo: VecDeque<EditStep>,
    rotation_start: Option<f32>,
    history_open: bool,
    project_tab: bool,
    revise: Option<(usize, Operation)>,
    pub(super) project: Option<steps::Chain>,
    replacing: Option<steps::Chain>,
    paste: Option<paste::Dialog>,
    truncated: bool,
    pub(super) recipe: Recipe,
    pending: Option<(&'static str, Recipe)>,
    applying: Option<Box<CropSession>>,
    pub(super) editable: Editable,
    // Visibility belongs to the open photo, not to a particular undo step.
    inventory_open: Option<bool>,
}

impl EditHistory {
    fn with_angle(base: &Recipe, angle: f32) -> Recipe {
        let mut steps = base.clone();
        if angle != 0. {
            Arc::make_mut(&mut steps).push(Operation::Rotate(angle));
        }
        steps
    }
    pub(super) fn stage(&mut self, angle: f32, step: Operation) {
        let label = step.label();
        let mut steps = Self::with_angle(&self.recipe, angle);
        Arc::make_mut(&mut steps).push(step);
        self.pending = Some((label, steps));
    }
    fn push(stack: &mut VecDeque<EditStep>, step: EditStep) -> bool {
        let previous = stack.len();
        stack.push_back(step);
        if previous > 0 {
            stack[previous - 1].compact();
        }
        // Count shared original pixels once. Always retain the newest step.
        let mut seen = std::collections::HashSet::new();
        let mut bytes = 0;
        let mut keep = 0;
        for s in stack.iter().rev().take(64) {
            bytes += s.bytes(&mut seen);
            if keep > 0 && bytes > 384 * 1024 * 1024 {
                break;
            }
            keep += 1;
        }
        stack.drain(..stack.len() - keep);
        stack.len() <= previous
    }

    fn record(&mut self, step: EditStep) {
        self.redo.clear();
        self.truncated |= Self::push(&mut self.undo, step);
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
        for (undo, stack) in [(true, &mut self.undo), (false, &mut self.redo)] {
            if let Some(EditStep::Rotation(angle)) = stack.back() {
                let mut view = canvas.clone();
                view.angle = *angle;
                stack.pop_back();
                let dropped = Self::push(
                    stack,
                    EditStep::Pixels {
                        label: "Rotation",
                        picture: StoredPicture::Live(picture.clone()),
                        editable: self
                            .editable
                            .as_ref()
                            .map(|(image, session)| (image.clone(), Box::new(session.snapshot()))),
                        recipe: self.recipe.clone(),
                        project: self.project.clone(),
                        canvas: Box::new(view),
                    },
                );
                self.truncated |= undo && dropped;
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
    pub(super) fn can_copy_edits(&self) -> bool {
        self.can_transform_image()
            && (!self.edit_history.recipe.is_empty() || self.canvas.angle != 0.)
    }
    pub(super) fn copy_edits(&mut self) {
        if self.can_copy_edits() {
            self.copied_edits =
                EditHistory::with_angle(&self.edit_history.recipe, self.canvas.angle);
            self.flash_caption("Edits copied");
        }
    }
    pub(super) fn apply_perspective(
        &mut self,
        ctx: &egui::Context,
        correction: super::perspective::Correction,
    ) {
        let Some((source, _)) = &self.picture else {
            self.editing_image = false;
            return;
        };
        let source = source.clone();
        // The correction samples the rotated image directly in a single pass.
        let step = Operation::Perspective(correction);
        self.edit_history.stage(0., step.clone());
        self.apply_steps(ctx, source, vec![step]);
    }

    fn apply_steps(&mut self, ctx: &egui::Context, source: Arc<Decoded>, steps: Vec<Operation>) {
        self.stop_slideshow(ctx);
        self.editing_image = true;
        let token = self.image_request;
        let max_side = self.max_texture_side;
        let send = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = replay(&source.pixels, &steps).map(|pixels| {
                Loaded::new(
                    Arc::new(Decoded {
                        pixels,
                        format: source.format.clone(),
                    }),
                    max_side,
                )
            });
            send(Reply::ImageEdited {
                token,
                result,
                keep_view: false,
            });
        });
    }
    pub(super) fn clear_image_edits(&mut self) {
        self.tools.magnifier.close();
        self.clear_status();
        self.preview_exit = None;
        self.tools.original = None;
        self.tools.split = None;
        self.recovery.reset();
        self.local.reset();
        self.original = None;
        self.animation = None;
        self.edit_history = EditHistory::default();
        self.edit_project = None;
        self.editing_image = false;
        self.crop = None;
        self.perspective = None;
        if self
            .export
            .as_ref()
            .is_some_and(|options| matches!(options.kind, ExportKind::Resize))
        {
            self.export = None;
        }
    }

    pub(super) fn reload_saved_image(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.edit_history.context = Some(ctx.clone());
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

    pub(super) fn revert_image(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() {
            return;
        }
        if !self.has_pixel_edits() {
            let before = self.canvas.angle;
            self.canvas.angle = 0.;
            self.finish_edit_controls(ctx, before, None);
            return;
        }
        let Some(original) = self.original.clone() else {
            return;
        };
        self.editing_image = true;
        let token = self.image_request;
        let max_side = self.max_texture_side;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            post(Reply::ImageEdited {
                token,
                result: Ok(Loaded::new(original, max_side)),
                keep_view: false,
            })
        });
    }

    pub(super) fn start_crop(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() {
            return;
        }
        self.stop_slideshow(ctx);
        if let Some((image, texture)) = &self.picture {
            self.editing_image = true;
            self.crop = Some(CropSession {
                export: None,
                revision: None,
                import: None,
                base_recipe: self.edit_history.recipe.clone(),
                preview: image.clone(),
                texture: texture.clone(),
                selection: CropSelection::new(self.canvas.angle),
            });
        }
    }

    pub(super) fn start_adjust(&mut self, ctx: &egui::Context, color: bool) {
        if !self.can_transform_image() {
            return;
        }
        // A project may be saved after several Apply cycles. Keep adjusting
        // the source and its live operations even before the first save.
        if self.can_reedit() {
            self.reedit(ctx);
            if color && let Some(crop) = &mut self.crop {
                crop.selection.resume_full_color(ctx);
            }
            return;
        }
        use super::region_effect::Mode;
        self.start_region_effect(ctx, if color { Mode::Color } else { Mode::Select });
        if let Some(crop) = &mut self.crop {
            crop.selection.start_full(color);
        }
    }

    pub(super) fn start_region_effect(
        &mut self,
        ctx: &egui::Context,
        mode: super::region_effect::Mode,
    ) {
        if !self.can_transform_image() {
            return;
        }
        self.transition = None;
        self.tools.magnifier.close();
        self.start_crop(ctx);
        let Some(crop) = &mut self.crop else { return };
        crop.selection.inventory_open = self.edit_history.inventory_open;
        match super::region_effect::RegionEffect::new(
            ctx,
            &crop.preview.pixels,
            crop.selection.angle(),
            mode,
        ) {
            Ok(effect) => crop.selection.set_effect(effect),
            Err(error) => {
                self.crop = None;
                self.editing_image = false;
                self.report(Err(error));
            }
        }
    }

    // Copy only reads a snapshot. Keep drawing the live editor, even if full-size
    // extraction spans several frames or the user changes the selection meanwhile.
    pub(super) fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(crop) = &self.crop else { return };
        if self.copying || crop.import.is_some() || !crop.selection.can_extract() {
            return;
        }
        let selection = crop.selection.editable_copy();
        let preview = crop.preview.clone();
        let post = post(self.sender.clone(), ctx.clone());
        self.copying = true;
        std::thread::spawn(move || {
            let result = selection
                .extract_selection(&preview.pixels)
                .map(|(pixels, _)| pixels);
            post(Reply::SelectionPixels(result));
        });
    }

    pub(super) fn insert_file(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        if !self.can_paste_into_area() {
            return;
        }
        let Some(crop) = &mut self.crop else { return };
        let (send, receive) = std::sync::mpsc::channel();
        crop.import = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result =
                crate::decode::decode(&path).map(|decoded| AreaTransfer::Insert(decoded.pixels));
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }
    pub(super) fn can_reedit(&self) -> bool {
        self.can_transform_image() && self.matching_adjustments()
    }

    fn matching_adjustments(&self) -> bool {
        self.canvas.angle == 0.
            && self
                .edit_history
                .editable
                .as_ref()
                .is_some_and(|(result, _)| {
                    self.picture
                        .as_ref()
                        .is_some_and(|(image, _)| result.ptr_eq(&Arc::downgrade(image)))
                })
    }

    pub(super) fn can_toggle_adjustments(&self) -> bool {
        if let Some(crop) = &self.crop {
            return crop.selection.has_adjustments();
        }
        self.slideshow.is_none()
            && self.tools.grid.is_none()
            && !self.tools.review.active
            && self.matching_adjustments()
            && self
                .edit_history
                .editable
                .as_ref()
                .is_some_and(|(_, c)| c.selection.has_adjustments())
    }

    pub(super) fn adjustments_visible(&self, ctx: &egui::Context) -> bool {
        if let Some(crop) = &self.crop {
            return crop.selection.inventory_visible(ctx);
        }
        self.edit_history.inventory_open != Some(false) && self.can_toggle_adjustments()
    }

    pub(super) fn toggle_adjustments(&mut self, ctx: &egui::Context) {
        if !self.can_toggle_adjustments() {
            return;
        }
        let open = Some(!self.adjustments_visible(ctx));
        self.edit_history.inventory_open = open;
        if let Some(crop) = &mut self.crop {
            crop.selection.inventory_open = open;
        }
        ctx.request_repaint();
    }

    // Apply returns to ordinary viewing, with its own undo/redo and save
    // commands. Only open an editing session when a row is followed.
    pub(super) fn viewer_adjustments(&mut self, ctx: &egui::Context) {
        if !self.adjustments_visible(ctx) || self.crop.is_some() {
            return;
        }
        let disabled =
            !self.can_transform_image() || self.image_dialog_open() || self.settings_open;
        let history = [self.edit_history.can_undo(), self.edit_history.can_redo()];
        let Some((_, applied)) = &mut self.edit_history.editable else {
            return;
        };
        let action = applied
            .selection
            .draw_inventory_panel(ctx, disabled, history);
        if !disabled && let Some(action) = action {
            match action {
                InventoryAction::History(redo) => self.step_edit_history(redo),
                InventoryAction::Hide => self.toggle_adjustments(ctx),
                target => {
                    self.reedit(ctx);
                    if let Some(crop) = &mut self.crop {
                        // Following a row keeps the panel open even on a
                        // compact screen where a new edit uses a popup.
                        crop.selection.inventory_open = Some(true);
                        crop.selection.revisit_inventory(ctx, target);
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn reedit(&mut self, ctx: &egui::Context) {
        if self.can_reedit() {
            self.stop_slideshow(ctx);
            self.tools.magnifier.close();
            self.crop = self.edit_history.editable.as_ref().map(|(_, original)| {
                let mut reopened = original.snapshot();
                reopened.selection.inventory_open = self.edit_history.inventory_open;
                reopened.selection.reopen_adjustments();
                reopened
            });
            self.editing_image = true;
        }
    }

    pub(super) fn paste_into_area(
        &mut self,
        ctx: &egui::Context,
        image: Result<image::RgbaImage, String>,
    ) {
        if self.can_paste_into_area()
            && let Some(crop) = self.crop.as_mut()
        {
            crop.selection.paste(ctx, image);
        }
    }

    pub(super) fn region_editor_open(&self) -> bool {
        self.crop
            .as_ref()
            .is_some_and(|crop| crop.selection.is_area_editor())
    }

    // Only the selection menu advertises image shortcuts in Edit Area.
    // Leave text fields and other open popups in charge of their own keys.
    pub(super) fn area_clipboard_shortcut_allowed(ctx: &egui::Context) -> bool {
        !super::native_menu::text_focused(ctx)
            && (!egui::Popup::is_any_open(ctx)
                || egui::Popup::is_id_open(ctx, CropSelection::selection_menu_id()))
    }

    pub(super) fn area_history_available(&self, ctx: &egui::Context) -> bool {
        self.crop
            .as_ref()
            .is_some_and(|c| c.import.is_none() && c.selection.is_area_editor())
            && self.picker.is_none()
            && self.preview_exit.is_none()
            && !egui::Popup::is_any_open(ctx)
            && !ctx.input(|i| i.pointer.primary_down())
    }

    pub(super) fn applying_areas(&self) -> bool {
        self.edit_history.applying.is_some()
    }

    pub(super) fn show_crop(&mut self, ctx: &egui::Context) {
        if self.poll_crop_export(ctx) {
            return;
        }
        // The worker owns the full-resolution edit. Keep the existing preview
        // on screen until its replacement is available, without accepting input.
        if let Some(pending) = self.edit_history.applying.as_mut() {
            let pixels = &pending.preview.pixels;
            pending.selection.region_editor(
                ctx,
                pending.texture.id(),
                [pixels.width(), pixels.height()],
                true,
            );
            return;
        }
        let confirming = self.confirming_preview();
        let Some(crop) = &mut self.crop else {
            return;
        };
        let size = [crop.preview.pixels.width(), crop.preview.pixels.height()];
        let area = crop.selection.is_area_editor();
        let received = crop.import.is_some();
        if let Some(rx) = &crop.import {
            use std::sync::mpsc::TryRecvError;
            let transfer = rx.try_recv();
            if !matches!(transfer, Err(TryRecvError::Empty)) || confirming {
                crop.import = None;
            }
            match transfer {
                Err(TryRecvError::Empty) if !confirming => {
                    crop.selection
                        .region_editor(ctx, crop.texture.id(), size, true);
                    let modal = egui::Modal::new("area-import".into())
                        .frame(crate::theme::floating(ctx).inner_margin(16))
                        .show(ctx, |ui| {
                            ui.set_width(286.);
                            super::panel_ui::dialog_header(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(crate::i18n::tr("Opening image…"));
                                });
                            });
                            if super::panel_ui::dialog_button(
                                ui,
                                super::Glyph::Close,
                                "Cancel",
                                false,
                            )
                            .clicked()
                            {
                                ui.close();
                            }
                        });
                    if modal.should_close() {
                        crop.import = None;
                    }
                    return;
                }
                Ok(Ok(AreaTransfer::Insert(pixels))) => crop.selection.paste(ctx, Ok(pixels)),
                Ok(Ok(AreaTransfer::Lift(pixels, rect))) => crop.selection.lift(ctx, pixels, rect),
                Ok(Err(error)) => crop.selection.notify(ctx, error),
                Err(_) => {}
            }
        }
        crop.selection
            .set_transfer_busy(self.copying || self.picker.is_some() || confirming);
        if area {
            crop.selection.connect_color(
                &crop.preview,
                self.tools.magnifier.options,
                self.copied_adjustments,
                confirming,
            );
        }
        let mut action = crop.selection.show(ctx, crop.texture.id(), size);
        if area {
            self.edit_history.inventory_open = crop.selection.inventory_open;
            (self.tools.magnifier.options, self.copied_adjustments) = crop.selection.color_state();
        }
        crop.selection.pick_color(ctx, &crop.preview.pixels);
        if !confirming
            && !received
            && !self.copying
            && self.picker.is_none()
            && crop.selection.can_extract()
        {
            let copy = action.is_none()
                && Self::area_clipboard_shortcut_allowed(ctx)
                && ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::C)
                        || i.events.contains(&egui::Event::Copy)
                });
            if copy || action == Some(CropAction::CopySelection) {
                egui::Popup::close_id(ctx, CropSelection::selection_menu_id());
                self.copy_selection(ctx);
                return;
            }
            if action == Some(CropAction::LiftSelection) {
                crop.lift_selection(ctx);
                return;
            }
        }
        if !confirming && action == Some(CropAction::InsertFile) {
            self.pick(super::PickKind::InsertFile);
            return;
        }
        if !confirming && matches!(action, Some(CropAction::Paste)) {
            self.paste_image(ctx);
            return;
        }
        if confirming || matches!(action, Some(CropAction::Cancel)) {
            let (changed, bounds) = crop.selection.pending_crop(size);
            if !self.confirm_preview_exit(
                ctx,
                if area { "Adjust Image" } else { "Crop Image" },
                changed,
                bounds.is_some(),
            ) {
                return;
            }
            action = bounds;
        }
        let Some(CropAction::Apply {
            x,
            y,
            width,
            height,
        }) = action
        else {
            return;
        };
        if self.separate_crops() {
            self.pick(super::PickKind::CropFolder);
            return;
        }
        let mut crop = self.crop.take().expect("active crop");
        let angle = crop.selection.angle();
        let mask = if !area && crop.selection.multiple() {
            crop.selection
                .crop_set(size)
                .expect("complete selection")
                .mask()
        } else {
            CropMask::single(crop.selection.crop_shape.clone())
        };
        if area {
            let mut recipe = EditHistory::with_angle(&crop.base_recipe, angle);
            let label = if let Some((values, filter)) = crop.selection.global_color() {
                let step = filter.map_or(Operation::Color(values), |look| Operation::Filter {
                    look,
                    values,
                });
                let label = step.label();
                Arc::make_mut(&mut recipe).push(step);
                label
            } else {
                "Adjust Image"
            };
            self.edit_history.pending = Some((label, recipe));
        } else {
            let (w, h) = canvas::oriented_size(crop.preview.pixels.dimensions(), angle);
            let (w, h) = (f64::from(w), f64::from(h));
            self.edit_history.stage(
                angle,
                Operation::Crop(
                    [
                        f64::from(x) / w,
                        f64::from(y) / h,
                        f64::from(x + width) / w,
                        f64::from(y + height) / h,
                    ],
                    mask.clone(),
                ),
            );
        }
        if let Some(revision) = crop.revision.take() {
            let steps = if area {
                vec![steps::adjustment(&crop.selection)]
            } else {
                let (_, recipe) = self.edit_history.pending.as_ref().unwrap();
                recipe
                    .iter()
                    .skip(self.edit_history.recipe.len())
                    .cloned()
                    .map(crate::crop::editable::Step::transform)
                    .collect()
            };
            self.edit_history.pending = None;
            self.revise_project(ctx, revision.replace(steps));
            return;
        }
        self.edit_history.applying = area.then(|| {
            crop.selection
                .prepare_composition(ctx, &crop.preview.pixels);
            let mut pending = Box::new(crop.snapshot());
            pending.selection.carry_preview(&crop.selection);
            pending
        });
        let max_side = self.max_texture_side;
        let token = self.image_request;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let source = &crop.preview.pixels;
            let angle = crop.selection.angle();
            let pixels = if area {
                canvas::oriented_pixels(source, angle)
                    .map(|pixels| crop.selection.apply_areas(pixels))
            } else {
                let render =
                    |image: &image::RgbaImage| crop_pixels(image, (x, y, width, height), &mask);
                if angle == 0. {
                    Ok(render(source))
                } else {
                    canvas::oriented_pixels(source, angle).map(|image| render(&image))
                }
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
        self.edit_history
            .stage(image.angle, Operation::Resize(size));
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
        self.edit_history
            .stage(image.angle, Operation::Flip(horizontal));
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
        let quit = matches!(self.preview_exit, Some(super::PreviewExit::Applying));
        if quit {
            self.preview_exit = None;
        }
        self.edit_history.context = Some(ctx.clone());
        let mut areas = self.edit_history.applying.take();
        if let Some(session) = areas.as_mut() {
            session.selection.release_preview();
        }
        let (label, next_recipe) = self
            .edit_history
            .pending
            .take()
            .unwrap_or_else(|| ("Revert to Original", Recipe::default()));
        if result.is_err() {
            self.edit_history.replacing = None;
        }
        match result {
            Ok(loaded) => {
                let new_project = self.next_project(&areas, label, &next_recipe);
                let project = std::mem::replace(&mut self.edit_history.project, new_project);
                let same_frame = areas.is_some()
                    && self.picture.as_ref().is_some_and(|(old, _)| {
                        canvas::oriented_size(old.pixels.dimensions(), self.canvas.angle)
                            == loaded.image.pixels.dimensions()
                    });
                // Keep the editable group with the exact rendered pixels it
                // belongs to, even when jumping over several later operations.
                let editable = std::mem::replace(
                    &mut self.edit_history.editable,
                    areas.map(|session| (Arc::downgrade(&loaded.image), session)),
                );
                if let Some(player) = &mut self.animation {
                    player.paused = true;
                }
                let texture = self.texture(ctx, &loaded);
                let previous = self.picture.replace((loaded.image, texture));
                let canvas = if keep_view {
                    self.canvas.clone()
                } else {
                    std::mem::take(&mut self.canvas)
                };
                if same_frame {
                    // Rotation is now in the pixels. Keep the screen-space zoom
                    // and pan, and leave the old angle intact in the undo step.
                    self.canvas.sync_view(&canvas);
                }
                if let Some(picture) = previous {
                    self.edit_history.finish_rotation(canvas.angle);
                    let recipe = std::mem::replace(&mut self.edit_history.recipe, next_recipe);
                    self.edit_history.record(EditStep::Pixels {
                        label,
                        project,
                        editable,
                        recipe,
                        picture: StoredPicture::Live(picture),
                        canvas: Box::new(canvas),
                    });
                }
                self.transition = None;
                self.notify_edit();
                if quit {
                    self.finish_preview_exit(ctx, true);
                }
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
            self.notify_edit();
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
        self.traverse_edit_history(redo, 1);
    }

    fn traverse_edit_history(&mut self, redo: bool, steps: usize) {
        self.extras.notice = None;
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
        let start = self.canvas.clone();
        let size = self.picture.as_ref().map(|p| p.0.pixels.dimensions());
        let count = steps.min(from.len());
        for _ in 0..count {
            let mut step = from.pop_back().expect("bounded history jump");
            if let Err(err) = step.swap(
                self.picture.as_mut().expect("loaded image"),
                &mut self.canvas,
                &mut history.recipe,
                &mut history.editable,
                &mut history.project,
                history.context.as_ref(),
            ) {
                from.push_back(step);
                self.report(Err(err));
                return;
            }
            let dropped = EditHistory::push(to, step);
            history.truncated |= redo && dropped;
        }
        if count > 0 {
            if self.picture.as_ref().map(|p| p.0.pixels.dimensions()) == size
                && start.angle == self.canvas.angle
            {
                self.canvas.sync_view(&start);
            }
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
pub(super) use tests::click_dialog;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    pub(super) fn settle(viewer: &mut Viewer, ctx: &egui::Context) {
        let start = Instant::now();
        while viewer.loading || viewer.editing_image || viewer.saving_image || viewer.info.saving {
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

    pub(in crate::viewer) fn click_dialog(
        v: &mut Viewer,
        ctx: &egui::Context,
        show: fn(&mut Viewer, &egui::Context),
        label: &str,
    ) {
        click_at_size(v, ctx, show, label, egui::vec2(680., 420.));
    }

    fn click_at_size(
        v: &mut Viewer,
        ctx: &egui::Context,
        show: fn(&mut Viewer, &egui::Context),
        label: &str,
        size: egui::Vec2,
    ) {
        ctx.enable_accesskit();
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| show(v, ctx),
            )
        };
        frame(v, vec![]);
        let mut out = frame(v, vec![]);
        if v.region_editor_open() && matches!(label, "Shadows & Highlights" | "Light & Color ▾") {
            // The compact editor scrolls groups below the two rows of quick tools.
            for _ in 0..12 {
                let panel = egui::AreaState::load(ctx, "area-tool-panel".into())
                    .unwrap()
                    .rect();
                if crate::crop::command_position_in(&out, label, panel.shrink(16.)).is_some() {
                    break;
                }
                let mut events = vec![egui::Event::PointerMoved(
                    panel.center_bottom() - egui::vec2(0., 30.),
                )];
                events.extend((0..5).map(|_| egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -5.),
                    modifiers: egui::Modifiers::NONE,
                }));
                frame(v, events);
                out = frame(v, vec![]);
            }
        }
        let mut matches = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        });
        // In Adjust Image, prefer a floating tool over a step with the same
        // title underneath it. Dialogs use the first labeled control.
        let pos = if v.region_editor_open() {
            matches.next_back()
        } else {
            matches.next()
        }
        .or_else(|| crate::crop::command_position(&out, label))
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
    fn cancelling_area_import_keeps_the_editor_open() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.accept_paste(&ctx, image::RgbaImage::new(90, 60));
        v.start_region_effect(&ctx, crate::viewer::region_effect::Mode::Blur);
        let (sender, rx) = std::sync::mpsc::channel();
        v.crop.as_mut().unwrap().import = Some(rx);
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Cancel");
        assert!(v.crop.as_ref().unwrap().import.is_none());
        assert!(sender.send(Err("late response".into())).is_err());
        assert!(v.region_editor_open());
    }

    #[test]
    fn applied_edits_show_one_temporary_notice_and_keep_undo_available() {
        use crate::layout::Layout;
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.accept_paste(&ctx, image::RgbaImage::new(64, 32));
        let draw = |v: &mut Viewer| {
            let frame = |v: &mut Viewer| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(900., 600.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        v.workspace(ctx);
                        v.edit_notice(ctx);
                    },
                )
            };
            frame(v);
            frame(v)
                .shapes
                .iter()
                .filter(|s| {
                    matches!(&s.shape,
                        egui::Shape::Text(t) if t.galley.text() == "Image edit applied."
                    )
                })
                .count()
        };
        for layout in [Layout::FloatingControls, Layout::StudioDesk] {
            v.layout = layout;
            for rotation in [true, false] {
                if rotation {
                    let before = v.canvas.angle;
                    v.canvas.rotate_by(90.);
                    v.finish_edit_controls(&ctx, before, None);
                } else {
                    v.flip_image(&ctx, true);
                    settle(&mut v, &ctx);
                }
                assert_eq!(draw(&mut v), 1, "{layout:?}, rotation={rotation}");
                v.extras.notice.as_mut().unwrap().1 -= Duration::from_secs(4);
                assert_eq!(draw(&mut v), 0, "{layout:?}, rotation={rotation}");
                assert!(v.status.is_empty() && v.extras.notice.is_none());
                assert!(v.edit_history.can_undo());
                v.step_edit_history(false);
                assert!(v.edit_history.can_redo());
                assert_eq!(v.status, "Image edit undone.");
                v.status_until = Some(Instant::now());
                draw(&mut v);
                assert!(v.status.is_empty());
            }
        }
    }

    #[test]
    fn a_new_message_replaces_the_old_timer_and_errors_stay_visible() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.accept_paste(&ctx, image::RgbaImage::new(64, 32));
        v.report(Ok("Image edit redone.".into()));
        assert!(v.status_until.is_some());
        v.report(Ok("Image copied to clipboard.".into()));
        assert!(v.status.is_empty() && v.status_until.is_none());
        assert!(matches!(v.browse.note, Some(("Copied", _))));
        v.report(Ok("Metadata saved.".into()));
        assert!(v.status.is_empty() && matches!(v.browse.note, Some(("Saved", _))));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saved.png");
        v.picture.as_ref().unwrap().0.pixels.save(&path).unwrap();
        v.browse.private = true;
        v.file = Some(path.clone());
        v.reload_saved_image(&ctx, path);
        assert!(v.loading && v.status_until.is_none());
        settle(&mut v, &ctx);
        assert!(v.status.is_empty() && matches!(v.browse.note, Some(("Saved", _))));
        v.notify_edit();
        assert!(v.browse.note.is_none() && v.extras.notice.is_some());
        v.report(Err("Save failed".into()));
        assert!(v.error && v.status_until.is_none() && v.extras.notice.is_none());
        let _ = ctx.run(Default::default(), |ctx| {
            v.workspace(ctx);
            v.edit_notice(ctx);
        });
        assert_eq!(v.status, "Save failed");
    }

    #[test]
    fn shortcut_help_suspends_browsing_and_closes_at_minimum_window_size() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        key(&mut viewer, &ctx, egui::Modifiers::NONE, egui::Key::F1);
        assert!(viewer.shortcuts_open);
        assert!(viewer.image_dialog_open());
        click_dialog(&mut viewer, &ctx, Viewer::show_shortcuts, "Close");
        assert!(!viewer.shortcuts_open);
    }

    #[test]
    fn leaving_a_rotated_image_waits_for_cancel_discard_or_successful_save() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("one.png");
        let second = dir.path().join("two.png");
        let pixels = image::RgbaImage::new(8, 4);
        pixels.save(&first).unwrap();
        pixels.save(&second).unwrap();
        viewer.open_file(first.clone());
        settle(&mut viewer, &ctx);
        viewer.canvas.rotate_by(90.);
        viewer.canvas.set_zoom(2.);
        viewer.lock_zoom = true;
        viewer.browse_image(second.clone());
        assert_eq!(viewer.file.as_ref(), Some(&first));
        click_dialog(&mut viewer, &ctx, Viewer::unsaved_prompt, "Cancel");
        assert!(viewer.pending_leave.is_none());
        assert_eq!(viewer.canvas.angle, 90.);
        viewer.open_file(second.clone());
        click_dialog(&mut viewer, &ctx, Viewer::unsaved_prompt, "Discard");
        settle(&mut viewer, &ctx);
        assert_eq!(viewer.file.as_ref(), Some(&second));
        assert_eq!(viewer.canvas.zoom, Some(2.));
        assert_eq!(viewer.canvas.angle, 0.);
        assert_eq!(image::image_dimensions(&first).unwrap(), (8, 4));

        viewer.lock_zoom = false;
        viewer.canvas.rotate_by(90.);
        viewer.open_file(first.clone());
        std::fs::remove_file(&second).unwrap();
        click_dialog(&mut viewer, &ctx, Viewer::unsaved_prompt, "Save");
        settle(&mut viewer, &ctx);
        assert!(viewer.error && viewer.pending_leave.is_some());
        assert_eq!(viewer.file.as_ref(), Some(&second));
        assert_eq!(viewer.canvas.angle, 90.);
        pixels.save(&second).unwrap();
        click_dialog(&mut viewer, &ctx, Viewer::unsaved_prompt, "Save");
        settle(&mut viewer, &ctx);
        assert!(viewer.pending_leave.is_none());
        assert_eq!(viewer.file.as_ref(), Some(&first));
        assert_eq!(viewer.canvas.zoom, None);
        assert_eq!(image::image_dimensions(&second).unwrap(), (4, 8));
    }

    #[test]
    fn animation_pauses_for_edits_and_releases_frames_on_navigation() {
        use image::{
            Frame, Rgba, RgbaImage,
            codecs::gif::{GifEncoder, Repeat},
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.gif");
        {
            let mut encoder = GifEncoder::new(std::fs::File::create(&path).unwrap());
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for v in [40, 90] {
                encoder
                    .encode_frame(Frame::new(RgbaImage::from_pixel(
                        2,
                        2,
                        Rgba([v, 0, 0, 255]),
                    )))
                    .unwrap();
            }
        }
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.recents = Default::default();
        viewer.open_file(path);
        settle(&mut viewer, &ctx);
        let tick = |v: &mut Viewer, time| {
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| v.tick_animation(ctx),
            );
        };
        let color = |v: &Viewer| v.picture.as_ref().unwrap().0.pixels[(0, 0)][0];
        key(&mut viewer, &ctx, egui::Modifiers::NONE, egui::Key::Space);
        tick(&mut viewer, 1.);
        assert!(viewer.animation.as_ref().unwrap().paused);
        assert_eq!(color(&viewer), 40);
        key(&mut viewer, &ctx, egui::Modifiers::NONE, egui::Key::Space);
        viewer.toggle_grid();
        for time in [1.2, 1.4, 1.6] {
            tick(&mut viewer, time);
            assert_eq!(color(&viewer), 40);
            assert!(!viewer.animation.as_ref().unwrap().paused);
        }
        viewer.toggle_grid();
        let start = Instant::now();
        while color(&viewer) != 90 {
            tick(&mut viewer, 2.);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!viewer.has_pixel_edits());
        viewer.flip_image(&ctx, true);
        settle(&mut viewer, &ctx);
        tick(&mut viewer, 3.);
        assert!(viewer.has_pixel_edits() && viewer.animation.as_ref().unwrap().paused);
        assert_eq!(color(&viewer), 90);
        viewer.step_edit_history(false);
        assert!(!viewer.has_pixel_edits());
        let still = dir.path().join("still.png");
        RgbaImage::new(1, 1).save(&still).unwrap();
        viewer.open_file(still);
        settle(&mut viewer, &ctx);
        tick(&mut viewer, 4.);
        assert!(viewer.animation.is_none());
        assert_eq!(color(&viewer), 0);
    }

    #[test]
    fn dragging_split_changes_only_the_divider() {
        use egui::{Event, Key, Modifiers as M, pos2};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        image::RgbaImage::from_fn(500, 300, |x, _| image::Rgba([x as u8, 0, 0, 255]))
            .save(&path)
            .unwrap();
        v.open_file(path);
        settle(&mut v, &ctx);
        v.flip_image(&ctx, true);
        settle(&mut v, &ctx);
        v.canvas.set_zoom(2.);
        key(&mut v, &ctx, M::SHIFT, Key::O);
        assert_eq!(v.tools.split, Some(0.5));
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
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| v.image_stage(ui, false));
                },
            )
        };
        let photo = |out: &egui::FullOutput, id| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id == id => {
                        Some((s.clip_rect, m.vertices[0].pos))
                    }
                    _ => None,
                })
                .expect("visible photo")
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: M::NONE,
        };
        let start = pos2(340., 210.);
        let end = pos2(476., 210.);
        let edited = v.picture.as_ref().unwrap().1.id();
        let initial = photo(&frame(&mut v, vec![Event::PointerMoved(start)]), edited);
        frame(&mut v, vec![button(start, true)]);
        frame(&mut v, vec![Event::PointerMoved(end)]);
        let out = frame(&mut v, vec![button(end, false)]);
        assert!((v.tools.split.unwrap() - 0.7).abs() < 0.001);
        let original = photo(&out, v.tools.original.as_ref().unwrap().id());
        assert!((original.0.right() - end.x).abs() < 1.);
        assert_eq!(original.1, initial.1);
        assert_eq!(photo(&out, edited), initial);
        assert_eq!(v.canvas.zoom_ratio(), 2.);
        key(&mut v, &ctx, M::NONE, Key::Escape);
        assert!(v.tools.split.is_none());
        assert!(v.has_pixel_edits());
        v.step_edit_history(false);
        assert!(!v.has_pixel_edits());
    }

    #[test]
    fn comparison_pins_left_tracks_zoom_and_browses_right() {
        use egui::{Key, Modifiers as M};
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.recents = Default::default();
        let dir = tempfile::tempdir().unwrap();
        for n in 1..=3 {
            image::RgbaImage::from_pixel(200, 150, image::Rgba([n, 0, 0, 255]))
                .save(dir.path().join(format!("{n}.png")))
                .unwrap();
        }
        viewer.open_file(dir.path().join("1.png"));
        settle(&mut viewer, &ctx);
        viewer.entries = crate::work::folder(dir.path()).unwrap();
        let pinned = viewer.picture.as_ref().unwrap().1.id();
        viewer.canvas.set_zoom(2.);
        key(&mut viewer, &ctx, M::NONE, Key::C);
        settle(&mut viewer, &ctx);
        assert_eq!(viewer.reference.as_ref().unwrap().texture.id(), pinned);
        assert_eq!(viewer.file, Some(dir.path().join("2.png")));
        assert_eq!(viewer.canvas.zoom_ratio(), 2.);
        viewer.canvas.set_zoom(3.);
        let paint = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(720., 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
                },
            )
        };
        viewer.transition = None;
        let out = paint(&mut viewer);
        let middle = |id| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == id => {
                        Some(s.clip_rect.center().x)
                    }
                    _ => None,
                })
                .expect("visible photo")
        };
        assert!(middle(pinned) < middle(viewer.picture.as_ref().unwrap().1.id()));
        assert_eq!(viewer.reference.as_ref().unwrap().canvas.zoom_ratio(), 3.);
        key(&mut viewer, &ctx, M::NONE, Key::ArrowRight);
        settle(&mut viewer, &ctx);
        assert_eq!(viewer.file, Some(dir.path().join("3.png")));
        assert_eq!(viewer.canvas.zoom_ratio(), 3.);
        assert_eq!(viewer.reference.as_ref().unwrap().texture.id(), pinned);
        key(&mut viewer, &ctx, M::NONE, Key::Escape);
        assert!(viewer.reference.is_none());
        assert_eq!(viewer.file, Some(dir.path().join("3.png")));
    }

    #[test]
    fn copied_operations_use_next_photo_pixels_and_paste_as_one_undo_step() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.recents = Default::default();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        image::RgbaImage::new(6, 6).save(&a).unwrap();
        let pixels =
            image::RgbaImage::from_fn(22, 10, |x, y| image::Rgba([x as u8, y as u8, 33, 255]));
        pixels.save(&b).unwrap();
        v.open_file(a);
        settle(&mut v, &ctx);
        v.flip_image(&ctx, true);
        settle(&mut v, &ctx);
        v.canvas.rotate_by(90.);
        v.copy_edits();
        assert_eq!(v.copied_edits.len(), 2);
        v.revert_image(&ctx);
        settle(&mut v, &ctx);
        v.open_file(b.clone());
        settle(&mut v, &ctx);
        v.paste_edits(&ctx);
        assert!(v.paste_open());
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, pixels);
        click_dialog(&mut v, &ctx, Viewer::show_paste_edits, "Apply");
        assert!(!v.paste_open());
        settle(&mut v, &ctx);
        let expected = image::imageops::rotate90(&image::imageops::flip_horizontal(&pixels));
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
        v.step_edit_history(false);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, pixels);
        assert!(!v.can_copy_edits());
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
        assert!(v.can_copy_edits());
        assert_eq!(image::open(b).unwrap().to_rgba8(), pixels);
        let cropped = replay(
            &pixels,
            &[Operation::Crop([0.5, 0., 1., 0.5], Default::default())],
        )
        .unwrap();
        assert_eq!(cropped.dimensions(), (11, 5));
        assert_eq!(cropped[(0, 0)], pixels[(11, 0)]);
    }
    #[test]
    fn revert_restores_the_loaded_image_and_undo_recovers_all_edits() {
        use crate::chrome::EditAction;
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.recents = Default::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("revert.png");
        let pixels =
            image::RgbaImage::from_fn(16, 8, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        pixels.save(&path).unwrap();
        viewer.open_file(path.clone());
        settle(&mut viewer, &ctx);
        assert!(!viewer.image_edit_tools().can_revert);
        viewer.canvas.rotate_by(90.);
        viewer.apply_image_edit(&ctx, EditAction::Revert);
        assert!(viewer.tools.reset);
        viewer.tools.reset = false;
        viewer.revert_image(&ctx);
        assert_eq!(viewer.canvas.angle, 0.);
        viewer.step_edit_history(false);
        assert_eq!(viewer.canvas.angle, 90.);
        viewer.flip_image(&ctx, true);
        settle(&mut viewer, &ctx);
        viewer.canvas.rotate_by(45.);
        let edited = viewer.picture.as_ref().unwrap().0.clone();
        assert!(viewer.image_edit_tools().can_revert);
        viewer.apply_image_edit(&ctx, EditAction::Revert);
        assert!(viewer.tools.reset);
        viewer.tools.reset = false;
        viewer.revert_image(&ctx);
        settle(&mut viewer, &ctx);
        assert!(!viewer.image_edit_tools().can_revert);
        assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, pixels);
        viewer.step_edit_history(false);
        assert_eq!(viewer.canvas.angle, 45.);
        assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &edited));
        viewer.step_edit_history(true);
        assert!(!viewer.has_pixel_edits());
        assert_eq!(viewer.canvas.angle, 0.);
        assert_eq!(image::open(path).unwrap().to_rgba8(), pixels);
    }

    #[test]
    fn compact_export_options_in_every_language_and_theme() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::new(240, 120),
            format: "PNG".into(),
        });
        let tex = super::super::load_texture(&ctx, "preview", &source.pixels);
        v.file = Some("test.png".into());
        v.picture = Some((source.clone(), tex));
        v.original = Some(source);
        v.open_export(ExportKind::SaveAs);
        v.export.as_mut().unwrap().sharing.target_kb = Some(500);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680., 420.));
        for &language in crate::i18n::Language::ALL {
            language.activate();
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                for _ in 0..3 {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| v.export_options(ctx),
                    );
                }
                let rect = ctx
                    .read_response(egui::Id::new("seyir-export-options"))
                    .unwrap()
                    .rect;
                assert!(
                    screen.expand(1.).contains_rect(rect),
                    "{language:?} {rect:?}"
                );
            }
        }
        crate::i18n::Language::English.activate();
    }

    fn type_resize_value(v: &mut Viewer, ctx: &egui::Context, field: &str, value: &str) {
        click_dialog(v, ctx, Viewer::export_options, field);
        // Exercise the live preview between keystrokes, including incomplete
        // decimals and values that momentarily fall outside the allowed range.
        let enter = |pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for event in value
            .chars()
            .map(|c| egui::Event::Text(c.to_string()))
            .chain([enter(true), enter(false)])
        {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(680., 420.),
                    )),
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| v.export_options(ctx),
            );
        }
    }

    #[test]
    fn resize_has_one_live_preview_and_all_output_dialogs_fit_the_minimum_window() {
        use egui::{Pos2, Rect, Shape, vec2};
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::new(240, 120),
            format: "PNG".into(),
        });
        let texture = super::super::load_texture(&ctx, "resize", &source.pixels);
        viewer.file = Some(format!("{}.png", "Long filename ".repeat(15)).into());
        viewer.picture = Some((source.clone(), texture.clone()));
        viewer.original = Some(source);
        viewer.canvas.rotate_by(90.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let frame = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| v.export_options(ctx),
            )
        };
        let has = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.job.text == label))
        };
        for mode in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.set_theme(mode);
            for kind in [ExportKind::Resize, ExportKind::Copy, ExportKind::SaveAs] {
                viewer.open_export(kind);
                click_dialog(&mut viewer, &ctx, Viewer::export_options, "50%");
                let out = frame(&mut viewer);
                assert!(has(&out, "120 × 240 px") && has(&out, "60 × 120 px"));
                let previews: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Mesh(mesh) if mesh.texture_id == texture.id() => {
                            Some(mesh.calc_bounds())
                        }
                        _ => None,
                    })
                    .collect();
                assert!(previews[0].height() > previews[0].width());
                let resize = matches!(kind, ExportKind::Resize);
                if resize {
                    assert_eq!(previews.len(), 1);
                    assert!(!has(&out, "Custom") && !has(&out, "200%"));
                    assert!(has(&out, "Allow enlargement") && has(&out, "75%"));
                    assert!(has(&out, "By Percentage") && has(&out, "By File Size"));
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "By Dimensions");
                    let out = frame(&mut viewer);
                    assert!(has(&out, "Width") && has(&out, "Height"));
                    assert!(has(&out, "60 × 120 px"));
                    assert!(!has(&out, "640 px"));
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "180 px");
                    assert!(has(&frame(&mut viewer), "90 × 180 px"));
                    type_resize_value(&mut viewer, &ctx, "90 px", "320");
                    assert_eq!(viewer.export.as_ref().unwrap().size, Size::Original);
                    click_dialog(
                        &mut viewer,
                        &ctx,
                        Viewer::export_options,
                        "Allow enlargement",
                    );
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "640 px");
                    assert!(has(&frame(&mut viewer), "320 × 640 px"));
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "By Percentage");
                    assert!(has(&frame(&mut viewer), "200%"));
                    click_dialog(
                        &mut viewer,
                        &ctx,
                        Viewer::export_options,
                        "Allow enlargement",
                    );
                    assert_eq!(viewer.export.as_ref().unwrap().size, Size::Original);
                    type_resize_value(&mut viewer, &ctx, "100%", "65");
                    assert!(has(&frame(&mut viewer), "78 × 156 px"));
                    type_resize_value(&mut viewer, &ctx, "65%", "180");
                    assert_eq!(viewer.export.as_ref().unwrap().size, Size::Original);
                    click_dialog(
                        &mut viewer,
                        &ctx,
                        Viewer::export_options,
                        "Allow enlargement",
                    );
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "150%");
                    assert!(has(&frame(&mut viewer), "180 × 360 px"));
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "By Dimensions");
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "640 px");
                    type_resize_value(&mut viewer, &ctx, "320 px", "60");
                    assert!(has(&frame(&mut viewer), "60 × 120 px"));
                    type_resize_value(&mut viewer, &ctx, "120 px", "150");
                    // A 62.5% edit must survive a visit to the integer slider.
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "By Percentage");
                    click_dialog(
                        &mut viewer,
                        &ctx,
                        Viewer::export_options,
                        "Allow enlargement",
                    );
                    assert!(has(&frame(&mut viewer), "75 × 150 px"));
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "By Dimensions");
                    click_dialog(
                        &mut viewer,
                        &ctx,
                        Viewer::export_options,
                        "Allow enlargement",
                    );
                } else {
                    assert_eq!(previews.len(), 2);
                    assert!(previews[0].right() < previews[1].left());
                    assert!((previews[0].height() * 0.5 - previews[1].height()).abs() <= 1.);
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "Custom");
                    assert!(matches!(
                        viewer.export.as_ref().unwrap().size,
                        Size::Fit {
                            width: 120,
                            height: 240
                        }
                    ));
                    viewer.export.as_mut().unwrap().size = Size::Fit {
                        width: 100,
                        height: 150,
                    };
                }
                let out = frame(&mut viewer);
                assert!(has(&out, "75 × 150 px"));
                let dialog = ctx
                    .read_response(egui::Id::new("seyir-export-options"))
                    .unwrap()
                    .rect;
                assert!(screen.contains_rect(dialog), "{dialog:?}");
                if resize {
                    type_resize_value(&mut viewer, &ctx, "75 px", "16000");
                } else {
                    viewer.export.as_mut().unwrap().size = Size::Fit {
                        width: 32_768,
                        height: 32_768,
                    };
                }
                let invalid = frame(&mut viewer);
                assert!(has(
                    &invalid,
                    "The output is too large. Choose a smaller size."
                ));
                click_dialog(&mut viewer, &ctx, Viewer::export_options, "Cancel");
                if matches!(kind, ExportKind::Resize) {
                    assert!(viewer.confirming_preview());
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "Apply");
                    assert!(viewer.confirming_preview() && !viewer.editing_image);
                    click_dialog(&mut viewer, &ctx, Viewer::export_options, "Discard");
                }
                assert!(viewer.export.is_none());
            }
        }
    }

    #[test]
    fn resize_file_target_tracks_units_rejects_stale_results_and_undoes() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        let mut rng = fastrand::Rng::with_seed(31);
        let pixels = image::RgbaImage::from_fn(160, 100, |_, _| {
            image::Rgba([rng.u8(..), rng.u8(..), rng.u8(..), 192])
        });
        pixels.save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        v.open_file(path.clone());
        settle(&mut v, &ctx);
        v.open_export(ExportKind::Resize);
        let click = |v: &mut Viewer, label| click_dialog(v, &ctx, Viewer::export_options, label);
        let wait_for_result = |v: &mut Viewer| {
            let start = Instant::now();
            loop {
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(680., 420.),
                        )),
                        ..Default::default()
                    },
                    |ctx| v.export_options(ctx),
                );
                if !frame.shapes.iter().any(|s| {
                    matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == "Estimating…")
                }) {
                    return frame;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        click(&mut v, "50%");
        click(&mut v, "By File Size");
        let fit = wait_for_result(&mut v);
        assert!(fit.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text().starts_with("Already fits"))));
        click(&mut v, "Apply Resize");
        assert!(v.export.is_some() && !v.editing_image);
        assert!(!fit.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if matches!(t.galley.text(), "Allow enlargement" | "500 KB" | "1 MB"))));
        click(&mut v, "20 KB");
        type_resize_value(&mut v, &ctx, "20", "9999");
        let capped = wait_for_result(&mut v);
        assert!(capped.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text().starts_with("Already fits"))));
        click(&mut v, "20 KB");
        type_resize_value(&mut v, &ctx, "20", "10");
        wait_for_result(&mut v);
        assert_ne!(v.export.as_ref().unwrap().size, Size::Original);
        click(&mut v, "MB");
        type_resize_value(&mut v, &ctx, "0.01", "0,005");
        assert_eq!(v.export.as_ref().unwrap().size, Size::Original);
        click(&mut v, "Apply Resize");
        assert!(v.export.is_some() && !v.editing_image);
        click(&mut v, "By Percentage");
        assert_eq!(v.export.as_ref().unwrap().size, Size::Percent(50));
        click(&mut v, "By File Size");
        wait_for_result(&mut v);
        click(&mut v, "Apply Resize");
        assert!(v.export.is_none() && v.editing_image);
        settle(&mut v, &ctx);
        let result = &v.picture.as_ref().unwrap().0.pixels;
        let bytes = output::encoded_len(result, output::Format::Png).unwrap();
        assert!(bytes <= 5000 && bytes > 2500, "{bytes}");
        assert_eq!(std::fs::read(&path).unwrap(), original);
        v.step_edit_history(false);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, pixels);
        assert!(!v.edit_history.can_undo());
    }

    #[test]
    fn quit_during_resize_waits_for_preview_and_preserves_prior_edits() {
        use super::super::Destination;
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quit.png");
        image::RgbaImage::new(60, 40).save(&path).unwrap();
        v.open_file(path.clone());
        settle(&mut v, &ctx);
        v.canvas.angle = 90.;
        let quit = |v: &mut Viewer| {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
            let out = ctx.run(input, |ctx| {
                v.check_close(ctx);
                v.export_options(ctx);
            });
            assert!(
                out.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .contains(&egui::ViewportCommand::CancelClose)
            );
            assert!(v.confirming_preview() && !v.closing && v.pending_leave.is_none());
        };
        v.open_export(ExportKind::Resize);
        click_dialog(&mut v, &ctx, Viewer::export_options, "50%");
        quit(&mut v);
        click_dialog(&mut v, &ctx, Viewer::export_options, "Keep editing");
        assert!(v.preview_exit.is_none());
        assert_eq!(v.export.as_ref().unwrap().size, Size::Percent(50));
        quit(&mut v);
        click_dialog(&mut v, &ctx, Viewer::export_options, "Discard");
        assert!(matches!(v.pending_leave, Some(Destination::Close)));
        assert_eq!(v.canvas.angle, 90.);
        assert!(!v.has_pixel_edits() && !v.closing);
        v.cancel_leaving();

        v.open_export(ExportKind::Resize);
        click_dialog(&mut v, &ctx, Viewer::export_options, "50%");
        quit(&mut v);
        click_dialog(&mut v, &ctx, Viewer::export_options, "Apply");
        assert!(v.export.is_none() && v.editing_image);
        assert!(v.pending_leave.is_none());
        settle(&mut v, &ctx);
        assert!(matches!(v.pending_leave, Some(Destination::Close)));
        assert!(v.has_pixel_edits() && !v.closing);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (20, 30));
        assert_eq!(image::image_dimensions(path).unwrap(), (60, 40));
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
            if !apply {
                assert!(viewer.confirming_preview());
                click_dialog(&mut viewer, &ctx, Viewer::export_options, "Keep editing");
                assert!(!viewer.confirming_preview());
                assert_eq!(viewer.export.as_ref().unwrap().size, Size::Percent(50));
                click_dialog(&mut viewer, &ctx, Viewer::export_options, "Cancel");
                click_dialog(&mut viewer, &ctx, Viewer::export_options, "Discard");
            }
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
    fn copy_shortcut_in_area_sends_only_selected_pixels_to_the_clipboard_worker() {
        use image::{Rgba, RgbaImage};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_fn(100, 50, |x, y| Rgba([x as u8, y as u8, 16, 255])),
            format: "PNG".into(),
        });
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "base", &source.pixels),
        ));
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Select);
        // Hold the reply outside the real event queue. This exercises pending
        // frames even on a fast machine and never writes to the system clipboard.
        let (tx, rx) = std::sync::mpsc::channel();
        v.sender = tx;
        ctx.enable_accesskit();
        let texture = v.picture.as_ref().unwrap().1.id();
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 760.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| v.show_crop(ctx),
            )
        };
        let layout = |out: &egui::FullOutput| {
            let photo = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id == texture => Some(m.calc_bounds()),
                    _ => None,
                })
                .expect("visible photo");
            let toolbar =
                crate::crop::command_position(out, "Adjust").expect("visible floating toolbar");
            assert_ne!(out.platform_output.cursor_icon, egui::CursorIcon::Wait);
            assert!(!out.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Opening image…")
            ));
            (photo, toolbar)
        };
        frame(&mut v, vec![]);
        frame(&mut v, vec![]);
        let before = layout(&frame(&mut v, vec![]));
        for event in [
            egui::Event::Copy,
            egui::Event::Key {
                key: egui::Key::C,
                physical_key: None,
                modifiers: egui::Modifiers::COMMAND,
                pressed: true,
                repeat: false,
            },
        ] {
            if matches!(event, egui::Event::Key { .. }) {
                let pos = before.0.center();
                for pressed in [true, false] {
                    frame(
                        &mut v,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Secondary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                assert!(egui::Popup::is_id_open(
                    &ctx,
                    CropSelection::selection_menu_id()
                ));
                assert!(Viewer::area_clipboard_shortcut_allowed(&ctx));
            }
            assert_eq!(layout(&frame(&mut v, vec![event])), before);
            assert!(!egui::Popup::is_any_open(&ctx));
            assert!(v.copying);
            assert!(v.crop.as_ref().unwrap().import.is_none());
            assert!(v.area_history_available(&ctx));
            for _ in 0..3 {
                assert_eq!(layout(&frame(&mut v, vec![])), before);
            }
            let result = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            let Reply::SelectionPixels(Ok(pixels)) = result else {
                panic!("Expected selection copy")
            };
            assert_eq!(pixels.dimensions(), (40, 20));
            assert_eq!(pixels[(0, 0)], source.pixels[(30, 15)]);
            assert!(!v.crop.as_ref().unwrap().selection.can_step_area(false));
            v.copying = false;
        }
    }

    #[test]
    fn edit_area_paste_fits_inside_the_selection_and_leaves_the_open_photo_in_place() {
        use crate::chrome::EditAction;
        use image::{Rgba, RgbaImage};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_pixel(200, 100, Rgba([0, 0, 200, 255])),
            format: "PNG".into(),
        });
        v.file = Some("original.png".into());
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "base", &source.pixels),
        ));
        v.apply_image_edit(&ctx, EditAction::EditArea);
        assert!(v.can_paste_into_area() && !v.can_paste());
        let pending = |v: &Viewer| v.crop.as_ref().unwrap().selection.pending_crop([200, 100]);
        let before = pending(&v);
        v.paste_into_area(&ctx, Err("No image on the clipboard".into()));
        assert_eq!(pending(&v), before);
        v.paste_into_area(
            &ctx,
            Ok(RgbaImage::from_pixel(20, 20, Rgba([200, 0, 0, 128]))),
        );
        assert_eq!(
            pending(&v).1,
            Some(CropAction::Apply {
                x: 80,
                y: 30,
                width: 40,
                height: 40
            })
        );
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        assert!(!v.region_editor_open());
        settle(&mut v, &ctx);
        assert!(v.can_paste() && !v.can_paste_into_area());
        assert_eq!(
            v.file.as_deref(),
            Some(std::path::Path::new("original.png"))
        );
        let result = &v.picture.as_ref().unwrap().0.pixels;
        assert_eq!(result[(79, 50)], source.pixels[(79, 50)]);
        assert!((99..=101).contains(&result[(100, 50)][0]));
        assert!((98..=101).contains(&result[(100, 50)][2]));
        assert_eq!(result[(100, 50)][3], 255);
        v.step_edit_history(false);
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
        assert!(!v.edit_history.can_undo());
    }

    #[test]
    fn reediting_translucent_art_uses_original_pixels_and_undo_recovers_previous_result() {
        use image::{Rgba, RgbaImage};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_pixel(100, 100, Rgba([0, 0, 255, 255])),
            format: "PNG".into(),
        });
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "origin", &source.pixels),
        ));
        v.apply_image_edit(&ctx, crate::chrome::EditAction::EditArea);
        v.paste_into_area(
            &ctx,
            Ok(RgbaImage::from_pixel(20, 20, Rgba([255, 0, 0, 128]))),
        );
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        settle(&mut v, &ctx);
        assert!(v.can_reedit());
        let first = v.picture.as_ref().unwrap().0.clone();
        v.reedit(&ctx);
        assert!(Arc::ptr_eq(&source, &v.crop.as_ref().unwrap().preview));
        assert_eq!(
            v.crop
                .as_ref()
                .unwrap()
                .selection
                .apply_areas(source.pixels.clone()),
            first.pixels
        );
        v.paste_into_area(
            &ctx,
            Ok(RgbaImage::from_pixel(20, 20, Rgba([0, 255, 0, 128]))),
        );
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        settle(&mut v, &ctx);
        assert_eq!(
            v.picture.as_ref().unwrap().0.pixels[(50, 50)],
            Rgba([0, 128, 127, 255])
        );
        v.step_edit_history(false);
        assert!(Arc::ptr_eq(&first, &v.picture.as_ref().unwrap().0));
        assert!(v.can_reedit());
        let (_, session) = v.edit_history.editable.as_ref().unwrap();
        assert_eq!(
            session.selection.apply_areas(source.pixels.clone()),
            first.pixels,
            "Undo must restore the matching area composition"
        );
        v.step_edit_history(true);
        assert!(v.can_reedit());
        v.flip_image(&ctx, true);
        settle(&mut v, &ctx);
        assert!(!v.can_reedit());
        v.open_history(&ctx);
        click_dialog(&mut v, &ctx, Viewer::show_history, "Original");
        assert!(!v.can_reedit() && !v.has_pixel_edits());
        v.traverse_edit_history(true, 2);
        assert!(v.can_reedit());
        assert_eq!(
            v.picture.as_ref().unwrap().0.pixels[(50, 50)],
            Rgba([0, 128, 127, 255])
        );
        v.clear_image_edits();
        assert!(!v.can_reedit());
    }

    fn choose_area_adjustment(v: &mut Viewer, ctx: &egui::Context, label: &str) {
        click_dialog(v, ctx, Viewer::show_crop, "Adjust");
        if label == "Shadows & Highlights" {
            click_dialog(v, ctx, Viewer::show_crop, "Light & Color ▾");
        }
        click_dialog(v, ctx, Viewer::show_crop, label);
    }

    #[test]
    fn edit_area_mixed_batch_with_two_pastes_is_one_history_step() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let original = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(100, 100, |x, y| {
                image::Rgba([0, (x % 2 * 255) as u8, (y % 2 * 255) as u8, 255])
            }),
            format: "PNG".into(),
        });
        v.original = Some(original.clone());
        v.picture = Some((
            original.clone(),
            super::super::load_texture(&ctx, "base", &original.pixels),
        ));
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Select);
        choose_area_adjustment(&mut v, &ctx, "Blur");
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Add Area");
        choose_area_adjustment(&mut v, &ctx, "Pixelate");
        for value in [100, 200] {
            click_dialog(&mut v, &ctx, Viewer::show_crop, "Add Area");
            v.paste_into_area(
                &ctx,
                Ok(image::RgbaImage::from_pixel(
                    3,
                    3,
                    image::Rgba([value, 0, 0, 255]),
                )),
            );
        }
        let selection = |v: &Viewer, redo| v.crop.as_ref().unwrap().selection.can_step_area(redo);
        // Two effects, three Add Area commands and two pastes.
        for _ in 0..7 {
            assert!(selection(&v, false));
            key(&mut v, &ctx, egui::Modifiers::CTRL, egui::Key::Z);
        }
        assert!(!selection(&v, false));
        assert!(
            !v.crop
                .as_ref()
                .unwrap()
                .selection
                .pending_crop([100, 100])
                .0
        );
        for i in 0..7 {
            assert!(selection(&v, true));
            if i % 2 == 0 {
                key(&mut v, &ctx, egui::Modifiers::CTRL, egui::Key::Y);
            } else {
                key(
                    &mut v,
                    &ctx,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                );
            }
        }
        assert!(!selection(&v, true));
        assert!(!v.edit_history.can_undo());
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        settle(&mut v, &ctx);
        let out = &v.picture.as_ref().unwrap().0.pixels;
        assert_eq!(out[(0, 0)], original.pixels[(0, 0)]);
        assert_ne!(out[(32, 32)], original.pixels[(32, 32)]);
        assert_eq!(out[(44, 44)][0], 100);
        assert_eq!(out[(65, 65)][0], 200);
        v.step_edit_history(false);
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &original));
        assert!(!v.edit_history.can_undo());
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels[(65, 65)][0], 200);
    }

    #[test]
    fn edit_area_keeps_preview_steady_until_apply_and_restores_zoom_and_pan() {
        use egui::{Event, Pos2, Rect, vec2};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(400, 340, |x, y| {
                image::Rgba([(x % 2 * 255) as u8, (y % 2 * 255) as u8, 100, 255])
            }),
            format: "PNG".into(),
        });
        let texture = super::super::load_texture(&ctx, "original", &source.pixels);
        let id = texture.id();
        v.original = Some(source.clone());
        v.picture = Some((source, texture));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    if v.region_editor_open() || v.applying_areas() {
                        v.show_crop(ctx);
                    } else {
                        let (photo, texture) = v.picture.as_ref().unwrap();
                        egui::CentralPanel::default().show(ctx, |ui| {
                            v.canvas.paint(
                                ui,
                                texture.id(),
                                [photo.pixels.width(), photo.pixels.height()],
                                None,
                                true,
                                None,
                            );
                        });
                    }
                },
            )
        };
        let photo_rect = |out: &egui::FullOutput, texture| {
            out.shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Mesh(m) = &s.shape
                        && m.texture_id == texture
                    {
                        assert!(
                            m.vertices.iter().all(|v| v.color.a() == 255),
                            "the photo faded"
                        );
                        Some(m.calc_bounds())
                    } else {
                        None
                    }
                })
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap()
        };
        v.canvas.set_zoom(3.);
        v.canvas.rotate_by(90.);
        frame(&mut v, vec![]);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let start = screen.center();
        let end = start + vec2(66., -39.);
        frame(
            &mut v,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut v, vec![Event::PointerMoved(end)]);
        frame(&mut v, vec![button(end, false)]);
        let before = photo_rect(&frame(&mut v, vec![]), id);
        assert!(before.center().distance(start) > 30.);
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Select);
        frame(&mut v, vec![]);
        let selected = photo_rect(&frame(&mut v, vec![]), id);
        for label in ["Blur", "Shadows & Highlights", "Pixelate"] {
            choose_area_adjustment(&mut v, &ctx, label);
            assert_eq!(photo_rect(&frame(&mut v, vec![]), id), selected, "{label}");
        }
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        // Withhold the worker reply, even if processing has already finished.
        assert!(v.applying_areas() && v.image_dialog_open() && !v.can_paste_into_area());
        let pending = frame(&mut v, vec![]);
        assert_eq!(photo_rect(&pending, id), selected);
        assert!(pending.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.texture_id != id && m.texture_id != egui::TextureId::default() && m.calc_bounds().center().distance(selected.center()) < 1.)), "missing live effect");
        settle(&mut v, &ctx);
        assert!(!v.applying_areas());
        assert_eq!(v.canvas.angle, 0.);
        assert_eq!(v.canvas.zoom, Some(3.));
        for redo in [None, Some(false), Some(true)] {
            if let Some(redo) = redo {
                v.step_edit_history(redo);
            }
            let texture = v.picture.as_ref().unwrap().1.id();
            assert_eq!(photo_rect(&frame(&mut v, vec![]), texture), before);
        }
    }

    #[test]
    fn reedit_replaces_copied_adjustments_and_can_remove_the_last_look() {
        use super::super::light_color::Adjustments;
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_pixel(96, 65, image::Rgba([173, 100, 49, 255])),
            format: "PNG".into(),
        });
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        v.canvas.rotate_by(90.);
        let click = |v: &mut Viewer, label| {
            click_at_size(v, &ctx, Viewer::show_crop, label, egui::vec2(1340., 920.));
        };
        let original = canvas::oriented_pixels(&source.pixels, 90.).unwrap();
        v.start_adjust(&ctx, true);
        for (label, values) in [
            Adjustments::presets()[2],
            Adjustments::presets()[4],
            ("Reset", Adjustments::default()),
        ] {
            click(&mut v, label);
            click(&mut v, "Apply all changes");
            settle(&mut v, &ctx);
            assert!(!v.region_editor_open());
            let expected = values.render(&original);
            assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
            v.copy_edits();
            assert_eq!(replay(&source.pixels, &v.copied_edits).unwrap(), expected);
            if label != "Reset" {
                v.reedit(&ctx);
                assert_eq!(
                    v.crop.as_ref().unwrap().selection.pending_crop([96, 65]),
                    (false, None)
                );
            }
        }
        v.step_edit_history(false);
        v.copy_edits();
        assert_eq!(
            replay(&source.pixels, &v.copied_edits).unwrap(),
            Adjustments::presets()[4].1.render(&original)
        );
    }

    fn panel_viewer(ctx: &egui::Context) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.show_paste(
            ctx,
            Arc::new(Decoded {
                pixels: image::RgbaImage::from_pixel(120, 80, image::Rgba([160, 80, 32, 255])),
                format: "PNG".into(),
            }),
        );
        v
    }

    #[test]
    fn viewer_inventory_follows_apply_and_reopens_each_target_without_changing_the_photo() {
        for floating in [false, true] {
            let ctx = egui::Context::default();
            let mut v = panel_viewer(&ctx);
            let source = v.picture.as_ref().unwrap().0.clone();
            let click = |v: &mut Viewer, label| {
                let show = if v.region_editor_open() {
                    Viewer::show_crop
                } else {
                    Viewer::workspace
                };
                click_at_size(v, &ctx, show, label, egui::vec2(1340., 920.));
            };
            assert!(!v.adjustments_visible(&ctx));
            v.start_adjust(&ctx, true);
            assert!(!v.can_toggle_adjustments());
            click(&mut v, "Warm");
            if floating {
                click(&mut v, "Float panel");
            }
            for label in [
                "Adjust",
                "Selected Area",
                "Light & Color",
                "Mono",
                "Apply all changes",
            ] {
                click(&mut v, label);
            }
            settle(&mut v, &ctx);
            assert!(v.can_save_project() && v.adjustments_visible(&ctx));
            let applied = v.picture.as_ref().unwrap().0.clone();
            assert!(!Arc::ptr_eq(&applied, &source));
            let dock_toggle = if floating {
                "Pin panel to the right"
            } else {
                "Float panel"
            };
            for (row, full) in [("1. Light & Color", true), ("2. Light & Color", false)] {
                click(&mut v, row);
                let session = v.crop.as_ref().expect("row should open the editor");
                assert!(Arc::ptr_eq(&session.preview, &source));
                assert_eq!(session.selection.full_image(), full);
                assert_eq!(session.selection.pending_crop([120, 80]), (false, None));
                assert!(!session.selection.can_step_area(false));
                click(&mut v, "Cancel");
                assert!(!v.region_editor_open() && v.adjustments_visible(&ctx));
                assert!(Arc::ptr_eq(&applied, &v.picture.as_ref().unwrap().0));
                assert_eq!(v.edit_history.undo.len(), 1);
            }
            click(&mut v, "Hide adjustments");
            assert!(!v.adjustments_visible(&ctx) && v.can_save_project());
            v.toggle_adjustments(&ctx);
            click(&mut v, dock_toggle);
            click(&mut v, "1. Light & Color");
            click(&mut v, "Cool");
            click(&mut v, "Apply all changes");
            settle(&mut v, &ctx);
            assert!(v.adjustments_visible(&ctx) && v.can_save_project());
            assert!(!Arc::ptr_eq(&applied, &v.picture.as_ref().unwrap().0));
            click(&mut v, "Undo");
            assert!(Arc::ptr_eq(&applied, &v.picture.as_ref().unwrap().0));
            click(&mut v, "Redo");
            assert!(v.can_reedit() && !v.region_editor_open());
        }
    }

    #[test]
    fn viewer_inventory_hides_on_empty_and_respects_close_through_apply_and_history() {
        let ctx = egui::Context::default();
        let mut v = panel_viewer(&ctx);
        let size = egui::vec2(1240., 830.);
        let edit = |v: &mut Viewer, label| click_at_size(v, &ctx, Viewer::show_crop, label, size);
        v.start_adjust(&ctx, true);
        for label in ["Warm", "Hide adjustments", "Apply all changes"] {
            edit(&mut v, label);
        }
        settle(&mut v, &ctx);
        assert!(v.can_toggle_adjustments() && !v.adjustments_visible(&ctx));
        v.step_edit_history(false);
        assert!(!v.can_toggle_adjustments());
        v.step_edit_history(true);
        assert!(v.can_toggle_adjustments() && !v.adjustments_visible(&ctx));
        v.toggle_adjustments(&ctx);
        click_at_size(
            &mut v,
            &ctx,
            Viewer::workspace,
            "Delete · 1. Light & Color",
            size,
        );
        assert!(v.region_editor_open() && !v.adjustments_visible(&ctx));
        assert!(!v.can_toggle_adjustments());
        assert!(v.crop.as_ref().unwrap().selection.can_step_area(false));
        edit(&mut v, "Undo");
        assert!(v.adjustments_visible(&ctx));
        edit(&mut v, "Redo");
        edit(&mut v, "Apply");
        settle(&mut v, &ctx);
        assert!(!v.adjustments_visible(&ctx) && !v.can_toggle_adjustments());
        v.step_edit_history(false);
        assert!(v.adjustments_visible(&ctx));
        v.canvas.rotate_by(90.);
        assert!(!v.adjustments_visible(&ctx));
        v.canvas.rotate_by(-90.);
        assert!(v.adjustments_visible(&ctx));
        // Compact viewer still exposes a usable floating panel after Apply.
        click_at_size(
            &mut v,
            &ctx,
            Viewer::workspace,
            "1. Light & Color",
            egui::vec2(620., 440.),
        );
        assert!(v.region_editor_open() && v.crop.as_ref().unwrap().selection.full_image());
        assert!(v.adjustments_visible(&ctx));
        edit(&mut v, "Cancel");
        v.show_paste(&ctx, v.original.clone().unwrap());
        assert!(!v.can_toggle_adjustments() && !v.adjustments_visible(&ctx));
    }

    #[test]
    fn restored_black_white_deletion_survives_apply_reedit_and_local_save() {
        use super::super::{
            Destination,
            light_color::Adjustments,
            local_edits,
            region_effect::{Mode, RegionEffect},
            view_tools::Tool,
        };
        use crate::crop::editable;
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Photo.png");
        let original = image::RgbaImage::from_pixel(120, 80, image::Rgba([180, 65, 32, 255]));
        original.save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let ctx = egui::Context::default();
        let open = || {
            let mut v = Viewer::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Default::default(),
            );
            v.local.root = Some(root.path().to_owned());
            v.open_input(&ctx, vec![path.clone()]);
            settle(&mut v, &ctx);
            v
        };
        let mut v = open();
        let source = v.original.as_ref().unwrap();
        let file = local_edits::location(root.path(), &path, source);
        let legacy = file.with_extension("areas");
        // A fully desaturated Light & Color step followed by Black & White.
        // The output alone cannot distinguish them. Check the visible rows too.
        let values = Adjustments::local([0, -5, 8, 0, -100]);
        assert!(values.inventory_note().starts_with("Saturation -100"));
        let mut effect = RegionEffect::new(&ctx, &original, 0., Mode::Color).unwrap();
        effect.set_color(&ctx, values);
        effect.add_step(&ctx, Mode::Mono);
        effect.select_step(&ctx, 0);
        let mut selection = CropSelection::new(0.);
        selection.set_effect(effect);
        selection.start_full(true);
        editable::write(fs::File::create(&legacy).unwrap(), &original, &selection).unwrap();
        let receive = |v: &mut Viewer, done: fn(&Viewer) -> bool| {
            let start = Instant::now();
            while !done(v) {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(10), "{}", v.status);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        v.discover_local();
        receive(&mut v, |v| v.local.editable.is_some());
        let size = egui::vec2(1340., 920.);
        let click = |v: &mut Viewer, label| click_at_size(v, &ctx, Viewer::show_crop, label, size);
        let check = |v: &mut Viewer, mono: bool| {
            ctx.enable_accesskit();
            let frame = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let draw = |ctx: &egui::Context, v: &mut Viewer| {
                if v.region_editor_open() {
                    v.show_crop(ctx);
                } else {
                    v.workspace(ctx);
                }
            };
            let _ = ctx.run(frame(), |ctx| draw(ctx, v));
            let out = ctx.run(frame(), |ctx| draw(ctx, v));
            assert!(crate::crop::command_position(&out, "1. Light & Color").is_some());
            assert_eq!(
                crate::crop::command_position(&out, "2. Black & White").is_some(),
                mono,
                "unexpected Black & White row"
            );
        };
        assert_eq!(Tool::RestoreEditable.label(&v), "Restore Editable Version");
        Tool::RestoreEditable.run(&mut v, &ctx);
        receive(&mut v, Viewer::region_editor_open);
        check(&mut v, true);
        click(&mut v, "2. Black & White");
        click(&mut v, "Delete · 2. Black & White");
        check(&mut v, false);
        click(&mut v, "1. Light & Color");
        check(&mut v, false);
        click(&mut v, "Apply all changes");
        settle(&mut v, &ctx);
        check(&mut v, false);
        assert_eq!(
            v.picture.as_ref().unwrap().0.pixels,
            values.render(&original)
        );
        click_at_size(&mut v, &ctx, Viewer::workspace, "1. Light & Color", size);
        assert!(v.region_editor_open());
        check(&mut v, false);
        click(&mut v, "Cancel");
        v.step_edit_history(false);
        check(&mut v, true);
        v.step_edit_history(true);
        check(&mut v, false);
        // Go back through the same command on Image Properties.
        assert_eq!(Tool::RestoreEditable.label(&v), "Re-edit Adjustments…");
        Tool::RestoreEditable.run(&mut v, &ctx);
        receive(&mut v, Viewer::region_editor_open);
        check(&mut v, false);
        click(&mut v, "Cancel");
        assert!(Tool::SaveEditable.enabled(&v));
        assert!(v.guard_edits(Destination::Close));
        click_at_size(
            &mut v,
            &ctx,
            Viewer::unsaved_prompt,
            "Save Editable Version",
            size,
        );
        settle(&mut v, &ctx);
        assert!(v.closing && !v.error, "{}", v.status);
        drop(v);
        let (_, restored) = editable::open_project(&file.with_extension("seyir"), &ctx).unwrap();
        assert_eq!(restored.global_color().unwrap().0, values);
        assert!(!legacy.exists());
        let mut v = open();
        receive(&mut v, |v| v.local.editable.is_some());
        Tool::RestoreEditable.run(&mut v, &ctx);
        receive(&mut v, Viewer::region_editor_open);
        check(&mut v, false);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn portable_project_reopens_the_live_workspace_and_retains_both_scopes_after_resaving() {
        use super::super::{PickKind, Picker, light_color::Adjustments};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Family.seyir");
        let source = temp.path().join("Family.png");
        let pixels = image::RgbaImage::from_pixel(120, 80, image::Rgba([160, 80, 32, 255]));
        pixels.save(&source).unwrap();
        let new_viewer = |ctx: &egui::Context| {
            Viewer::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Default::default(),
            )
        };
        // A successful open intentionally leaves editing_image set until Apply or Cancel.
        let wait = |v: &mut Viewer, ctx: &egui::Context| {
            let start = Instant::now();
            while v.saving_image || (v.editing_image && !v.region_editor_open()) {
                v.receive(ctx);
                assert!(start.elapsed() < Duration::from_secs(5), "{}", v.status);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let pick = |v: &mut Viewer, ctx: &egui::Context, kind, target: &std::path::Path| {
            let target = target.to_owned();
            v.picker = Some(Picker {
                kind,
                file: Box::pin(async move { Some(vec![target]) }),
            });
            v.poll_picker(ctx);
            wait(v, ctx);
            assert!(!v.error, "{}", v.status);
        };
        let click = |v: &mut Viewer, ctx: &egui::Context, label| {
            click_at_size(v, ctx, Viewer::show_crop, label, egui::vec2(1340., 920.));
        };
        let expected = {
            let ctx = egui::Context::default();
            let mut v = new_viewer(&ctx);
            v.open_input(&ctx, vec![source.clone()]);
            settle(&mut v, &ctx);
            assert!(!v.can_save_project());
            v.start_adjust(&ctx, true);
            click(&mut v, &ctx, "Warm");
            click(&mut v, &ctx, "Apply all changes");
            settle(&mut v, &ctx);
            // Even before the first project save a second Apply must not
            // use the first result as its source.
            v.start_adjust(&ctx, false);
            for label in [
                "Adjust",
                "Selected Area",
                "Light & Color",
                "Mono",
                "Apply all changes",
            ] {
                click(&mut v, &ctx, label);
            }
            settle(&mut v, &ctx);
            assert!(v.can_save_project() && v.image_changed());
            pick(&mut v, &ctx, PickKind::EditSave, &path);
            assert!(v.project_current() && !v.image_changed());
            assert_eq!(image::open(&source).unwrap().to_rgba8(), pixels);
            v.picture.unwrap().0.pixels.clone()
        };
        std::fs::remove_file(source).unwrap();
        let moved = temp.path().join("Portable.seyir");
        std::fs::rename(path, &moved).unwrap();
        let ctx = egui::Context::default();
        let mut v = new_viewer(&ctx);
        pick(&mut v, &ctx, PickKind::EditOpen, &moved);
        assert!(v.region_editor_open() && v.collage.is_none());
        assert!(!v.image_changed() && v.project_current());
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
        let crop = v.crop.as_ref().unwrap();
        assert!(!crop.selection.full_image());
        assert_eq!(crop.preview.pixels, pixels);
        assert_eq!(
            crop.selection.global_color().unwrap().0,
            Adjustments::presets()[2].1
        );
        assert_eq!(crop.selection.pending_crop([120, 80]), (false, None));
        click(&mut v, &ctx, "1. Light & Color");
        assert!(v.crop.as_ref().unwrap().selection.full_image());
        click(&mut v, &ctx, "2. Light & Color");
        let selected = &v.crop.as_ref().unwrap().selection;
        assert!(!selected.full_image());
        assert_eq!(selected.pending_crop([120, 80]), (false, None));
        // Reset also changes the outline. Saved selections start locked.
        click(&mut v, &ctx, "Unlock Area");
        click(&mut v, &ctx, "Hide adjustments");
        click(&mut v, &ctx, "Reset");
        click(&mut v, &ctx, "Apply all changes");
        settle(&mut v, &ctx);
        let warm = Adjustments::presets()[2].1.render(&pixels);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, warm);
        assert!(v.image_changed());
        v.start_adjust(&ctx, true);
        assert_eq!(v.crop.as_ref().unwrap().preview.pixels, pixels);
        click(&mut v, &ctx, "Cool");
        click(&mut v, &ctx, "Apply all changes");
        settle(&mut v, &ctx);
        pick(&mut v, &ctx, PickKind::EditSave, &moved);
        let updated = v.picture.as_ref().unwrap().0.pixels.clone();
        assert_ne!(updated, warm);
        drop(v);
        let mut reopened = new_viewer(&ctx);
        reopened.open_input(&ctx, vec![moved]);
        wait(&mut reopened, &ctx);
        assert!(reopened.region_editor_open() && reopened.project_current());
        assert_eq!(reopened.picture.as_ref().unwrap().0.pixels, updated);
        assert_eq!(reopened.crop.as_ref().unwrap().preview.pixels, pixels);
    }

    #[test]
    fn project_open_is_guarded_and_a_failed_load_preserves_the_current_photo() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("damaged.seyir");
        std::fs::write(&bad, b"SEYAREA1invalid").unwrap();
        v.accept_paste(&ctx, image::RgbaImage::new(20, 10));
        let photo = v.picture.as_ref().unwrap().0.clone();
        v.open_input(&ctx, vec![bad]);
        assert!(v.pending_leave.is_some() && !v.editing_image);
        v.continue_leaving(&ctx);
        settle(&mut v, &ctx);
        assert!(v.error && !v.region_editor_open());
        assert!(Arc::ptr_eq(&photo, &v.picture.unwrap().0));
    }

    #[test]
    fn adjust_image_switches_targets_and_applies_both_looks_in_one_step() {
        use super::super::light_color::Adjustments;
        for dark in [false, true] {
            let ctx = egui::Context::default();
            let mut v = Viewer::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Default::default(),
            );
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let source = Arc::new(Decoded {
                pixels: image::RgbaImage::from_pixel(120, 80, image::Rgba([160, 80, 32, 255])),
                format: "PNG".into(),
            });
            v.original = Some(source.clone());
            v.picture = Some((
                source.clone(),
                super::super::load_texture(&ctx, "source", &source.pixels),
            ));
            let click = |v: &mut Viewer, label| {
                click_at_size(v, &ctx, Viewer::show_crop, label, egui::vec2(1340., 920.));
            };
            let full = |v: &Viewer| v.crop.as_ref().unwrap().selection.full_image();
            v.apply_image_edit(&ctx, crate::chrome::EditAction::EditArea);
            assert!(full(&v));
            click(&mut v, "Light & Color");
            click(&mut v, "Warm");
            let warm = Adjustments::presets()[2].1;
            let mono = Adjustments::presets()[4].1;
            assert_eq!(v.color_session().unwrap().adjustments(), warm);
            click(&mut v, "Adjust");
            click(&mut v, "Selected Area");
            assert!(!full(&v));
            click(&mut v, "Light & Color");
            click(&mut v, "Mono");
            assert_eq!(v.color_session().unwrap().adjustments(), mono);
            click(&mut v, "Adjust");
            click(&mut v, "Full Image");
            assert!(full(&v));
            click(&mut v, "Light & Color");
            let _ = ctx.run(Default::default(), |ctx| v.show_crop(ctx));
            assert_eq!(v.color_session().unwrap().adjustments(), warm);
            click(&mut v, "Adjust");
            click(&mut v, "Selected Area");
            assert!(!full(&v));
            click(&mut v, "Light & Color");
            let _ = ctx.run(Default::default(), |ctx| v.show_crop(ctx));
            assert_eq!(v.color_session().unwrap().adjustments(), mono);
            assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
            click(&mut v, if dark { "Apply" } else { "Apply all changes" });
            settle(&mut v, &ctx);
            let global = warm.render(&source.pixels);
            let mixed = mono.render(&global);
            let result = v.picture.as_ref().unwrap().0.clone();
            assert_eq!(result.pixels[(0, 0)], global[(0, 0)]);
            assert_eq!(result.pixels[(60, 40)], mixed[(60, 40)]);
            assert_ne!(result.pixels[(0, 0)], result.pixels[(60, 40)]);
            v.step_edit_history(false);
            assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
            assert!(!v.edit_history.can_undo());
            v.step_edit_history(true);
            assert_eq!(v.picture.as_ref().unwrap().0.pixels, result.pixels);
        }
    }

    #[test]
    fn edit_area_switches_effects_without_applying_until_confirmed_and_undoes_once() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(120, 80, |x, y| {
                image::Rgba([(x * 2) as u8, (y * 3) as u8, (x % 2 * 255) as u8, 170])
            }),
            format: "PNG".into(),
        });
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        v.canvas.rotate_by(90.);
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Select);
        choose_area_adjustment(&mut v, &ctx, "Shadows & Highlights");
        let size = [120, 80];
        let pending = |v: &Viewer| v.crop.as_ref().unwrap().selection.pending_crop(size);
        assert_eq!(pending(&v), (false, None));
        choose_area_adjustment(&mut v, &ctx, "Blur");
        let before = pending(&v);
        assert!(before.0);
        choose_area_adjustment(&mut v, &ctx, "Pixelate");
        assert_eq!(pending(&v), before);
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Cancel");
        assert!(v.confirming_preview());
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Discard");
        assert!(!v.region_editor_open() && !v.edit_history.can_undo());
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Select);
        choose_area_adjustment(&mut v, &ctx, "Pixelate");
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply");
        assert!(!v.region_editor_open());
        settle(&mut v, &ctx);
        let original = canvas::oriented_pixels(&source.pixels, 90.).unwrap();
        let edited = &v.picture.as_ref().unwrap().0.pixels;
        assert_eq!(edited.dimensions(), (80, 120));
        assert_ne!(edited, &original);
        for (x, y, pixel) in edited.enumerate_pixels() {
            if !(24..56).contains(&x) || !(36..84).contains(&y) {
                assert_eq!(pixel, &original[(x, y)]);
            }
            assert_eq!(pixel[3], 170);
        }
        v.step_edit_history(false);
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
        assert_eq!(v.canvas.angle, 90.);
        assert!(!v.edit_history.can_undo());
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (80, 120));
    }

    #[test]
    fn ellipse_crop_apply_undo_redo_and_copy_edits_keep_rotated_mask() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image::RgbaImage::from_fn(120, 80, |x, y| {
                image::Rgba([x as u8, y as u8, 120, 255])
            }),
            format: "PNG".into(),
        });
        v.file = Some("crop.png".into());
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "crop source", &source.pixels),
        ));
        v.canvas.rotate_by(90.);
        v.start_crop(&ctx);
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Ellipse");
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Trim empty corners");
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply Crop");
        settle(&mut v, &ctx);
        let applied = v.picture.as_ref().unwrap().0.pixels.clone();
        assert_eq!(applied.dimensions(), (80, 120));
        assert_eq!(applied[(0, 0)].0, [0; 4]);
        assert_eq!(applied[(40, 60)][3], 255);
        v.copy_edits();
        assert_eq!(replay(&source.pixels, &v.copied_edits).unwrap(), applied);
        let other = image::RgbaImage::from_pixel(240, 160, image::Rgba([127, 99, 13, 198]));
        let result = replay(&other, &v.copied_edits).unwrap();
        assert_eq!(result.dimensions(), (160, 240));
        assert_eq!(result[(0, 0)].0, [0; 4]);
        assert_eq!(result[(80, 120)], other[(120, 80)]);
        v.step_edit_history(false);
        assert_eq!(v.canvas.angle, 90.);
        assert!(!v.edit_history.can_undo());
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &source));
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, applied);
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
            if !apply {
                assert!(viewer.confirming_preview());
                click_dialog(&mut viewer, &ctx, Viewer::show_crop, "Discard");
            }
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
        viewer.reload_saved_image(&ctx, file.clone());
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
        assert!(viewer.pending_leave.is_some());
        assert!(viewer.edit_history.can_undo());
        viewer.continue_leaving(&ctx);
        assert!(!viewer.edit_history.can_undo() && !viewer.edit_history.can_redo());
    }
}

#[test]
fn selective_blur_only_affects_selection_and_preserves_opacity() {
    let img = image::RgbaImage::from_fn(300, 40, |x, y| {
        image::Rgba([if x % 2 == 0 { 0 } else { 255 }, 0, 0, (100 + y) as u8])
    });
    let mut out = img.clone();
    let ctx = egui::Context::default();
    use super::region_effect::{Mode, RegionEffect};
    RegionEffect::new(&ctx, &img, 0., Mode::Blur)
        .unwrap()
        .apply(&mut out, 50, 2, 60, 30);
    for (x, y, p) in out.enumerate_pixels() {
        if (50..110).contains(&x) && (2..32).contains(&y) {
            assert!((80..180).contains(&p[0]));
            assert_eq!(p[3], img[(x, y)][3]);
        } else {
            assert_eq!(*p, img[(x, y)]);
        }
    }
}

#[test]
fn large_history_releases_old_textures_and_restores_the_pixels() {
    let ctx = egui::Context::default();
    let mut history = EditHistory {
        context: Some(ctx.clone()),
        ..Default::default()
    };
    let make = |c| {
        let image = Arc::new(Decoded {
            pixels: image::RgbaImage::from_pixel(2048, 1024, image::Rgba([c, 44, 33, 255])),
            format: "PNG".to_owned(),
        });
        let tex = super::load_texture(&ctx, "history", &image.pixels);
        (image, tex)
    };
    for n in 0..3 {
        history.record(EditStep::Pixels {
            label: "Flip",
            project: None,
            picture: StoredPicture::Live(make(n)),
            editable: None,
            recipe: Default::default(),
            canvas: Box::default(),
        });
    }
    assert!(matches!(
        &history.undo[0],
        EditStep::Pixels {
            picture: StoredPicture::Cold { .. },
            ..
        }
    ));
    let mut current = make(3);
    for expected in [2, 1, 0] {
        history
            .undo
            .pop_back()
            .unwrap()
            .swap(
                &mut current,
                &mut Canvas::default(),
                &mut history.recipe,
                &mut history.editable,
                &mut history.project,
                history.context.as_ref(),
            )
            .unwrap();
        assert_eq!(current.0.pixels[(17, 11)][0], expected);
    }
}
