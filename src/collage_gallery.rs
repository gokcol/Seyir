//! Layout previews and history are local to the collage. No pixels are copied
//! into the undo stack, just photo paths, framing and layout settings.
use super::*;

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Plan>,
    redo: Vec<Plan>,
    dragging: bool,
    typing: bool,
}

impl History {
    pub(super) fn push(&mut self, plan: Plan) {
        if self.undo.len() == 40 {
            self.undo.remove(0);
        }
        self.undo.push(plan);
        self.redo.clear();
        self.dragging = false;
        self.typing = false;
    }

    pub(super) fn record(&mut self, ctx: &egui::Context, before: Plan, after: &Plan) {
        let down = ctx.input(|i| i.pointer.primary_down());
        let editing = super::super::native_menu::text_focused(ctx);
        if before != *after {
            let typing = editing
                && (before.title != after.title
                    || before
                        .photos
                        .iter()
                        .zip(&after.photos)
                        .any(|(a, b)| a.text.words != b.text.words));
            if !(self.dragging || typing && self.typing) {
                self.push(before);
            }
            self.typing = typing;
            self.dragging = down;
        }
        self.dragging &= down;
        self.typing &= editing;
    }
}

impl Editor {
    pub(super) fn rounding(&self, template: Template, rect: Rect) -> egui::CornerRadius {
        let [top, bottom] = template
            .radii(rect, self.plan.corners)
            .map(|r| r.round() as u8);
        egui::CornerRadius {
            nw: top,
            ne: top,
            sw: bottom,
            se: bottom,
        }
    }

    pub(super) fn shuffle(&mut self) {
        let photos = &mut self.plan.photos;
        if photos.len() < 2 {
            return;
        }
        let selected = photos[self.selected].path.clone();
        let original = photos.clone();
        fastrand::shuffle(photos);
        if *photos == original {
            photos.rotate_left(1);
        }
        self.selected = photos.iter().position(|p| p.path == selected).unwrap();
        self.selection = Default::default();
        self.reframing = false;
        self.dragged = None;
        self.text_drag = None;
    }

    pub(super) fn step_history(&mut self, redo: bool) -> bool {
        let history = &mut self.history;
        let (from, to) = if redo {
            (&mut history.redo, &mut history.undo)
        } else {
            (&mut history.undo, &mut history.redo)
        };
        let Some(plan) = from.pop() else { return false };
        let previous = std::mem::replace(&mut self.plan, plan);
        self.selected = previous
            .photos
            .get(self.selected)
            .and_then(|selected| {
                self.plan
                    .photos
                    .iter()
                    .position(|photo| photo.path == selected.path)
            })
            .unwrap_or(0);
        to.push(previous);
        self.selection = Default::default();
        self.dragged = None;
        self.text_drag = None;
        self.reframing = false;
        self.message = None;
        history.typing = false;
        history.dragging = false;
        self.sync();
        true
    }

    pub(super) fn history_controls(&mut self, ui: &mut Ui, locked: bool) -> bool {
        let mut undo = ui
            .add_enabled(
                !self.history.undo.is_empty(),
                ActionButton::new(Glyph::Undo, "Undo").compact(true),
            )
            .on_hover_text(tr("Undo"))
            .clicked();
        let mut redo = ui
            .add_enabled(
                !self.history.redo.is_empty(),
                ActionButton::new(Glyph::Redo, "Redo").compact(true),
            )
            .on_hover_text(tr("Redo"))
            .clicked();
        if !locked
            && !super::super::native_menu::text_focused(ui.ctx())
            && !egui::Popup::is_any_open(ui.ctx())
        {
            ui.input_mut(|i| {
                for command in [egui::Modifiers::COMMAND, egui::Modifiers::CTRL] {
                    redo |= i.consume_key(command | egui::Modifiers::SHIFT, egui::Key::Z)
                        || i.consume_key(command, egui::Key::Y);
                    undo |= i.consume_key(command, egui::Key::Z);
                }
            });
        }
        let replay = (undo || redo) && self.step_history(redo);
        let compact = ui.available_width() < 430.;
        if ui
            .add_enabled(
                self.plan.photos.len() > 1,
                ActionButton::new(Glyph::Swap, "Shuffle photos").compact(compact),
            )
            .on_hover_text(tr("Shuffle photos"))
            .clicked()
        {
            self.shuffle();
        }
        replay
    }

    fn card(&mut self, ui: &mut Ui, rect: Rect, template: Option<Template>) {
        let chosen = template == Some(self.plan.template);
        let label = tr(template.map_or("All templates", Template::label));
        let resp = ui.interact(rect, ui.id().with(template), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                chosen,
                label,
            )
        });
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        let color = if chosen || template.is_none() {
            accent
        } else {
            v.text_color()
        };
        let fill = if chosen {
            v.selection.bg_fill
        } else if resp.hovered() {
            v.widgets.hovered.bg_fill
        } else {
            v.window_fill.lerp_to_gamma(v.text_color(), 0.045)
        };
        ui.painter().rect_filled(rect, 9, fill);
        if chosen || resp.has_focus() || resp.hovered() {
            ui.painter().rect_stroke(
                rect,
                9,
                (if chosen { 1.7 } else { 1. }, accent),
                StrokeKind::Inside,
            );
        }
        let mut sample = rect.shrink(if rect.height() < 48. { 3. } else { 7. });
        sample.max.y -= 17.;
        if let Some(template) = template {
            let layout = self.paint(ui, template, sample);
            self.paint_mask(ui, layout.paper, layout.cutout);
        } else {
            panel_ui::glyph(
                ui,
                Rect::from_center_size(sample.center(), Vec2::splat(28.)),
                Glyph::Grid,
                accent,
            );
        }
        let caption = if template.is_none() {
            format!("{} {}", tr("All"), Template::ALL.len())
        } else {
            label.to_owned()
        };
        ui.painter().with_clip_rect(rect).text(
            rect.center_bottom() - vec2(0., 5.),
            Align2::CENTER_BOTTOM,
            &caption,
            FontId::proportional(theme::caption_size(
                ui,
                &caption,
                if self.gallery { 13. } else { 12. },
                rect.width() - 6.,
            )),
            color,
        );
        if let Some(t) = template
            && self.template_star(ui, rect, t, resp.hovered())
        {
            return;
        }
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if template == Some(Template::Custom) {
                tr("Design your own")
            } else {
                label
            })
            .clicked()
        {
            if let Some(t) = template {
                self.plan.choose_template(t);
                self.designer.editing = t == Template::Custom;
                self.strip_view = None;
            }
            self.gallery = template.is_none();
            self.reframing = false;
        }
    }

    fn template_strip(&mut self, ui: &mut Ui, bounds: Rect) {
        let compact = bounds.width() < 430.;
        let gap = if compact { 4. } else { 5. };
        let arrow_width = 28.;
        let mut all = bounds;
        all.min.x = all.right() - if compact { 64. } else { 72. };
        let mut viewport = bounds;
        viewport.min.x += arrow_width + gap;
        viewport.max.x = all.left() - arrow_width - 2. * gap;
        let columns = ((viewport.width() + gap) / 94.).floor().max(3.);
        let stride = (viewport.width() + gap) / columns;
        let width = stride - gap;

        // Reveal a new selection (including gallery, Undo and Redo) once. Scrolling
        // away from it must leave the large preview and the edit history alone.
        let view = (self.plan.template, viewport.width());
        let focus = if self.strip_view.replace(view) != Some(view) {
            self.ordered_templates()
                .iter()
                .position(|&t| t == self.plan.template)
        } else {
            None
        };
        let mut strip = ui.new_child(egui::UiBuilder::new().max_rect(viewport));
        strip.shrink_clip_rect(viewport);
        strip.style_mut().always_scroll_the_only_direction = true;
        let scroll = crate::gallery::horizontal_list(&strip, "layouts", focus, width, gap)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut strip, |ui| {
                let length = Template::ALL.len() as f32 * stride - gap;
                ui.set_min_size(vec2(length, bounds.height()));
                let origin = ui.min_rect().min;
                for (i, t) in self.ordered_templates().into_iter().enumerate() {
                    let cell = Rect::from_min_size(
                        origin + vec2(i as f32 * stride, 0.),
                        vec2(width, bounds.height()),
                    );
                    if ui.is_rect_visible(cell) {
                        self.card(ui, cell, Some(t));
                    }
                }
            });

        let mut state = scroll.state;
        let end = (scroll.content_size.x - scroll.inner_rect.width()).max(0.);
        let mut arrow = |x, glyph, label, enabled| {
            let rect = Rect::from_min_size(
                egui::pos2(x, bounds.center().y - 15.),
                vec2(arrow_width, 30.),
            );
            ui.new_child(egui::UiBuilder::new().max_rect(rect))
                .add_enabled(enabled, ActionButton::new(glyph, label).compact(true))
                .on_hover_text(tr(label))
                .clicked()
        };
        let prev = arrow(
            bounds.left(),
            Glyph::Previous,
            "Previous templates",
            state.offset.x > 0.5,
        );
        let next = arrow(
            viewport.right() + gap,
            Glyph::Next,
            "Next templates",
            state.offset.x < end - 0.5,
        );
        if prev || next {
            let first = (state.offset.x / stride).round();
            let target = if next {
                first + columns
            } else {
                first - columns
            };
            state.offset.x = (target * stride).clamp(0., end);
            state.store(ui.ctx(), scroll.id);
            ui.ctx().request_repaint();
        }
        self.card(ui, all, None);
    }

    pub(super) fn templates(&mut self, ui: &mut Ui, bounds: Rect) {
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("templates", self.gallery))
                .max_rect(bounds),
        );
        if !self.gallery {
            self.template_strip(&mut ui, bounds);
            return;
        }
        ui.horizontal(|ui| {
            ui.heading(tr("All templates"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        ActionButton::new(Glyph::Previous, "Back to collage")
                            .compact(bounds.width() < 500.),
                    )
                    .on_hover_text(tr("Back to collage"))
                    .clicked()
                {
                    self.gallery = false;
                }
            });
        });
        let area = ui.available_rect_before_wrap();
        let gap = 6.;
        let columns = if area.width() >= 650. {
            7
        } else if area.width() >= 480. {
            5
        } else {
            4
        };
        let lines = Template::ALL.len().div_ceil(columns);
        let step = (area.size() + Vec2::splat(gap)) / vec2(columns as f32, lines as f32);
        let cell = |i: usize| {
            Rect::from_min_size(
                area.min + step * vec2((i % columns) as f32, (i / columns) as f32),
                step - Vec2::splat(gap),
            )
        };
        for (i, t) in self.ordered_templates().into_iter().enumerate() {
            self.card(&mut ui, cell(i), Some(t));
        }
    }
}
