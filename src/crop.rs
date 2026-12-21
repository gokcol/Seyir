//! Interactive selection of a crop in the current image orientation.
use crate::{
    canvas, theme,
    viewer::panel_ui::{Glyph, dialog_button, dialog_title},
};
use crate::{i18n::tr, viewer::region_effect::RegionEffect};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CropAction {
    Apply {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Cancel,
    Paste,
}

#[derive(Clone, Copy, PartialEq)]
enum Preset {
    Free,
    Original,
    Square,
    FourThree,
    SixteenNine,
    FourFive,
    NineSixteen,
}

impl Preset {
    fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Original => "Original",
            Self::Square => "Square",
            Self::FourThree => "4:3",
            Self::SixteenNine => "16:9",
            Self::FourFive => "4:5",
            Self::NineSixteen => "9:16",
        }
    }
}

pub(crate) struct CropSelection {
    selection: Option<Rect>,
    drag: Option<Drag>,
    preset: Preset,
    initial_angle: f32,
    straighten: f32,
    grid: bool,
    trim: bool,
    horizon: bool,
    pub(crate) effect: Option<RegionEffect>,
}

// All interaction is normalized to the final, oriented pixel canvas.
struct CropFrame {
    size: [u32; 2],
    limit: Rect,
    ratio: Option<f32>,
}

fn fit_aspect(space: Vec2, ratio: f32) -> Vec2 {
    let width = space.x.min(space.y * ratio);
    vec2(width, width / ratio)
}

impl CropFrame {
    fn fitted(&self, rect: Rect) -> Rect {
        let size = rect.size().min(self.limit.size());
        let size = self.ratio.map_or(size, |ratio| fit_aspect(size, ratio));
        let min = rect
            .min
            .clamp(self.limit.min, (self.limit.max - size).max(self.limit.min));
        Rect::from_min_size(min, size)
    }

    fn draw(&self, anchor: Pos2, pointer: Pos2) -> Rect {
        let pointer = pointer.clamp(self.limit.min, self.limit.max);
        let delta = pointer - anchor;
        if let Some(ratio) = self.ratio {
            let size = fit_aspect(delta.abs(), ratio);
            Rect::from_two_pos(
                anchor,
                anchor + vec2(size.x.copysign(delta.x), size.y.copysign(delta.y)),
            )
        } else {
            Rect::from_two_pos(anchor, pointer)
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Draw { anchor: Pos2 },
    Move { origin: Pos2, rect: Rect },
}

impl CropSelection {
    pub(crate) fn new(initial_angle: f32) -> Self {
        Self {
            initial_angle,
            selection: None,
            drag: None,
            preset: Preset::Free,
            straighten: 0.,
            grid: true,
            trim: false,
            horizon: false,
            effect: None,
        }
    }

    pub(crate) fn set_effect(&mut self, effect: RegionEffect) {
        self.effect = Some(effect);
        self.selection = Some(Self::default_area());
    }

    fn default_area() -> Rect {
        Rect::from_center_size(pos2(0.5, 0.5), vec2(0.4, 0.4))
    }

    pub(crate) fn paste(&mut self, ctx: &egui::Context, result: Result<image::RgbaImage, String>) {
        if let Some(effect) = &mut self.effect
            && effect.paste(ctx, result)
        {
            self.drag = None;
            self.selection.get_or_insert_with(Self::default_area);
        }
    }

    pub(crate) fn angle(&self) -> f32 {
        self.initial_angle + self.straighten
    }

    fn frame(&self, [w, h]: [u32; 2]) -> CropFrame {
        let angle = self.angle();
        let (width, height) = canvas::oriented_size((w, h), angle);
        let (fw, fh) = (width as f32, height as f32);
        let ratio = match self.preset {
            Preset::Free => self.effect.as_ref().and_then(RegionEffect::paste_ratio),
            Preset::Original => {
                let (w, h) =
                    canvas::oriented_size((w, h), (self.initial_angle / 90.).round() * 90.);
                Some(w as f32 / h as f32)
            }
            Preset::Square => Some(1.),
            Preset::FourThree => Some(4. / 3.),
            Preset::SixteenNine => Some(16. / 9.),
            Preset::FourFive => Some(4. / 5.),
            Preset::NineSixteen => Some(9. / 16.),
        };
        let mut limit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        if self.trim && angle.rem_euclid(90.) != 0. {
            // Inverse-rotating all four corners must keep them inside the
            // source pixel centers, including the bilinear sampling footprint.
            let (sin, cos) = f64::from(angle).to_radians().sin_cos();
            let r = f64::from(ratio.unwrap_or(fw / fh));
            let crop_w = (f64::from(w - 1) / (cos.abs() + sin.abs() / r))
                .min(f64::from(h - 1) / (sin.abs() + cos.abs() / r));
            let inset = |span: u32, length: f64| {
                ((f64::from(span) - length) / 2.).ceil() as f32 / span as f32
            };
            let x = inset(width, crop_w);
            let y = inset(height, crop_w / r);
            limit = Rect::from_min_max(pos2(x, y), pos2(1. - x, 1. - y));
        }
        CropFrame {
            size: [width, height],
            limit,
            ratio: ratio.map(|r| r * fh / fw),
        }
    }

    fn current_selection(&self, frame: &CropFrame) -> Option<Rect> {
        if !frame.limit.is_positive() {
            return None;
        }
        let rect = self
            .selection
            .map(|rect| {
                if self.effect.is_some()
                    && let Some(ratio) = frame.ratio
                {
                    // Fit the pasted photo inside the existing area without stretching it.
                    frame.fitted(Rect::from_center_size(
                        rect.center(),
                        fit_aspect(rect.size(), ratio),
                    ))
                } else {
                    frame.fitted(rect)
                }
            })
            .or_else(|| {
                (self.preset != Preset::Free || self.straighten != 0. || self.trim).then(|| {
                    let size = frame
                        .ratio
                        .map_or(frame.limit.size(), |r| fit_aspect(frame.limit.size(), r));
                    Rect::from_center_size(frame.limit.center(), size)
                })
            })?;
        let (rw, rh) = match self.preset {
            Preset::Square => (1, 1),
            Preset::FourThree => (4, 3),
            Preset::SixteenNine => (16, 9),
            Preset::FourFive => (4, 5),
            Preset::NineSixteen => (9, 16),
            _ => return Some(rect),
        };
        // Snap the overlay and output to the same whole-pixel proportions.
        let CropAction::Apply {
            x,
            y,
            width,
            height,
        } = pixel_bounds(rect, frame.size)?
        else {
            return None;
        };
        let units = (width / rw).min(height / rh);
        if units == 0 {
            return None;
        }
        let left = x + (width - units * rw) / 2;
        let top = y + (height - units * rh) / 2;
        let [w, h] = frame.size.map(|span| span as f32);
        Some(Rect::from_min_max(
            pos2(left as f32 / w, top as f32 / h),
            pos2(
                (left + units * rw) as f32 / w,
                (top + units * rh) as f32 / h,
            ),
        ))
    }

    pub(crate) fn pending_crop(&self, size: [u32; 2]) -> (bool, Option<CropAction>) {
        let frame = self.frame(size);
        let bounds = self
            .current_selection(&frame)
            .and_then(|r| pixel_bounds(r, frame.size));
        if let Some(effect) = &self.effect {
            let apply = bounds.filter(|_| effect.active());
            return (apply.is_some(), apply);
        }
        let changed = self.straighten != 0.
            || bounds.is_some_and(|action| {
                action
                    != CropAction::Apply {
                        x: 0,
                        y: 0,
                        width: frame.size[0],
                        height: frame.size[1],
                    }
            });
        (changed, bounds)
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
    ) -> Option<CropAction> {
        if size.contains(&0) {
            return Some(CropAction::Cancel);
        }
        if self.effect.is_some() {
            return self.region_editor(ctx, texture, size);
        }
        let available = ctx.content_rect().size();
        let preview = vec2(
            (available.x - 100.).clamp(260., 840.),
            (available.y - 220.).clamp(100., 550.),
        );
        let modal = egui::Modal::new(egui::Id::new("crop-image"))
            .frame(theme::floating(ctx).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.set_width(preview.x);
                dialog_title(
                    ui,
                    Glyph::Crop,
                    "Crop Image",
                    Some(tr("Drag to select an area.")),
                );
                ui.add_space(9.);
                ui.horizontal_wrapped(|ui| {
                    let before = self.preset;
                    let label = ui.label(tr("Aspect ratio"));
                    egui::ComboBox::from_id_salt("crop-aspect")
                        .width(82.)
                        .selected_text(tr(self.preset.label()))
                        .show_ui(ui, |ui| {
                            for preset in [
                                Preset::Free,
                                Preset::Original,
                                Preset::Square,
                                Preset::FourThree,
                                Preset::SixteenNine,
                                Preset::FourFive,
                                Preset::NineSixteen,
                            ] {
                                ui.selectable_value(&mut self.preset, preset, tr(preset.label()));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    if self.preset != before {
                        self.selection = None;
                        self.drag = None;
                    }
                    ui.checkbox(&mut self.grid, tr("Grid"));
                    ui.checkbox(&mut self.trim, tr("Trim empty corners"));
                });
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label(tr("Straighten"));
                    let width = (ui.available_width() - 64.).clamp(72., 240.);
                    theme::adjustment_slider(
                        ui,
                        egui::Slider::new(&mut self.straighten, -45.0..=45.0)
                            .step_by(0.1)
                            .suffix("°"),
                        width,
                    )
                    .labelled_by(label.id);
                    ui.toggle_value(&mut self.horizon, tr("Draw horizon"));
                });
                let frame = self.frame(size);
                self.preview(ui, texture, size, preview, &frame);
                ui.add_space(10.);

                let bounds = self
                    .current_selection(&frame)
                    .and_then(|rect| pixel_bounds(rect, frame.size));
                let mut action = None;
                ui.horizontal(|ui| {
                    if let Some(CropAction::Apply { width, height, .. }) = bounds {
                        ui.label(format!("{width} × {height} px"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(bounds.is_some(), |ui| {
                                dialog_button(ui, Glyph::Check, "Apply Crop", true)
                            })
                            .inner
                            .clicked()
                        {
                            action = bounds;
                        }
                        if dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                            action = Some(CropAction::Cancel);
                        }
                        if ui
                            .add_enabled_ui(
                                self.selection.is_some()
                                    || self.trim
                                    || self.straighten != 0.
                                    || self.preset != Preset::Free
                                    || !self.grid,
                                |ui| dialog_button(ui, Glyph::Refresh, "Reset", false),
                            )
                            .inner
                            .clicked()
                        {
                            *self = Self::new(self.initial_angle);
                        }
                    });
                });
                action
            });
        modal
            .inner
            .or_else(|| modal.should_close().then_some(CropAction::Cancel))
    }

    fn region_editor(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
    ) -> Option<CropAction> {
        let effect = self.effect.as_mut().expect("active area effect");
        let paste = egui::TopBottomPanel::top("area-settings")
            .frame(theme::bar(ctx, 10))
            .show(ctx, |ui| effect.controls(ui))
            .inner;
        let mut action = paste.then_some(CropAction::Paste);
        let (_, bounds) = self.pending_crop(size);
        egui::TopBottomPanel::bottom("area-actions")
            .frame(theme::bar(ctx, 10))
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled_ui(bounds.is_some(), |ui| {
                            dialog_button(ui, Glyph::Check, "Apply", true)
                        })
                        .inner
                        .clicked()
                    {
                        action = bounds;
                    }
                    if dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                        action = Some(CropAction::Cancel);
                    }
                    if dialog_button(ui, Glyph::Refresh, "Reset", false).clicked() {
                        self.selection = None;
                        self.drag = None;
                        self.effect.as_mut().unwrap().reset(ctx);
                    }
                    ui.add_space(8.);
                    ui.add(
                        egui::Label::new(tr(if self.selection.is_some() {
                            "Drag to move. Drag a corner to resize."
                        } else {
                            "Drag to select an area."
                        }))
                        .wrap(),
                    );
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::canvas(ctx)))
            .show(ctx, |ui| {
                self.preview(ui, texture, size, ui.available_size(), &self.frame(size));
            });
        action.or_else(|| {
            ctx.input(|input| input.key_pressed(egui::Key::Escape))
                .then_some(CropAction::Cancel)
        })
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: [u32; 2],
        view: Vec2,
        frame: &CropFrame,
    ) {
        let (stage, response) = ui.allocate_exact_size(view, egui::Sense::hover());
        let oriented = vec2(frame.size[0] as f32, frame.size[1] as f32);
        let scale = ((stage.size() - Vec2::splat(16.)) / oriented).min_elem();
        let image = Rect::from_center_size(stage.center(), oriented * scale);
        let selection = self.current_selection(frame);
        let interaction = ui.interact(
            image,
            response.id.with("image"),
            egui::Sense::click_and_drag(),
        );
        interaction.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Image,
                ui.is_enabled(),
                if self.effect.is_some() {
                    tr("Edit Area")
                } else {
                    "Crop preview"
                },
            )
        });
        let (origin, pointer, down) = ui.input(|input| {
            (
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
                input.pointer.primary_down(),
            )
        });
        let mut line = None;
        if self.horizon {
            if interaction.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if let (Some(start), Some(end)) = (origin, pointer)
                && image.contains(start)
                && (interaction.dragged() || interaction.drag_stopped())
            {
                let end = end.clamp(image.min, image.max);
                line = Some([start, end]);
                if interaction.drag_stopped() && start.distance(end) > 8. {
                    self.straighten = horizon_angle(self.straighten, end - start);
                    self.horizon = false;
                    self.selection = None;
                    self.drag = None;
                    ui.ctx().request_repaint();
                }
            }
        } else {
            if interaction.drag_started_by(egui::PointerButton::Primary)
                && frame.limit.is_positive()
                && let Some(origin) = origin
            {
                let normalized = to_image(image, origin).clamp(frame.limit.min, frame.limit.max);
                let corner = selection.and_then(|rect| {
                    corner_at(rect, image, origin).map(|index| corners(rect)[(index + 2) % 4])
                });
                self.drag = Some(if let Some(anchor) = corner {
                    Drag::Draw { anchor }
                } else if let Some(rect) = selection.filter(|rect| rect.contains(normalized)) {
                    Drag::Move {
                        origin: normalized,
                        rect,
                    }
                } else {
                    Drag::Draw { anchor: normalized }
                });
            }
            if let Some(drag) = self.drag {
                if let Some(pos) = pointer {
                    let pos = to_image(image, pos);
                    self.selection = Some(match drag {
                        Drag::Draw { anchor } => frame.draw(anchor, pos),
                        Drag::Move { origin, rect } => frame.fitted(rect.translate(pos - origin)),
                    });
                }
                if !down {
                    self.drag = None;
                }
            }

            if let Some(pos) = interaction.hover_pos() {
                let cursor = match selection {
                    Some(rect) => match corner_at(rect, image, pos) {
                        Some(0 | 2) => CursorIcon::ResizeNwSe,
                        Some(_) => CursorIcon::ResizeNeSw,
                        None if rect.contains(to_image(image, pos)) => CursorIcon::Move,
                        None => CursorIcon::Crosshair,
                    },
                    None => CursorIcon::Crosshair,
                };
                ui.ctx().set_cursor_icon(cursor);
            }
        }
        let painter = ui.painter();
        painter.rect_filled(stage, 8, theme::canvas(ui.ctx()));
        let source_size = vec2(size[0] as f32, size[1] as f32) * scale;
        egui::Image::new((texture, source_size))
            .rotate(self.angle().to_radians(), vec2(0.5, 0.5))
            .paint_at(ui, Rect::from_center_size(image.center(), source_size));
        let selection = self
            .current_selection(frame)
            .map(|rect| from_image(image, rect));
        if let Some(rect) = selection {
            if let Some(effect) = &self.effect {
                effect.paint(painter, image, rect);
                painter.rect_stroke(
                    rect,
                    2,
                    (3., Color32::from_black_alpha(155)),
                    egui::StrokeKind::Middle,
                );
                painter.rect_stroke(rect, 2, (1.25, Color32::WHITE), egui::StrokeKind::Middle);
                for c in corners(rect) {
                    painter.circle(
                        c,
                        5.,
                        ui.visuals().selection.stroke.color,
                        (1.5, Color32::WHITE),
                    );
                }
            } else {
                draw_selection(painter, image, rect);
            }
        }
        if let Some(l) = line {
            painter.line_segment(l, (4., Color32::BLACK));
            painter.line_segment(l, (2., Color32::LIGHT_GREEN));
        }
        if self.grid && self.effect.is_none() {
            draw_grid(painter, selection.unwrap_or(image));
        }
    }
}

fn horizon_angle(current: f32, delta: Vec2) -> f32 {
    let error = (delta.angle().to_degrees() + 45.).rem_euclid(90.) - 45.;
    (current - error).clamp(-45., 45.)
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

fn corner_at(rect: Rect, image: Rect, pos: Pos2) -> Option<usize> {
    corners(from_image(image, rect))
        .into_iter()
        .enumerate()
        .map(|(index, corner)| (index, pos.distance_sq(corner)))
        .filter(|(_, distance)| *distance <= 100.)
        .min_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(index, _)| index)
}

fn to_image(image: Rect, pos: Pos2) -> Pos2 {
    let span = (pos.clamp(image.min, image.max) - image.min) / image.size();
    pos2(span.x, span.y)
}

fn from_image(image: Rect, rect: Rect) -> Rect {
    Rect::from_min_max(
        image.min + rect.min.to_vec2() * image.size(),
        image.min + rect.max.to_vec2() * image.size(),
    )
}

fn pixel_bounds(rect: Rect, [width, height]: [u32; 2]) -> Option<CropAction> {
    if width == 0 || height == 0 || rect.width() <= 0. || rect.height() <= 0. {
        return None;
    }
    let edge = |fraction: f32, span: u32| (f64::from(fraction) * f64::from(span)).round() as u32;
    let x = edge(rect.min.x, width).min(width - 1);
    let y = edge(rect.min.y, height).min(height - 1);
    let right = edge(rect.max.x, width).clamp(x + 1, width);
    let bottom = edge(rect.max.y, height).clamp(y + 1, height);
    Some(CropAction::Apply {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn draw_selection(painter: &egui::Painter, image: Rect, rect: Rect) {
    let painter = painter.with_clip_rect(image);
    let shade = Color32::from_black_alpha(125);
    for edge in [
        Rect::from_min_max(image.min, pos2(image.right(), rect.top())),
        Rect::from_min_max(pos2(image.left(), rect.bottom()), image.max),
        Rect::from_min_max(pos2(image.left(), rect.top()), rect.left_bottom()),
        Rect::from_min_max(rect.right_top(), pos2(image.right(), rect.bottom())),
    ] {
        painter.rect_filled(edge, 0, shade);
    }
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(3_f32, Color32::from_black_alpha(190)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(1.25_f32, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    for corner in corners(rect) {
        painter.rect(
            Rect::from_center_size(corner, Vec2::splat(8.)),
            2,
            Color32::WHITE,
            Stroke::new(1_f32, Color32::from_black_alpha(155)),
            egui::StrokeKind::Inside,
        );
    }
}

fn draw_grid(painter: &egui::Painter, rect: Rect) {
    for fraction in [1. / 3., 2. / 3.] {
        let x = rect.left() + fraction * rect.width();
        let y = rect.top() + fraction * rect.height();
        for line in [
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            [pos2(rect.left(), y), pos2(rect.right(), y)],
        ] {
            painter.line_segment(line, Stroke::new(2_f32, Color32::from_black_alpha(100)));
            painter.line_segment(line, Stroke::new(0.9_f32, Color32::from_white_alpha(195)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_bounded_in_full_size_pixels_when_preview_moves() {
        let rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
        let rect = CropSelection::new(0.)
            .frame([3200, 2400])
            .fitted(rect.translate(vec2(2., -2.)));
        assert_eq!(
            pixel_bounds(rect, [3200, 2400]),
            Some(CropAction::Apply {
                x: 1600,
                y: 0,
                width: 1600,
                height: 1200
            })
        );
        assert_eq!(
            pixel_bounds(rect, [1, 1]),
            Some(CropAction::Apply {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            })
        );
        assert_eq!(
            pixel_bounds(Rect::from_min_max(Pos2::ZERO, Pos2::ZERO), [1, 1]),
            None
        );
    }

    #[test]
    fn locked_presets_keep_pixel_proportions_when_resized_and_moved() {
        for (preset, rw, rh) in [
            (Preset::Original, 2, 3),
            (Preset::Square, 1, 1),
            (Preset::FourThree, 4, 3),
            (Preset::SixteenNine, 16, 9),
            (Preset::FourFive, 4, 5),
            (Preset::NineSixteen, 9, 16),
        ] {
            let mut crop = CropSelection::new(90.);
            crop.preset = preset;
            let frame = crop.frame([600, 400]);
            let resized = frame.draw(pos2(0.75, 0.8), pos2(0.1, 0.2));
            for manual in [None, Some(resized), Some(resized.translate(vec2(1., -1.)))] {
                crop.selection = manual;
                let rect = crop.current_selection(&frame).unwrap();
                let Some(CropAction::Apply {
                    x,
                    y,
                    width,
                    height,
                }) = pixel_bounds(rect, frame.size)
                else {
                    panic!("no crop");
                };
                assert!(x + width <= 400 && y + height <= 600);
                if preset == Preset::Original {
                    assert!((width as f32 - height as f32 * rw as f32 / rh as f32).abs() <= 1.);
                } else {
                    assert_eq!(width * rh, height * rw);
                }
            }
        }
    }

    #[test]
    fn trimming_removes_only_rotated_corners_and_keeps_quarter_turns_intact() {
        let mut source = image::RgbaImage::from_pixel(101, 75, image::Rgba([1, 2, 3, 255]));
        source.get_pixel_mut(50, 37)[3] = 0;
        for angle in [-90., -16., 0., 8.5, 45., 110.] {
            let mut crop = CropSelection::new(angle);
            crop.trim = true;
            let frame = crop.frame([101, 75]);
            let rect = crop.current_selection(&frame).unwrap();
            let rotated = canvas::oriented_pixels(&source, angle).unwrap();
            let Some(CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = pixel_bounds(rect, frame.size)
            else {
                panic!("no crop");
            };
            if angle % 90. == 0. {
                assert_eq!((width, height), rotated.dimensions());
            } else {
                assert_eq!(rotated.get_pixel(0, 0)[3], 0);
            }
            for (px, py) in [
                (x, y),
                (x + width - 1, y),
                (x, y + height - 1),
                (x + width - 1, y + height - 1),
            ] {
                assert_eq!(rotated.get_pixel(px, py)[3], 255, "corner at angle {angle}");
            }
            assert!(rotated.get_pixel(x + width / 2, y + height / 2)[3] < 255);
        }
    }

    #[test]
    fn edit_area_moves_resizes_and_redraws_at_minimum_window_size() {
        use crate::viewer::region_effect::Mode;
        let ctx = egui::Context::default();
        let texture = egui::TextureId::Managed(500);
        let size = [200, 100];
        let mut area = CropSelection::new(0.);
        area.set_effect(
            RegionEffect::new(&ctx, &image::RgbaImage::new(200, 100), 0., Mode::Pixelate).unwrap(),
        );
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let frame = |area: &mut CropSelection, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert!(area.show(ctx, texture, size).is_none());
                },
            )
        };
        frame(&mut area, vec![]);
        let out = frame(&mut area, vec![]);
        let image = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .unwrap();
        assert!(screen.contains_rect(image) && image.height() > 200.);
        let drag = |area: &mut CropSelection, from: Pos2, to: Pos2| {
            let click = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(area, vec![egui::Event::PointerMoved(from)]);
            frame(area, vec![click(from, true)]);
            frame(area, vec![egui::Event::PointerMoved(to)]);
            frame(area, vec![click(to, false)]);
            assert!(area.drag.is_none());
        };
        let pos = |x, y| image.min + image.size() * vec2(x, y);
        drag(&mut area, pos(0.5, 0.5), pos(0.65, 0.65));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 90,
                y: 45,
                width: 80,
                height: 40
            })
        );
        drag(&mut area, pos(0.85, 0.85), pos(0.95, 0.9));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 90,
                y: 45,
                width: 100,
                height: 45
            })
        );
        drag(&mut area, pos(0.1, 0.1), pos(0.3, 0.3));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 20,
                y: 10,
                width: 40,
                height: 20
            })
        );
    }

    #[test]
    fn dragging_past_preview_crops_to_image_edges() {
        let ctx = egui::Context::default();
        let mut selection = CropSelection::new(0.);
        let texture = egui::TextureId::Managed(9);
        let size = [960, 640];
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        selection.preview(
                            ui,
                            texture,
                            size,
                            vec2(430., 300.),
                            &selection.frame(size),
                        );
                    });
                },
            )
        };
        let image = frame(Vec::new())
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .unwrap();
        let start = image.min + image.size() * 0.25;
        let end = image.max + vec2(28., 28.);
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(start)]);
        frame(vec![click(start, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![click(end, false)]);
        assert_eq!(
            selection
                .selection
                .and_then(|rect| pixel_bounds(rect, size)),
            Some(CropAction::Apply {
                x: 240,
                y: 160,
                width: 720,
                height: 480,
            })
        );
        assert!(selection.drag.is_none());
    }
}

#[test]
fn horizon_uses_the_closest_axis_in_either_direction() {
    assert!((horizon_angle(0., Vec2::new(10., 1.)) + 5.71).abs() < 0.01);
    assert!((horizon_angle(0., Vec2::new(-10., -1.)) + 5.71).abs() < 0.01);
    assert!((horizon_angle(0., Vec2::new(1., 10.)) - 5.71).abs() < 0.01);
    assert_eq!(horizon_angle(-43., Vec2::new(10., 1.)), -45.);
}
