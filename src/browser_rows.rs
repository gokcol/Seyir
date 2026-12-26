//! The same thumbnail rows and selection order in the folder panel and the collage editor.
use super::{Entry, Glyph, ThumbnailCache, Vec2, egui, gallery, panel_ui, path_name, picks_panel};
use std::path::PathBuf;

pub(super) struct Rows<'a> {
    pub thumbnails: &'a ThumbnailCache,
    pub marks: gallery::Marks<'a>,
    pub picks: bool,
    pub drag: bool,
    pub thumb_side: f32,
    pub height: f32,
}
impl Rows<'_> {
    pub fn row(
        &self,
        ui: &mut egui::Ui,
        entry: &Entry,
        selected: bool,
        marked: bool,
        missing: &mut Vec<PathBuf>,
    ) -> (egui::Response, bool) {
        let thumb_side = self.thumb_side;
        let rejected = self.marks.rejected.contains(&entry.path);
        let mut checked = false;
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), self.height),
            if self.drag && !entry.directory {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::click()
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                self.thumbnails.label(&entry.path, &entry.name),
            )
        });
        let visuals = ui.visuals();
        if marked {
            let (fill, stroke) = crate::theme::photo_style(ui, &response, selected, true);
            ui.painter()
                .rect(rect, 9., fill, stroke, egui::StrokeKind::Inside);
        } else {
            panel_ui::browser_row(ui, rect, &response, selected);
        }
        let preview = egui::Rect::from_center_size(
            rect.left_center() + egui::vec2(9. + thumb_side * 0.5, 0.),
            Vec2::splat(thumb_side),
        );
        if entry.directory {
            panel_ui::folder_art(ui, preview);
        } else if self.thumbnails.online_only(&entry.path) {
            panel_ui::cloud_preview(ui, preview);
        } else if let Some(texture) = self.thumbnails.texture(&entry.path) {
            let factor = thumb_side / texture.size_vec2().max_elem();
            let fitted =
                egui::Rect::from_center_size(preview.center(), texture.size_vec2() * factor);
            egui::Image::new(texture)
                .corner_radius(5)
                .paint_at(ui, fitted);
        } else {
            ui.painter().rect_filled(preview, 6, visuals.panel_fill);
            panel_ui::glyph(
                ui,
                preview.shrink(7.),
                Glyph::Image,
                visuals.weak_text_color(),
            );
        }
        if !entry.directory
            && missing.len() < 6
            && self
                .thumbnails
                .needs(&entry.path, thumb_side * ui.ctx().pixels_per_point())
        {
            missing.push(entry.path.clone());
        }

        if entry.edited {
            let mut space = preview;
            if preview.width() < 36. {
                space.min.y = preview.bottom() - 20.;
            }
            gallery::edit_badge(ui, space);
        }
        if !self.picks && (self.marks.picks.contains(&entry.path) || rejected) {
            gallery::badge(ui, preview, rejected, 1.);
        }
        let trailing = if (self.picks || self.drag) && !entry.directory {
            if picks_panel::check(ui, rect, marked, &entry.name).clicked() {
                checked = true;
            }
            32.
        } else if entry.directory {
            22.
        } else {
            8.
        };
        let mut name_rect = egui::Rect::from_min_max(
            rect.left_top() + egui::vec2(19. + thumb_side, 0.),
            rect.right_bottom() - egui::vec2(trailing, 0.),
        );
        if self.picks
            && let Some(parent) = entry.path.parent()
        {
            let mut detail = name_rect;
            detail.min.y = name_rect.center().y;
            name_rect.max.y = detail.min.y;
            panel_ui::clipped_text(
                ui,
                detail,
                &path_name(parent),
                11.,
                visuals.weak_text_color(),
            );
        }
        panel_ui::clipped_text(ui, name_rect, &entry.name, 12.5, visuals.text_color());
        if entry.directory {
            let marker = egui::Rect::from_center_size(
                rect.right_center() - egui::vec2(10., 0.),
                Vec2::splat(14.),
            );
            panel_ui::glyph(ui, marker, Glyph::Chevron, visuals.weak_text_color());
        }

        (response, checked)
    }
}

// Right-clicking or dragging a different row acts on that photo alone.
pub(super) fn photos(
    entries: &[Entry],
    selection: &gallery::Selection,
    target: Option<usize>,
) -> Vec<PathBuf> {
    if let Some(i) = target
        && !selection.indices.contains(&i)
    {
        return entries
            .get(i)
            .filter(|e| !e.directory)
            .map(|e| e.path.clone())
            .into_iter()
            .collect();
    }
    selection
        .indices
        .iter()
        .filter_map(|&i| entries.get(i))
        .filter(|e| !e.directory)
        .map(|e| e.path.clone())
        .collect()
}
