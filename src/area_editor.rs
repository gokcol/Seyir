//! The live area strip and point-by-point polygon editing.
use super::*;
use crate::viewer::region_effect::Shape;

impl Area {
    pub(super) fn contains(&self, size: [u32; 2], p: Pos2) -> bool {
        self.visible
            && !self.effect.healing()
            && self
                .effect
                .shape
                .contains(self.fitted(size), self.map_point(size, p, true))
    }

    pub(super) fn vertices(&self, size: [u32; 2]) -> Vec<Pos2> {
        let Shape::Polygon(points) = &self.effect.shape else {
            return Vec::new();
        };
        let rect = self.fitted(size);
        points
            .iter()
            .map(|p| self.map_point(size, rect.min + p.to_vec2() * rect.size(), false))
            .collect()
    }

    fn set_vertices(&mut self, points: &[Pos2], size: [u32; 2]) -> bool {
        let Some((mut shape, bounds)) = Shape::polygon(points) else {
            return false;
        };
        if self.effect.paste_ratio().is_some() || self.effect.rotation != 0. {
            // A cutout must not change the placement of the pasted photo.
            let rect = self.fitted(size);
            shape = Shape::Polygon(
                points
                    .iter()
                    .map(|p| ((self.map_point(size, *p, true) - rect.min) / rect.size()).to_pos2())
                    .collect(),
            );
        } else {
            self.rect = bounds;
        }
        self.effect.shape = shape;
        true
    }
}

impl CropSelection {
    pub(super) fn selection_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) -> bool {
        let area = &mut self.areas[self.active];
        if area.locked {
            return false;
        }
        let limit = if area.effect.paste_ratio().is_some() || area.effect.rotation != 0. {
            area.fitted(size)
        } else {
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
        };
        let normalized = |pos| {
            let local = area
                .map_point(size, to_image(image, pos), true)
                .clamp(limit.min, limit.max);
            area.map_point(size, local, false)
        };
        let screen = |p: Pos2| image.min + p.to_vec2() * image.size();
        if let Some(draft) = &mut self.drawing {
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if draft.tool == Tool::Wand {
                if response.clicked()
                    && let Some(p) = response.interact_pointer_pos()
                {
                    draft.points = vec![to_image(image, p)];
                    self.update_selection(size);
                }
                return true;
            }
            if draft.tool == Tool::Brush {
                if let Some(p) = response.hover_pos() {
                    ui.painter().circle_stroke(
                        p,
                        image.size().min_elem() * draft.radius as f32 / 1000.,
                        Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
                    );
                }
                if response.clicked()
                    && let Some(p) = response.interact_pointer_pos()
                {
                    draft.points = vec![to_image(image, p)];
                    self.update_selection(size);
                    self.finish_brush_stroke();
                    return true;
                }
            }
            if draft.tool != Tool::Polygon {
                let interrupted = ui.input(|i| {
                    i.multi_touch().is_some()
                        || i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Touch {
                                    phase: egui::TouchPhase::Cancel,
                                    ..
                                }
                            )
                        })
                });
                if interrupted {
                    self.stop_selection(true);
                    return true;
                }
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(p) = ui.input(|i| i.pointer.press_origin())
                {
                    draft.points.clear();
                    draft.points.push(to_image(image, p));
                }
                if !draft.points.is_empty() && (response.dragged() || response.drag_stopped()) {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let point = to_image(image, pos);
                        if draft.tool.is_box() {
                            draft.points.truncate(1);
                            draft.points.push(point);
                        } else if draft
                            .points
                            .last()
                            .is_none_or(|p| screen(*p).distance(screen(point)) >= 2.)
                        {
                            draft.points.push(point);
                        }
                    }
                    let done = response.drag_stopped_by(egui::PointerButton::Primary);
                    let valid = if draft.tool.is_box() {
                        draft.points.len() == 2
                            && Rect::from_two_pos(screen(draft.points[0]), screen(draft.points[1]))
                                .size()
                                .min_elem()
                                >= 2.
                    } else {
                        draft.tool == Tool::Brush || Shape::polygon(&draft.points).is_some()
                    };
                    if done && !valid {
                        draft.points.clear();
                    }
                    self.update_selection(size);
                    if done && valid && self.drawing.as_ref().is_some_and(|d| d.tool == Tool::Brush)
                    {
                        self.finish_brush_stroke();
                    } else if done && valid {
                        self.stop_selection(false);
                    }
                    ui.ctx().request_repaint();
                }
                return true;
            }
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let point = to_image(image, pos);
                let first = draft
                    .points
                    .first()
                    .is_some_and(|p| screen(*p).distance(pos) < 9.);
                // egui counts rapid clicks anywhere in the window. Only two
                // clicks at the same spot in this draft should finish it.
                let now = ui.input(|i| i.time);
                let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
                let repeat = self
                    .last_polygon_click
                    .replace((pos, now))
                    .is_some_and(|(last, time)| now - time < delay && last.distance(pos) < 7.);
                let done = (first || repeat) && Shape::polygon(&draft.points).is_some();
                if !done
                    && draft
                        .points
                        .last()
                        .is_none_or(|p| screen(*p).distance(screen(point)) > 2.)
                {
                    draft.points.push(point);
                }
                self.update_selection(size);
                if done {
                    self.stop_selection(false);
                }
                ui.ctx().request_repaint();
            }
            return true;
        }

        let mut points = area.vertices(size);
        if points.is_empty() || !area.visible || area.effect.healing() {
            self.vertex = None;
            return false;
        }
        let hit = |pos: Pos2| points.iter().position(|p| screen(*p).distance(pos) < 7.);
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            self.vertex = hit(pos);
        }
        if let Some(idx) = self.vertex {
            if let Some(pos) = response.interact_pointer_pos() {
                points[idx] = normalized(pos);
                area.set_vertices(&points, size);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.vertex = None;
            }
            return true;
        }
        if response.hover_pos().is_some_and(|pos| hit(pos).is_some()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
            return true;
        }
        false
    }

    pub(super) fn paint_draft(&self, ui: &egui::Ui, image: Rect, hover: Option<Pos2>) {
        let Some(draft) = &self.drawing else { return };
        if matches!(draft.tool, Tool::Wand | Tool::Brush) {
            return;
        }
        let mut points: Vec<_> = draft
            .points
            .iter()
            .map(|p| image.min + p.to_vec2() * image.size())
            .collect();
        let painter = ui.painter();
        let ink = if draft.mode == SelectionMode::Subtract {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().selection.stroke.color
        };
        if draft.tool.is_box() {
            if let [a, b] = points.as_slice() {
                let shape = if draft.tool == Tool::Ellipse {
                    Shape::Ellipse
                } else {
                    Shape::Rectangle
                };
                let rect = Rect::from_two_pos(*a, *b);
                shape.outline(
                    painter,
                    rect,
                    Stroke::new(3_f32, Color32::from_black_alpha(150)),
                );
                shape.outline(painter, rect, Stroke::new(1.5_f32, ink));
            }
            return;
        }
        if draft.tool == Tool::Polygon {
            for (idx, p) in points.iter().enumerate() {
                painter.circle(
                    *p,
                    if idx == 0 { 6. } else { 4. },
                    ink,
                    (1.5, Color32::WHITE),
                );
            }
        }
        if let Some(pos) = hover {
            points.push(pos);
        }
        if points.len() > 1 {
            painter.add(egui::Shape::line(
                points.clone(),
                (3., Color32::from_black_alpha(155)),
            ));
            painter.add(egui::Shape::line(points, (1.5, Color32::WHITE)));
        }
    }

    pub(super) fn actions(&mut self, ui: &mut egui::Ui, size: [u32; 2]) -> bool {
        let mut crop = false;
        let reveal = self.reveal.take();
        let mut choice = None;
        let compact = ui.ctx().content_rect().height() < 500.;
        let height = if compact { 30. } else { 42. };
        egui::ScrollArea::horizontal()
            .id_salt("edit-area-strip")
            .auto_shrink([false, true])
            .max_height(height + 6.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    if self.photo_crop.is_some() {
                        crop = ui
                            .add(ActionButton::new(Glyph::Crop, "Crop Image").active(true))
                            .clicked();
                    }
                    for (idx, area) in self.areas.iter().enumerate() {
                        let (_, name) = area.effect.description();
                        let label = format!(
                            "{}  {}",
                            idx + 1,
                            if area.name.trim().is_empty() {
                                &name
                            } else {
                                &area.name
                            }
                        );
                        let font = egui::FontId::proportional(12.);
                        let width = (ui
                            .painter()
                            .layout_no_wrap(label.clone(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                            + height
                            + 20.)
                            .clamp(105., 205.);
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
                        let selected = idx == self.active;
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                true,
                                selected,
                                &label,
                            )
                        });
                        if reveal == Some(idx) {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.clicked() {
                            choice = Some(idx);
                        }
                        if ui.is_rect_visible(rect) {
                            let v = ui.visuals();
                            let accent = v.selection.stroke.color;
                            let fill = if selected {
                                v.selection.bg_fill
                            } else if response.hovered() {
                                v.widgets.hovered.bg_fill
                            } else {
                                v.faint_bg_color
                            };
                            ui.painter().rect_filled(rect, 7., fill);
                            ui.painter().rect_stroke(
                                rect,
                                7.,
                                if selected {
                                    Stroke::new(1.5_f32, accent)
                                } else {
                                    v.widgets.noninteractive.bg_stroke
                                },
                                egui::StrokeKind::Inside,
                            );
                            let thumb = Rect::from_min_size(
                                rect.min + Vec2::splat(4.),
                                Vec2::splat(height - 8.),
                            );
                            let target = area.world_bounds(size);
                            let aspect = target.aspect_ratio() * size[0] as f32 / size[1] as f32;
                            let preview = Rect::from_center_size(
                                thumb.center(),
                                fit_aspect(thumb.size(), aspect),
                            );
                            let image_size = preview.size() / target.size();
                            let image = Rect::from_min_size(
                                preview.min - target.min.to_vec2() * image_size,
                                image_size,
                            );
                            if area.effect.composite() && area.visible && area.effect.active() {
                                if let Some(id) = self.toolbar.composed_texture() {
                                    ui.painter().with_clip_rect(preview).image(
                                        id,
                                        image,
                                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                        Color32::WHITE,
                                    );
                                }
                            } else if area.effect.active() {
                                area.effect.paint(
                                    &ui.painter().with_clip_rect(thumb),
                                    image,
                                    from_image(image, area.fitted(size)),
                                );
                            } else {
                                area.draw_outline(
                                    &ui.painter().with_clip_rect(thumb),
                                    from_image(image, area.fitted(size)),
                                    Stroke::new(1.5_f32, accent),
                                );
                            }
                            let ink = if area.visible {
                                v.text_color()
                            } else {
                                v.weak_text_color()
                            };
                            if area.locked {
                                let badge = Rect::from_center_size(
                                    pos2(rect.right() - 12., rect.center().y),
                                    Vec2::splat(16.),
                                );
                                crate::viewer::panel_ui::glyph(
                                    ui,
                                    badge,
                                    Glyph::Lock(true),
                                    accent,
                                );
                            }
                            let text = Rect::from_min_max(
                                pos2(thumb.right() + 6., rect.top()),
                                rect.right_bottom() - vec2(if area.locked { 23. } else { 5. }, 0.),
                            );
                            let galley =
                                ui.painter().layout(label.clone(), font, ink, f32::INFINITY);
                            ui.painter().with_clip_rect(text).galley(
                                text.left_center() - vec2(0., galley.size().y * 0.5),
                                galley,
                                ink,
                            );
                            if !area.visible {
                                ui.painter().line_segment(
                                    [thumb.left_bottom(), thumb.right_top()],
                                    (2., ink),
                                );
                            }
                        }
                        response.on_hover_text(format!(
                            "{} · {}",
                            label,
                            tr(area.effect.shape.name())
                        ));
                    }
                });
            });
        if let Some(idx) = choice {
            self.activate(idx);
        }
        ui.add_space(4.);
        crop
    }
}
