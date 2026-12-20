//! A movable before/after divider. No changes to the active photo or edit history.
use super::{Canvas, Viewer, panel_ui, view_tools::pill};
use crate::{i18n::tr, theme};
use eframe::egui::{self, Color32, Rect, Stroke, pos2, vec2};

impl Viewer {
    pub(super) fn paint_split(&mut self, ui: &mut egui::Ui, view: Rect, input: bool) {
        let (Some(mut fraction), Some(original), Some(texture)) =
            (self.tools.split, &self.original, &self.tools.original)
        else {
            return;
        };
        if view.width() < 64. || view.height() < 60. {
            return;
        }
        let id = ui.make_persistent_id("before-after");
        let x = |fraction: f32| view.left() + fraction * view.width();
        let hit =
            Rect::from_center_size(pos2(x(fraction), view.center().y), vec2(28., view.height()))
                .intersect(view);
        if input {
            let response = ui
                .interact(hit, id, egui::Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, tr("Split comparison"))
            });
            if response.double_clicked() {
                fraction = 0.5
            } else if response.is_pointer_button_down_on()
                && let Some(pos) = response.interact_pointer_pos()
            {
                fraction = ((pos.x - view.left()) / view.width()).clamp(0.02, 0.98);
            }
            self.tools.split = Some(fraction);
        }
        let edge = x(fraction);
        let left = Rect::from_min_max(view.min, pos2(edge, view.bottom()));
        let painter = ui.painter().with_clip_rect(view);
        // Clear this half first so transparent source pixels cannot show the edit beneath.
        painter.rect_filled(left, 0, theme::canvas(ui.ctx()));
        let mut before = Canvas::default();
        let dims = original.pixels.dimensions();
        if self
            .picture
            .as_ref()
            .is_some_and(|(photo, _)| photo.pixels.dimensions() == dims)
            && self.canvas.angle == 0.
        {
            before.sync_view(&self.canvas);
        }
        before.paint_region(ui, texture.id(), [dims.0, dims.1], view, left);
        painter.vline(
            edge,
            view.y_range(),
            Stroke::new(3_f32, Color32::from_black_alpha(115)),
        );
        painter.vline(edge, view.y_range(), Stroke::new(1.4_f32, Color32::WHITE));
        let handle = pos2(edge, view.center().y);
        painter.circle(
            handle,
            14.,
            ui.visuals().window_fill(),
            Stroke::new(1_f32, ui.visuals().window_stroke.color),
        );
        for direction in [-1., 1.] {
            let points = [vec2(3.5, -4.), vec2(7., 0.), vec2(3.5, 4.)]
                .map(|p| handle + vec2(p.x * direction, p.y));
            painter.add(egui::Shape::line(
                points.to_vec(),
                Stroke::new(1.7_f32, ui.visuals().text_color()),
            ));
        }
        let y = view.top()
            + if self.tools.info {
                view.height() * 0.74
            } else {
                25.
            };
        for (label, side, reserve) in [
            ("Original", left, 0.),
            (
                "Edited",
                Rect::from_min_max(pos2(edge, view.top()), view.max),
                44.,
            ),
        ] {
            let text = tr(label);
            let w = painter
                .layout_no_wrap(text.into(), egui::FontId::proportional(13.), Color32::WHITE)
                .size()
                .x
                + 36.;
            if w + reserve < side.width() {
                let center = if side == left {
                    edge - w * 0.5
                } else {
                    edge + w * 0.5
                };
                pill(ui, pos2(center, y), text, 1.);
            }
        }
        let button = Rect::from_center_size(view.right_top() + vec2(-25., 25.), vec2(28., 28.));
        painter.circle_filled(button.center(), 14., ui.visuals().window_fill());
        panel_ui::glyph(
            ui,
            button.shrink(6.),
            panel_ui::Glyph::Close,
            ui.visuals().text_color(),
        );
        if input {
            let close = ui.interact(button, id.with("close"), egui::Sense::click());
            close.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("End Compare"))
            });
            if close
                .on_hover_text(format!("{}  ·  Esc", tr("End Compare")))
                .clicked()
            {
                self.tools.split = None;
            }
        }
    }
}
