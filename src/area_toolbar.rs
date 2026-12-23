//! Selection controls follow the active frame. Hover previews and the tint
//! never enter composition history or the exported picture.
use super::*;
use crate::viewer::region_effect::{Mode, Shape};

struct Tint {
    shape: Shape,
    size: [u32; 2],
    texture: egui::TextureHandle,
}

#[derive(Default)]
pub(super) struct Toolbar {
    tint: Option<Tint>,
    show_tint: Option<bool>,
    hover: Option<(usize, Mode, f64)>,
    preview: Option<Vec<Area>>,
    offset: Vec2,
}

impl Toolbar {
    pub(super) fn clear_preview(&mut self) {
        self.hover = None;
        self.preview = None;
    }
}

fn position(stage: Rect, selection: Rect, knob: Pos2, width: f32) -> Pos2 {
    let box_rect = selection
        .expand(10.)
        .union(Rect::from_center_size(knob, Vec2::splat(28.)));
    let x = (selection.center().x - width * 0.5)
        .clamp(stage.left(), (stage.right() - width).max(stage.left()));
    let y = if box_rect.top() - stage.top() >= 42. {
        box_rect.top() - 42.
    } else if stage.bottom() - box_rect.bottom() >= 42. {
        box_rect.bottom()
    } else if knob.y > stage.center().y {
        stage.top()
    } else {
        stage.bottom() - 42.
    };
    pos2(x, y)
}

impl CropSelection {
    pub(super) fn area_toolbar(&mut self, ui: &egui::Ui, stage: Rect, image: Rect, size: [u32; 2]) {
        let area = &self.areas[self.active];
        let ctx = ui.ctx();
        if !ui.is_enabled()
            || self.drawing.is_some()
            || self.ink.is_some()
            || self.drag.is_some()
            || self.vertex.is_some()
            || self.trim_editor.is_some()
            || self.clean
            || self.compare
            || !area.visible
            || area.effect.healing()
            || area.effect.picking()
            || egui::Popup::is_any_open(ctx)
        {
            self.toolbar.clear_preview();
            return;
        }

        let insert = area.effect.has_insert();
        let tint = self
            .toolbar
            .show_tint
            .unwrap_or(area.effect.mode() == Mode::Select);
        let frame = from_image(image, area.world_bounds(size));
        let stage = stage.shrink(4.);
        let width = if insert { 316. } else { 386. };
        let at = position(stage, frame, area.knob(image, size).1, width);
        let mut hover = None;
        egui::Area::new("area-context-tools".into())
            .order(egui::Order::Middle)
            .movable(false)
            .fade_in(false)
            .default_size(vec2(width, 42.))
            .fixed_pos(at + self.toolbar.offset)
            .constrain_to(stage)
            .show(ctx, |ui| {
                theme::floating(ctx)
                    .inner_margin(5)
                    .corner_radius(12)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        ui.horizontal(|ui| {
                            for (mode, icon, label) in SelectionMode::ALL {
                                if ui
                                    .add(ActionButton::new(icon, label).compact(true))
                                    .clicked()
                                {
                                    self.arm_selection(mode);
                                }
                            }
                            if ui
                                .add(
                                    ActionButton::new(Glyph::Eye, "Selection tint")
                                        .compact(true)
                                        .toggle(tint),
                                )
                                .clicked()
                            {
                                self.toolbar.show_tint = Some(!tint);
                            }
                            ui.separator();
                            if insert {
                                if ui
                                    .add(
                                        ActionButton::new(Glyph::Copy, "Duplicate Area")
                                            .compact(true),
                                    )
                                    .clicked()
                                {
                                    self.add_area(true);
                                }
                                if ui
                                    .add(ActionButton::new(Glyph::Refresh, "Reset").compact(true))
                                    .clicked()
                                {
                                    self.reset_area(ctx);
                                }
                                if ui
                                    .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                                    .clicked()
                                {
                                    self.remove_area();
                                }
                            } else {
                                for (mode, icon, label) in [
                                    (Some(Mode::Blur), Glyph::Blur, "Blur"),
                                    (Some(Mode::Pixelate), Glyph::Grid, "Pixelate"),
                                    (Some(Mode::Light), Glyph::Light, "Shadows & Highlights"),
                                    (Some(Mode::Fill), Glyph::Color, "Solid Fill"),
                                    (None, Glyph::Plus, "Insert"),
                                ] {
                                    let effect = &mut self.areas[self.active].effect;
                                    let selected = if effect.insert_controls() {
                                        mode.is_none()
                                    } else {
                                        mode == Some(effect.mode())
                                    };
                                    let response = ui.add(
                                        ActionButton::new(icon, label)
                                            .compact(true)
                                            .toggle(selected),
                                    );
                                    if response.clicked() {
                                        effect.quick_tool(ctx, mode);
                                    } else if response.hovered()
                                        && mode != Some(effect.mode())
                                        && !ui.input(|i| i.pointer.any_down())
                                    {
                                        hover = mode;
                                    }
                                }
                            }
                            let handle = crate::viewer::panel_ui::drag_grip(ui);
                            let grip = ui
                                .interact(
                                    handle.expand(3.),
                                    ui.id().with("handle"),
                                    egui::Sense::click_and_drag(),
                                )
                                .on_hover_text(tr("Drag to reposition."));
                            crate::viewer::panel_ui::drag_cursor(ui, handle);
                            if grip.dragged() {
                                let min = stage.min;
                                let max = (stage.max - vec2(width, 42.)).max(min);
                                self.toolbar.offset =
                                    (at + self.toolbar.offset + grip.drag_delta()).clamp(min, max)
                                        - at;
                            } else if grip.double_clicked() {
                                self.toolbar.offset = Vec2::ZERO;
                            }
                        });
                    });
            });

        let now = ctx.input(|i| i.time);
        if let Some(mode) = hover {
            let since = match self.toolbar.hover {
                Some((index, last, since)) if index == self.active && last == mode => since,
                _ => {
                    self.toolbar.preview = None;
                    now
                }
            };
            self.toolbar.hover = Some((self.active, mode, since));
            if now - since < 0.22 {
                ctx.request_repaint_after(std::time::Duration::from_millis(220));
            } else if self.toolbar.preview.is_none() {
                let mut preview = self.areas.clone();
                preview[self.active].effect.quick_tool(ctx, Some(mode));
                self.toolbar.preview = Some(preview);
            }
        } else {
            self.toolbar.clear_preview();
        }
    }

    pub(super) fn paint_areas(
        &mut self,
        ui: &egui::Ui,
        image: Rect,
        size: [u32; 2],
        hover: Option<Pos2>,
    ) {
        // Show the next polygon edge before the click without committing a
        // vertex or creating an undo step for each pointer move.
        let mut saved = None;
        if let Some(draft) = &self.drawing
            && draft.tool == Tool::Polygon
            && draft.points.len() >= 2
            && let Some(pos) = hover
            && draft
                .points
                .last()
                .is_some_and(|p| (image.min + p.to_vec2() * image.size()).distance(pos) > 3.)
        {
            let mut pending = draft.clone();
            pending.points.push(to_image(image, pos));
            if Shape::polygon(&pending.points).is_some() {
                saved = Some(self.areas[self.active].clone());
                pending.update(&mut self.areas[self.active], size);
            }
        }
        // Swap only for this render. Later overlapping adjustments must also
        // sample the provisional effect, in the same order as Apply.
        if let Some(preview) = &mut self.toolbar.preview {
            std::mem::swap(preview, &mut self.areas);
        }
        self.prepare_areas(ui.ctx(), size);
        for area in self.areas.iter().filter(|a| a.visible) {
            area.effect
                .paint(ui.painter(), image, from_image(image, area.fitted(size)));
        }
        if let Some(preview) = &mut self.toolbar.preview {
            std::mem::swap(preview, &mut self.areas);
        }
        if !self.clean && self.ink.is_none() {
            self.selection_tint(ui, image, size);
        }
        if let Some(area) = saved {
            self.areas[self.active] = area;
        }
    }

    fn selection_tint(&mut self, ui: &egui::Ui, image: Rect, size: [u32; 2]) {
        let area = &self.areas[self.active];
        let shape = &area.effect.shape;
        if !area.visible || area.effect.healing() || shape.empty() {
            return;
        }
        let draft = self.drawing.as_ref();
        let rect = from_image(image, area.fitted(size));
        if draft.is_some()
            || self.drag.is_some()
            || self.vertex.is_some()
            || (self
                .toolbar
                .show_tint
                .unwrap_or(area.effect.mode() == Mode::Select)
                && self.toolbar.preview.is_none())
        {
            let ink = ui.visuals().selection.stroke.color;
            let dims = rect.size() * (768. / rect.size().max_elem()).min(1.);
            let size = [dims.x, dims.y].map(|s| s.round().max(1.) as u32);
            let tint = self.toolbar.tint.get_or_insert_with(|| Tint {
                shape: shape.clone(),
                size,
                texture: ui.ctx().load_texture(
                    "selection tint",
                    shape.tint_image(size),
                    egui::TextureOptions::LINEAR,
                ),
            });
            if tint.shape != *shape || tint.size != size {
                tint.texture
                    .set(shape.tint_image(size), egui::TextureOptions::LINEAR);
                tint.shape = shape.clone();
                tint.size = size;
            }
            let mut mesh = egui::Mesh::with_texture(tint.texture.id());
            mesh.add_rect_with_uv(
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                ink.gamma_multiply(if draft.is_some() { 0.27 } else { 0.17 }),
            );
            let rotation = egui::emath::Rot2::from_angle(area.effect.rotation.to_radians());
            for vertex in &mut mesh.vertices {
                vertex.pos = rect.center() + rotation * (vertex.pos - rect.center());
            }
            ui.painter().with_clip_rect(image).add(mesh);
        }
        if draft.is_some() {
            area.draw_outline(
                &ui.painter().with_clip_rect(image),
                rect,
                Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
            );
        }
    }
}
