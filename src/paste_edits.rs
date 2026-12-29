//! Select operations from a copied recipe without changing the clipboard.
//! Preview work is bounded, and only Apply touches the working image.
use super::{Operation, Recipe, Viewer, canvas, crop_rect, egui, output, replay};
use crate::viewer::{
    Decoded,
    panel_ui::{self, ActionButton, Glyph},
    remember, scaled,
};
use crate::{i18n::tr, theme, work::Latest};
use egui::{Align, Layout, Sense, TextureHandle, vec2};
use image::RgbaImage;
use std::sync::{Arc, mpsc};

const FILE: &str = "paste-edits.json";
const LIMIT: u32 = 560;
#[derive(Clone, Copy)]
enum Kind {
    Color,
    Filter,
    Crop,
    Orientation,
    Perspective,
    Resize,
}
const KINDS: [(Kind, &str); 6] = [
    (Kind::Color, "Light & Color"),
    (Kind::Filter, "Filters"),
    (Kind::Crop, "Crop Image"),
    (Kind::Orientation, "Rotation and flips"),
    (Kind::Perspective, "Perspective"),
    (Kind::Resize, "Resize Image"),
];
type Choices = [bool; KINDS.len()];

impl Operation {
    fn kind(&self) -> Kind {
        match self {
            Self::Color(_) => Kind::Color,
            Self::Filter { .. } => Kind::Filter,
            Self::Crop(..) => Kind::Crop,
            Self::Rotate(_) | Self::Flip(_) => Kind::Orientation,
            Self::Perspective(_) => Kind::Perspective,
            Self::Resize(_) => Kind::Resize,
        }
    }
    fn selected(&self, choices: Choices) -> Option<Self> {
        if let Self::Filter { look, values } = *self {
            let manual = values.overrides(look);
            match (
                choices[Kind::Filter as usize],
                choices[Kind::Color as usize],
            ) {
                (true, true) => Some(self.clone()),
                (true, false) => Some(Self::Filter { look, values: look }),
                (false, true) if manual != Default::default() => Some(Self::Color(manual)),
                _ => None,
            }
        } else {
            choices[self.kind() as usize].then(|| self.clone())
        }
    }
}

fn available(recipe: &[Operation]) -> Choices {
    let mut present = [false; KINDS.len()];
    for op in recipe {
        present[op.kind() as usize] = true;
        if let Operation::Filter { look, values } = *op
            && values != look
        {
            present[Kind::Color as usize] = true;
        }
    }
    present
}

fn selected(recipe: &[Operation], choices: Choices, angle: f32) -> Vec<Operation> {
    // An existing rotation belongs to the destination even if orientation
    // edits from the source have been excluded.
    (angle != 0.)
        .then_some(Operation::Rotate(angle))
        .into_iter()
        .chain(recipe.iter().filter_map(|op| op.selected(choices)))
        .collect()
}

// Derive the actual output dimensions alongside the reduced preview recipe.
// A percentage or a 6000 px resize must never upscale a preview to full size.
fn preview(
    mut dims: (u32, u32),
    small: &RgbaImage,
    mut steps: Vec<Operation>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(RgbaImage, (u32, u32)), String> {
    let mut pixels = std::borrow::Cow::Borrowed(small);
    for op in &mut steps {
        if cancelled() {
            return Err(String::new());
        }
        dims = match *op {
            Operation::Rotate(angle) => canvas::oriented_size(dims, angle),
            Operation::Resize(size) => {
                let (w, h) = output::scaled_dimensions(dims, size)?;
                if w.max(h) > output::max_long_edge((w, h)) {
                    return Err("The output is too large. Choose a smaller size.".into());
                }
                let edge = w.max(h).min(LIMIT);
                *op = Operation::Resize(output::Size::Fit {
                    width: edge,
                    height: edge,
                });
                (w, h)
            }
            Operation::Perspective(c) => c.dimensions(dims),
            Operation::Crop(bounds, _) => {
                let (_, _, width, height) = crop_rect(dims, bounds);
                (width, height)
            }
            _ => dims,
        };
        if u64::from(dims.0) * u64::from(dims.1) > 100_000_000 {
            return Err("The rotated result is too large. Reset rotation and try again.".into());
        }
        let p = replay(&pixels, std::slice::from_ref(op))?;
        pixels = std::borrow::Cow::Owned(if p.width().max(p.height()) > LIMIT {
            scaled(&p, LIMIT)
        } else {
            p
        });
    }
    Ok((pixels.into_owned(), dims))
}

type ResultImage = Result<(RgbaImage, (u32, u32)), String>;
pub(super) struct Dialog {
    choices: Choices,
    present: Choices,
    source: Arc<Decoded>,
    angle: f32,
    recipe: Recipe,
    worker: Latest<Choices>,
    replies: mpsc::Receiver<(Choices, ResultImage)>,
    image: Option<(Choices, TextureHandle, (u32, u32))>,
    error: Option<String>,
}

impl Dialog {
    fn new(
        ctx: &egui::Context,
        source: Arc<Decoded>,
        angle: f32,
        recipe: Recipe,
        private: bool,
    ) -> Self {
        let choices =
            if private { None } else { remember::load(FILE) }.unwrap_or([true; KINDS.len()]);
        let present = available(&recipe);
        let (tx, replies) = mpsc::channel();
        let input = source.clone();
        let operations = recipe.clone();
        let repaint = ctx.clone();
        let mut base = None;
        let worker = Latest::cancellable(move |options, cancelled| {
            let photo = &input.pixels;
            let small = if photo.width().max(photo.height()) > LIMIT {
                base.get_or_insert_with(|| scaled(photo, LIMIT)) as &RgbaImage
            } else {
                photo
            };
            let result = preview(
                photo.dimensions(),
                small,
                selected(&operations, options, angle),
                cancelled,
            );
            if !cancelled() && tx.send((options, result)).is_ok() {
                repaint.request_repaint();
            }
        });
        worker.submit(choices);
        Self {
            choices,
            present,
            source,
            angle,
            recipe,
            worker,
            replies,
            image: None,
            error: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        for (choices, result) in self.replies.try_iter() {
            if choices != self.choices {
                continue;
            }
            match result {
                Ok((pixels, dims)) => {
                    self.image = Some((
                        choices,
                        crate::viewer::load_texture(ctx, "Paste edits", &pixels),
                        dims,
                    ))
                }
                Err(error) => {
                    self.image = None;
                    self.error = Some(error);
                }
            }
        }
        let width = (ctx.content_rect().width() - 56.).clamp(310., 584.);
        let height = (ctx.content_rect().height() - 168.).clamp(110., 312.);
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new("paste-edits".into())
            .frame(theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width(width);
                panel_ui::dialog_title(ui, Glyph::Paste, "Paste edits", None);
                ui.separator();
                let before = self.choices;
                ui.horizontal_top(|ui| {
                    let side = (width * 0.42).floor();
                    ui.allocate_ui(vec2(side, height), |ui| {
                        ui.set_width(side);
                        ui.set_height(height);
                        egui::ScrollArea::vertical()
                            .max_height(height)
                            .show(ui, |ui| {
                                ui.spacing_mut().interact_size.y =
                                    if theme::touch(ctx) { 36. } else { 30. };
                                for (k, label) in KINDS {
                                    if self.present[k as usize] {
                                        ui.checkbox(&mut self.choices[k as usize], tr(label));
                                    }
                                }
                            });
                    });
                    if self.choices != before {
                        self.error = None;
                        // Keep the previous frame in place while the new preview renders.
                        self.worker.submit(self.choices);
                    }
                    let (panel, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                    let visual = ui.visuals();
                    ui.painter().rect_filled(panel, 10, visual.faint_bg_color);
                    if let Some((shown, texture, (w, h))) = &self.image {
                        let mut area = panel.shrink(8.);
                        area.max.y -= 23.;
                        let size = texture.size_vec2();
                        let rect = egui::Rect::from_center_size(
                            area.center(),
                            size * (area.size() / size).min_elem(),
                        );
                        egui::Image::new(texture)
                            .corner_radius(5)
                            .paint_at(ui, rect);
                        ui.painter().text(
                            panel.center_bottom() - vec2(0., 7.),
                            egui::Align2::CENTER_BOTTOM,
                            if *shown == self.choices {
                                format!("{} · {w} × {h} px", tr("Preview"))
                            } else {
                                format!("{}…", tr("Preview"))
                            },
                            egui::FontId::proportional(12.),
                            visual.text_color(),
                        );
                    } else if let Some(error) = &self.error {
                        ui.put(panel.shrink(10.), egui::Label::new(tr(error)).wrap());
                    } else {
                        ui.put(panel, egui::Spinner::new());
                    }
                });
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(width, 0.),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let valid = self.error.is_none()
                            && self
                                .recipe
                                .iter()
                                .any(|op| op.selected(self.choices).is_some());
                        apply = ui
                            .add_enabled(
                                valid,
                                ActionButton::new(Glyph::Check, "Apply").active(true),
                            )
                            .clicked();
                        cancel =
                            panel_ui::dialog_button(ui, Glyph::Close, "Cancel", false).clicked();
                    },
                );
            });
        if apply {
            Some(true)
        } else if cancel || response.should_close() {
            Some(false)
        } else {
            None
        }
    }
}

impl Viewer {
    pub(in crate::viewer) fn paste_open(&self) -> bool {
        self.edit_history.paste.is_some()
    }

    pub(in crate::viewer) fn paste_edits(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() || self.copied_edits.is_empty() || self.paste_open() {
            return;
        }
        self.stop_slideshow(ctx);
        if let Some((source, _)) = &self.picture {
            self.edit_history.paste = Some(Dialog::new(
                ctx,
                source.clone(),
                self.canvas.angle,
                self.copied_edits.clone(),
                self.browse.private,
            ));
        }
    }

    pub(in crate::viewer) fn show_paste_edits(&mut self, ctx: &egui::Context) {
        let Some(d) = self.edit_history.paste.as_mut() else {
            return;
        };
        let Some(apply) = d.show(ctx) else { return };
        let d = self.edit_history.paste.take().unwrap();
        if !apply
            || !self.can_transform_image()
            || self.canvas.angle != d.angle
            || !self
                .picture
                .as_ref()
                .is_some_and(|(source, _)| Arc::ptr_eq(&d.source, source))
        {
            return;
        }
        let steps = selected(&d.recipe, d.choices, d.angle);
        let mut recipe = self.edit_history.recipe.clone();
        if recipe.len() + steps.len() > 256 {
            self.report(Err(tr("Too many edits").into()));
            return;
        }
        if !self.browse.private
            && let Err(e) = remember::save(FILE, &d.choices)
        {
            eprintln!("Could not save paste options: {e}");
        }
        Arc::make_mut(&mut recipe).extend(steps.iter().cloned());
        self.edit_history.pending = Some(("Paste edits", recipe));
        self.apply_steps(ctx, d.source, steps);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{click_dialog, tests::settle};
    use super::*;
    use crate::viewer::light_color::Adjustments;

    fn image() -> RgbaImage {
        RgbaImage::from_fn(60, 32, |x, y| {
            image::Rgba([(x * 4) as u8, (y * 6) as u8, 72, 255])
        })
    }

    #[test]
    fn preview_replays_a_bounded_recipe_with_exact_output_dimensions() {
        let steps = vec![
            Operation::Rotate(90.),
            Operation::Crop([0., 0., 0.5, 1.], Default::default()),
            Operation::Resize(output::Size::Percent(150)),
        ];
        let (preview, dims) = preview((6000, 3200), &image(), steps, &|| false).unwrap();
        assert_eq!(dims, (2400, 9000));
        assert_eq!(preview.height(), LIMIT);
        assert_eq!(preview.width(), 149);
    }

    #[test]
    fn paste_can_use_just_the_filter_or_just_the_slider_overrides() {
        let look = Adjustments::filters()[0].1.at_strength(52);
        let values = Adjustments::local([30, 12, -20, 10, 25]);
        let recipe = [Operation::Filter { look, values }];
        let mut choose = [true; 6];
        assert_eq!(available(&recipe), [true, true, false, false, false, false]);
        let original = image();
        let result = |options| replay(&original, &selected(&recipe, options, 0.)).unwrap();
        assert_eq!(result(choose), values.render(&original));
        choose[Kind::Color as usize] = false;
        assert_eq!(result(choose), look.render(&original));
        choose[Kind::Filter as usize] = false;
        assert_eq!(result(choose), original);
        choose[Kind::Color as usize] = true;
        assert_eq!(result(choose), values.overrides(look).render(&original));
        let plain = Operation::Filter { look, values: look };
        assert_eq!(
            available(std::slice::from_ref(&plain)),
            [false, true, false, false, false, false]
        );
        assert!(plain.selected(choose).is_none());
    }

    #[test]
    fn selective_paste_cancel_and_apply_hold_destination_rotation_and_the_clipboard() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: image(),
            format: "PNG".into(),
        });
        v.original = Some(source.clone());
        v.picture = Some((
            source.clone(),
            crate::viewer::load_texture(&ctx, "sample", &source.pixels),
        ));
        v.canvas.angle = 90.;
        let settings = Adjustments::local([0, 12, 0, 0, 15]);
        let edits = Arc::new(vec![
            Operation::Flip(false),
            Operation::Crop([0., 0., 0.5, 1.], Default::default()),
            Operation::Color(settings),
        ]);
        v.copied_edits = edits.clone();
        v.paste_edits(&ctx);
        click_dialog(&mut v, &ctx, Viewer::show_paste_edits, "Crop Image");
        assert!(!v.edit_history.paste.as_ref().unwrap().choices[Kind::Crop as usize]);
        click_dialog(&mut v, &ctx, Viewer::show_paste_edits, "Cancel");
        assert!(!v.paste_open() && !v.edit_history.can_undo());
        assert!(Arc::ptr_eq(&source, &v.picture.as_ref().unwrap().0));
        assert_eq!(v.canvas.angle, 90.);
        v.paste_edits(&ctx);
        click_dialog(&mut v, &ctx, Viewer::show_paste_edits, "Rotation and flips");
        click_dialog(&mut v, &ctx, Viewer::show_paste_edits, "Apply");
        assert!(!v.paste_open());
        settle(&mut v, &ctx);
        let expected = settings.render(
            &image::imageops::crop_imm(&image::imageops::rotate90(&source.pixels), 0, 0, 16, 60)
                .to_image(),
        );
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
        assert_eq!(v.edit_history.undo.len(), 1);
        assert!(Arc::ptr_eq(&v.copied_edits, &edits));
        v.step_edit_history(false);
        assert_eq!(v.canvas.angle, 90.);
        assert!(Arc::ptr_eq(&source, &v.picture.as_ref().unwrap().0));
        v.step_edit_history(true);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, expected);
    }
}
