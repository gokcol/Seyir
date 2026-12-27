//! The live area strip and point-by-point polygon editing.
use super::*;
use crate::viewer::region_effect::Shape;

impl Area {
    pub(super) fn contains(&self, size: [u32; 2], p: Pos2) -> bool {
        self.visible
            && !self.full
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

    /// Keep only the targets scrollable. The adjacent area commands have their
    /// own space even when this row contains dozens of named selections.
    pub(super) fn target_strip(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        texture: egui::TextureId,
        height: f32,
    ) -> bool {
        let width = ui.available_width();
        ui.shrink_clip_rect(ui.available_rect_before_wrap());
        let reveal = self.reveal.take();
        let preview = TargetPreview {
            original: texture,
            source: vec2(size[0] as f32, size[1] as f32),
            size: self.frame(size).size,
            angle: self.angle().to_radians(),
            composed: self.toolbar.composed_texture(),
        };
        let mut crop = false;
        let mut choice = None;
        egui::ScrollArea::horizontal()
            .id_salt("edit-area-strip")
            .min_scrolled_width(0.)
            .max_width(width)
            .max_height(height)
            .auto_shrink([true, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .animated(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let start = ui.next_widget_position().x;
                if self.photo_crop.is_some() {
                    let button = ActionButton::new(Glyph::Crop, "Crop Image").active(true);
                    let button = button.compact(button.width(ui) > width);
                    crop = ui
                        .add_sized(vec2(button.width(ui).min(width), height), button)
                        .clicked();
                }
                for (idx, area) in self.areas.iter().enumerate() {
                    let (_, name) = area.effect.description();
                    let label = self.area_label(idx, &name);
                    let selected = idx == self.active;
                    let response = preview.chip(ui, area, &label, selected, vec2(width, height));
                    if selected {
                        // Observe unscrolled geometry so a resize or rename reveals
                        // the active chip without fighting manual scrolling.
                        let key = ui.id().with("active-target-bounds");
                        let bounds = (
                            idx,
                            width,
                            (response.rect.left() - start).round(),
                            response.rect.width(),
                        );
                        let changed = ui.data_mut(|data| {
                            let old = data.get_temp(key);
                            data.insert_temp(key, bounds);
                            old != Some(bounds)
                        });
                        if reveal == Some(idx) || changed {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                    }
                    if response.clicked() {
                        choice = Some(idx);
                    }
                    response
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("{} · {}", label, tr(area.effect.shape.name())));
                }
            });
        if let Some(idx) = choice {
            self.activate(idx);
        }
        crop
    }
}

struct TargetPreview {
    original: egui::TextureId,
    source: Vec2,
    size: [u32; 2],
    angle: f32,
    composed: Option<egui::TextureId>,
}

impl TargetPreview {
    fn chip(
        &self,
        ui: &mut egui::Ui,
        area: &Area,
        label: &str,
        selected: bool,
        space: Vec2,
    ) -> egui::Response {
        use crate::viewer::panel_ui::{clipped_text, glyph};
        let locked = area.locked && !area.full;
        let narrow = space.x < 110.;
        let thumb_width = if narrow {
            22.
        } else if area.full {
            34.
        } else {
            26.
        };
        let left = 5. + thumb_width + if narrow { 5. } else { 7. };
        let right = if locked { 24. } else { 9. };
        let text_width = ui
            .painter()
            .layout_no_wrap(
                label.into(),
                egui::FontId::proportional(12.5),
                Color32::WHITE,
            )
            .size()
            .x;
        let width = (left + text_width + right)
            .ceil()
            .clamp(78., 205.)
            .min(space.x);
        let (rect, response) = ui.allocate_exact_size(vec2(width, space.y), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                response.enabled(),
                selected,
                label,
            )
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let v = ui.visuals();
        let accent = area_inventory::scope_accent(v.dark_mode, area.full);
        let surface = v.window_fill();
        let (fill, border) = if selected || response.has_focus() {
            (
                surface.lerp_to_gamma(accent, 0.10),
                Stroke::new(1.5_f32, surface.lerp_to_gamma(accent, 0.76)),
            )
        } else if response.hovered() {
            (
                surface.lerp_to_gamma(accent, 0.06),
                Stroke::new(1_f32, surface.lerp_to_gamma(accent, 0.48)),
            )
        } else {
            (surface, v.window_stroke)
        };
        ui.painter()
            .rect(rect, 9, fill, border, egui::StrokeKind::Inside);
        let thumb = Rect::from_center_size(
            pos2(rect.left() + 5. + thumb_width * 0.5, rect.center().y),
            vec2(thumb_width, (space.y - 10.).min(23.)),
        );
        self.thumbnail(ui, area, thumb, accent, fill);
        let ink = if !area.visible {
            v.weak_text_color()
        } else if selected {
            accent
        } else {
            v.text_color()
        };
        if !area.visible {
            ui.painter()
                .line_segment([thumb.left_bottom(), thumb.right_top()], (2., ink));
        }
        if locked {
            let badge =
                Rect::from_center_size(pos2(rect.right() - 13., rect.center().y), Vec2::splat(16.));
            glyph(ui, badge, Glyph::Lock(true), accent);
        }
        let text = Rect::from_min_max(rect.min + vec2(left, 0.), rect.max - vec2(right, 0.));
        clipped_text(ui, text, label, 12.5, ink);
        response
    }

    fn thumbnail(&self, ui: &egui::Ui, area: &Area, thumb: Rect, accent: Color32, fill: Color32) {
        let canvas = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let target = area.world_bounds(self.size).intersect(canvas);
        if !target.is_positive() {
            return;
        }
        let aspect = target.aspect_ratio() * self.size[0] as f32 / self.size[1] as f32;
        let preview = Rect::from_center_size(thumb.center(), fit_aspect(thumb.size(), aspect));
        let image_size = preview.size() / target.size();
        let image =
            Rect::from_min_size(preview.min - target.min.to_vec2() * image_size, image_size);
        let painter = ui.painter().with_clip_rect(preview);
        // The composition is already oriented. The source texture is not.
        // Reuse both directly, including before the first preview is ready.
        if self.composed.is_some() || self.angle == 0. {
            egui::Image::new((self.composed.unwrap_or(self.original), preview.size()))
                .uv(target)
                .corner_radius(5)
                .paint_at(ui, preview);
        } else {
            let source = self.source * (image.width() / self.size[0] as f32);
            let mut mesh = egui::Mesh::with_texture(self.original);
            mesh.add_rect_with_uv(
                Rect::from_center_size(image.center(), source),
                canvas,
                Color32::WHITE,
            );
            mesh.rotate(egui::emath::Rot2::from_angle(self.angle), image.center());
            painter.add(mesh);
        }
        let selection = from_image(image, area.fitted(self.size));
        if !area.full && !area.effect.active() {
            area.draw_outline(&painter, selection, Stroke::new(1.5_f32, accent));
        } else if self.composed.is_none() && !area.effect.composite() && area.visible {
            area.effect.paint(&painter, image, selection);
        }
        // Round the clipped corners of rotated textures and live overlays too.
        ui.painter()
            .rect_stroke(preview, 5, (2.5, fill), egui::StrokeKind::Outside);
    }
}

#[test]
fn target_chips_show_the_source_before_edits_and_distinguish_both_scopes() {
    use crate::viewer::region_effect::Mode;
    let texture = egui::TextureId::Managed(951);
    for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
        let ctx = egui::Context::default();
        ctx.set_visuals(visuals);
        let mut editor = CropSelection::new(0.);
        let image = image::RgbaImage::new(96, 64);
        editor.set_effect(RegionEffect::new(&ctx, &image, 0., Mode::Select).unwrap());
        editor.start_full(false);
        editor.add_area(false);
        editor.areas[1].locked = true;
        for active in [0, 1] {
            editor.activate(active);
            let out = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = Rect::from_min_size(ui.min_rect().min, vec2(460., 36.));
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(row)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    assert!(!editor.target_strip(&mut child, [96, 64], texture, row.height()));
                    assert!(child.min_rect().width() < row.width());
                });
            });
            let thumbs = out
                .shapes
                .iter()
                .filter(|s| s.shape.texture_id() == texture);
            assert_eq!(thumbs.count(), 2);
            let chips: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.height() == 36. => Some(r),
                    _ => None,
                })
                .collect();
            assert_eq!(chips.len(), 2);
            let selected = chips[active].stroke;
            assert!(selected.width > chips[1 - active].stroke.width);
            assert_eq!(selected.color.b() > selected.color.r(), active == 0);
        }
    }
}
