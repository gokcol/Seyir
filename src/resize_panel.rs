//! Visual sizing controls shared by Resize Image, Copy Resized and Save As.
use super::{
    ExportImage, ExportKind, ExportOptions, Size, canvas, output,
    panel_ui::{self, ActionButton, Glyph},
    path_name,
};
use crate::i18n::tr;
use crate::theme;
use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};
use std::sync::Arc;

#[path = "resize_estimate.rs"]
mod estimate;
use estimate::{FileSizes, Request};

impl ExportOptions {
    pub(super) fn show(&mut self, ui: &mut Ui, favourites: &[std::path::PathBuf]) -> bool {
        let (title, submit, icon) = match self.kind {
            ExportKind::Resize => ("Resize Image", "Apply Resize", Glyph::Resize),
            ExportKind::Copy => ("Copy Image", "Copy", Glyph::Copy),
            ExportKind::SaveAs => ("Save Image As", "Choose File…", Glyph::Export),
        };
        let resize = matches!(self.kind, ExportKind::Resize);
        ui.set_width(if resize { 404. } else { 360. });
        let compact =
            ui.ctx().content_rect().height() < 520. && matches!(self.kind, ExportKind::SaveAs);
        let tight = resize && ui.ctx().content_rect().height() < COMPACT_HEIGHT;
        ui.spacing_mut().item_spacing = vec2(
            6.,
            if tight {
                4.
            } else if compact {
                5.
            } else {
                9.
            },
        );
        let path = &self.image.path;
        let name = if path.as_os_str().is_empty() {
            tr("Clipboard image").to_owned()
        } else {
            path_name(path)
        };
        panel_ui::dialog_header(ui, |ui| {
            panel_ui::title(ui, icon, title, Some((&name, &path.display().to_string())));
        });
        if let Some(proof) = &mut self.proof {
            if proof.show(ui) {
                self.proof = None;
            }
            return false;
        }
        let pixels = &self.image.source.pixels;
        let current = canvas::oriented_size(pixels.dimensions(), self.image.angle);
        let save = matches!(self.kind, ExportKind::SaveAs);
        if save {
            super::sharing::recipes(
                ui,
                &mut self.size,
                &mut self.ext,
                &mut self.sharing,
                favourites,
                &mut self.destination,
            );
            if path.as_os_str().is_empty() {
                self.sharing.keep_metadata = false;
            }
            ui.horizontal_wrapped(|ui| {
                for (label, edge, icon) in [
                    ("Email", 1280, Glyph::Mail),
                    ("Social media", 2048, Glyph::Export),
                ] {
                    if ui
                        .add(ActionButton::new(icon, &format!("{} · {edge}", tr(label))))
                        .clicked()
                    {
                        self.size = output::Sharing::preset(edge, current);
                    }
                }
                if ui
                    .add(ActionButton::new(Glyph::Eye, "Export Preview").compact(true))
                    .clicked()
                {
                    self.proof = Some(super::sharing::Proof::photo(
                        ui.ctx(),
                        &self.image,
                        self.size,
                        self.sharing,
                        self.ext,
                        self.destination.path.clone(),
                    ));
                }
                let sharing = ui.add(
                    ActionButton::new(Glyph::Settings, "Sharing")
                        .compact(compact)
                        .toggle(self.sharing.keep_metadata || self.sharing.target_kb.is_some()),
                );
                egui::Popup::menu(&sharing)
                    .frame(theme::floating(ui.ctx()))
                    .show(|ui| {
                        super::sharing::settings(
                            ui,
                            &mut self.sharing,
                            !path.as_os_str().is_empty(),
                        );
                    });
            });
            if let Some(kb) = self.sharing.target_kb {
                ui.weak(format!("JPEG ≤ {kb} KB · {}", tr("Auto size")));
            }
        }
        let enabled = if resize {
            let panel = self
                .resize
                .get_or_insert_with(|| ResizePanel::new(ui.ctx(), &self.image));
            panel.show(ui, &self.image, &self.texture, current, &mut self.size)
        } else {
            let height = if compact { 80. } else { 128. };
            let (preview, summary) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            presets(ui, &mut self.size, current);
            size_controls(ui, &mut self.size);
            let result = output::preview_dimensions(pixels, self.image.angle, self.size);
            self.comparison(ui, preview, current, &result);
            summary.widget_info(|| {
                let label = match &result {
                    Ok((width, height)) => format!(
                        "{} by {} pixels to {width} by {height} pixels",
                        current.0, current.1
                    ),
                    Err(message) => message.clone(),
                };
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
            });
            result.is_ok()
        };
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let apply = ui
                .add_enabled_ui(enabled, |ui| {
                    panel_ui::dialog_button(ui, icon, submit, true)
                })
                .inner;
            if panel_ui::dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                ui.close();
            }
            apply.clicked()
        })
        .inner
    }

    fn comparison(
        &self,
        ui: &Ui,
        rect: Rect,
        current: (u32, u32),
        result: &Result<(u32, u32), String>,
    ) {
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        let painter = ui.painter();
        let mut left = rect;
        left.max.x = rect.center().x - 3.;
        let right = left.translate(vec2(left.width() + 6., 0.));
        painter.rect_filled(left, 12, v.panel_fill.lerp_to_gamma(v.text_color(), 0.04));
        painter.rect_filled(right, 12, v.selection.bg_fill);
        let arrow = rect.center();
        painter.circle_filled(arrow, 14., v.window_fill);
        painter.arrow(
            arrow - vec2(6., 0.),
            vec2(12., 0.),
            Stroke::new(1.7_f32, accent),
        );

        // Both previews use the same scale and the existing GPU texture.
        let target = result.as_ref().copied().unwrap_or(current);
        let longest = vec2(
            current.0.max(target.0) as f32,
            current.1.max(target.1) as f32,
        )
        .max(Vec2::splat(1.));
        let scale = (vec2(left.width() - 44., left.height() - 42.) / longest).min_elem();
        let source = &self.image.source.pixels;
        let image_size = vec2(source.width() as f32, source.height() as f32);
        let draw = |area: Rect, dims: (u32, u32), ink| {
            let center = area.center() - vec2(0., 10.);
            let factor = dims.0.max(dims.1) as f32 / current.0.max(current.1).max(1) as f32;
            let bounds =
                Rect::from_center_size(center, (image_size * scale * factor).max(Vec2::splat(1.)));
            egui::Image::new(&self.texture)
                .rotate(self.image.angle.to_radians(), Vec2::splat(0.5))
                .paint_at(ui, bounds);
            painter.text(
                area.center_bottom() - vec2(0., 15.),
                Align2::CENTER_CENTER,
                format!("{} × {} px", dims.0, dims.1),
                FontId::proportional(13.),
                ink,
            );
        };
        draw(left, current, v.weak_text_color());
        match result {
            Ok(dims) => draw(right, *dims, accent),
            Err(message) => {
                let text = painter.layout(
                    message.clone(),
                    FontId::proportional(12.),
                    v.error_fg_color,
                    right.width() - 42.,
                );
                painter.galley(right.center() - text.size() * 0.5, text, v.error_fg_color);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Mode {
    Percentage,
    Dimensions,
    FileSize,
}

const MB: u32 = 1_000_000;
const COMPACT_HEIGHT: f32 = 480.;

pub(super) struct ResizePanel {
    mode: Mode,
    manual: Size,
    allow_enlargement: bool,
    target_bytes: u32,
    megabytes: bool,
    sizes: FileSizes,
}

impl ResizePanel {
    fn new(ctx: &egui::Context, image: &ExportImage) -> Self {
        Self {
            mode: Mode::Percentage,
            manual: Size::Original,
            allow_enlargement: false,
            target_bytes: MB,
            megabytes: true,
            sizes: FileSizes::new(ctx, image),
        }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        image: &ExportImage,
        texture: &egui::TextureHandle,
        current: (u32, u32),
        size: &mut Size,
    ) -> bool {
        self.sizes.poll();
        let height = if ui.ctx().content_rect().height() < COMPACT_HEIGHT {
            112.
        } else {
            142.
        };
        let file_limit = self.sizes.original_bytes();
        let (preview, summary) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.columns(3, |cols| {
            for (col, (mode, icon, label)) in cols.iter_mut().zip([
                (Mode::Percentage, Glyph::Percent, "By Percentage"),
                (Mode::Dimensions, Glyph::Resize, "By Dimensions"),
                (Mode::FileSize, Glyph::Drive, "By File Size"),
            ]) {
                if panel_ui::dialog_tab(col, icon, label, self.mode == mode).clicked() {
                    self.mode = mode;
                }
            }
        });
        // Separate widget IDs keep keyboard edits and focus local to each mode.
        ui.push_id(self.mode, |ui| {
            // Keep the preview, tabs and Apply button stationary across modes.
            ui.spacing_mut().interact_size.y = 29.;
            ui.spacing_mut().item_spacing.y = 4.;
            ui.scope(|ui| {
                ui.set_min_height(110.);
                match self.mode {
                    Mode::Percentage => {
                        ui.add_space(27.);
                        percentage(ui, &mut self.manual, current, self.allow_enlargement);
                    }
                    Mode::Dimensions => {
                        dimensions(ui, &mut self.manual, current, self.allow_enlargement)
                    }
                    Mode::FileSize => {
                        if let Some(limit) = file_limit {
                            self.file_target(ui, limit);
                        } else {
                            ui.add_sized(
                                [ui.available_width(), 110.],
                                egui::Label::new(RichText::new(self.sizes.original_label()).weak()),
                            );
                        }
                    }
                }
            });
            if self.mode == Mode::FileSize {
                ui.add_sized(
                    [ui.available_width(), 30.],
                    egui::Label::new(
                        RichText::new(format!(
                            "{} · {}",
                            self.sizes.format(),
                            tr("Target for Save As without metadata")
                        ))
                        .size(11.5)
                        .weak(),
                    ),
                );
            } else {
                self.enlargement_switch(ui, current);
            }
        });
        let pixels = &image.source.pixels;
        let edited = image.angle != 0. || !Arc::ptr_eq(&image.original, &image.source);
        let result = if self.mode == Mode::FileSize && file_limit.is_none() {
            self.sizes.update(ui.ctx(), None);
            *size = Size::Original;
            None
        } else if self.mode == Mode::FileSize && !edited && file_limit == Some(self.target_bytes) {
            // An existing, highly compressed file can be smaller than a fresh
            // encoding. Don't offer to shrink it when it already meets the limit.
            self.sizes.update(ui.ctx(), None);
            *size = Size::Original;
            Some(Ok(current))
        } else if self.mode == Mode::FileSize {
            self.sizes
                .update(ui.ctx(), Some(Request::LimitBytes(self.target_bytes)));
            // Clear the previous size immediately. The close confirmation and
            // the regular Apply button must use the same verified result.
            *size = self.sizes.fitted().unwrap_or(Size::Original);
            self.sizes
                .fitted()
                .map(|s| output::preview_dimensions(pixels, image.angle, s))
        } else {
            *size = self.manual;
            let result = output::preview_dimensions(pixels, image.angle, *size);
            let measure = result.as_ref().is_ok_and(|&dims| dims != current || edited);
            self.sizes
                .update(ui.ctx(), measure.then_some(Request::Pixels(*size)));
            Some(result)
        };
        let target = result.as_ref().and_then(|r| r.as_ref().ok().copied());
        let error = result.as_ref().and_then(|r| r.as_ref().err());
        let original = format!("{} × {} px", current.0, current.1);
        let disk = self.sizes.original_label();
        let output = target
            .map(|(w, h)| format!("{w} × {h} px"))
            .unwrap_or_default();
        let mut status = self.sizes.proposed();
        if self.mode == Mode::FileSize && file_limit.is_none() {
            status = disk.clone();
        } else if self.mode == Mode::FileSize
            && target == Some(current)
            && self.sizes.fitted().is_none()
        {
            status = tr("Already fits").into();
        } else if target == Some(current) && self.sizes.fitted().is_some() {
            let unchanged = if self.mode == Mode::FileSize {
                "Already fits"
            } else {
                "No change"
            };
            status = format!("{} · {status}", tr(unchanged));
        }
        let label = error.map_or_else(|| status.as_str(), |e| tr(e));
        summary.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Label,
                true,
                format!(
                    "{original}, {disk}, {} {output}, {label}",
                    tr("Output size")
                ),
            )
        });

        let v = ui.visuals();
        let painter = ui.painter();
        let ink = v.text_color();
        let accent = v.selection.stroke.color;
        let muted = v.weak_text_color();
        let photo = preview.with_max_x(preview.left() + height + 4.);
        painter.rect_filled(photo, 12, v.panel_fill.lerp_to_gamma(ink, 0.045));
        let footprint = target.or_else(|| self.sizes.pending_footprint(current));
        paint_preview(ui, photo, image, texture, current, footprint);
        let x = photo.right() + 16.;
        let width = preview.right() - x;
        let row_y = |y: f32| preview.top() + 10. + (y - 10.) * (height - 20.) / 122.;
        let line = |y, text: &str, font, color| {
            painter.text(
                egui::pos2(x, row_y(y)),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(theme::caption_size(ui, text, font, width)),
                color,
            );
        };
        line(12., tr("Original"), 12., muted);
        line(33., &original, 15., ink);
        line(54., &disk, 12., muted);
        painter.hline(x..=preview.right(), preview.center().y, v.window_stroke);
        line(88., tr("Output size"), 12., accent);
        if let Some(delta) = self.sizes.difference() {
            painter.text(
                egui::pos2(preview.right(), row_y(88.)),
                Align2::RIGHT_CENTER,
                delta,
                FontId::proportional(12.),
                accent,
            );
        }
        if target.is_some() {
            line(109., &output, 16., accent);
            line(131., label, 12., muted);
        } else {
            let color = if error.is_some() {
                v.error_fg_color
            } else {
                muted
            };
            let galley = painter.layout(label.to_owned(), FontId::proportional(12.), color, width);
            painter.galley(egui::pos2(x, row_y(103.)), galley, color);
        }
        target.is_some_and(|dims| dims != current)
    }

    fn enlargement_switch(&mut self, ui: &mut Ui, current: (u32, u32)) {
        let was_enabled = self.allow_enlargement;
        ui.scope(|ui| {
            panel_ui::setting_switch(
                ui,
                Glyph::Resize,
                "Allow enlargement",
                &mut self.allow_enlargement,
            );
        })
        .response
        .on_hover_text(tr("Enlarging may reduce sharpness."));
        if was_enabled
            && !self.allow_enlargement
            && (matches!(self.manual, Size::Percent(p) if p > 100)
                || output::scaled_dimensions(current, self.manual)
                    .is_ok_and(|(w, h)| w > current.0 || h > current.1))
        {
            self.manual = Size::Original;
        }
    }

    fn file_target(&mut self, ui: &mut Ui, limit: u32) {
        let stops = file_stops(limit);
        let minimum = stops[0];
        if self.target_bytes > limit {
            self.target_bytes = limit;
            self.megabytes = limit >= MB;
        }
        let moved = graduated_slider(
            ui,
            "Target size",
            &mut self.target_bytes,
            &stops,
            MB.min(limit),
            file_mark,
        );
        if moved {
            // Use convenient increments while dragging, keeping the exact
            // original byte count at the right-hand end of the scale.
            if self.target_bytes != limit {
                let step = if self.target_bytes >= MB {
                    1000
                } else {
                    (minimum / 10).max(1)
                };
                self.target_bytes = (self.target_bytes / step * step).max(minimum);
            }
            self.megabytes = self.target_bytes >= MB;
        }
        ui.horizontal(|ui| {
            ui.label(format!("{} ≤", tr("Target size")));
            let factor = if self.megabytes { f64::from(MB) } else { 1000. };
            let value = ui.style().number_formatter.format(
                f64::from(self.target_bytes) / factor,
                if self.megabytes { 2..=6 } else { 0..=3 },
            );
            let width = ui.available_width() - 2. * (48. + ui.spacing().item_spacing.x);
            if let Some(text) = number_entry(ui, "Target size", vec2(width, 29.), value, "", "")
                && let Ok(value) = text.trim().replace(',', ".").parse::<f64>()
                && value.is_finite()
                && !moved
            {
                self.target_bytes = ((value * factor).round() as u32).clamp(minimum, limit);
            }
            for (mb, text) in [(false, "KB"), (true, "MB")] {
                if ui
                    .add_sized(
                        [48., 29.],
                        egui::Button::selectable(self.megabytes == mb, text).corner_radius(7),
                    )
                    .clicked()
                {
                    self.megabytes = mb;
                }
            }
        });
    }
}

// Keep partial input (e.g. "0,") only while typing. A drag selects text
// instead of changing the value, and leaving the field restores its units.
fn number_entry(
    ui: &mut Ui,
    label: &str,
    size: Vec2,
    number: String,
    prefix: &str,
    suffix: &str,
) -> Option<String> {
    let id = ui.make_persistent_id(label);
    let focused = ui.memory(|m| m.has_focus(id));
    let draft = ui.data_mut(|data| data.remove_temp::<String>(id));
    let mut text = if focused {
        draft.unwrap_or(number)
    } else {
        format!("{prefix}{number}{suffix}")
    };
    let mut field = egui::TextEdit::singleline(&mut text)
        .id(id)
        .font(egui::TextStyle::Button)
        .horizontal_align(egui::Align::Center)
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::symmetric(4, 2))
        .desired_width(size.x - 8.)
        .min_size(size)
        .show(ui);
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(tr(label)));
    // A decimal is one value, even when a double-click lands on its separator.
    if field.response.gained_focus() || field.response.double_clicked() {
        field
            .state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all(&field.galley)));
        field.state.store(ui.ctx(), id);
    }
    let edit = field.response.changed().then(|| text.clone());
    if focused && field.response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    }
    edit
}

/// Keep the largest useful 1–2–5 marks, leaving room for the exact endpoint.
/// Tiny graphics need fractions of a KB, large photos still start at 1 KB.
fn file_stops(limit: u32) -> Vec<u32> {
    let minimum = match limit {
        0..=99 => 1,
        100..=999 => 10,
        1_000..=9_999 => 100,
        _ => 1_000,
    };
    let mut stops = vec![limit];
    for power in (0..=limit.ilog10()).rev() {
        let base = 10_u32.pow(power);
        for factor in [5, 2, 1] {
            let n = base.saturating_mul(factor);
            if n > minimum && n <= limit - limit.div_ceil(10) {
                stops.push(n);
                if stops.len() == 6 {
                    break;
                }
            }
        }
        if stops.len() == 6 || base <= minimum {
            break;
        }
    }
    if limit > minimum {
        stops.push(minimum);
    }
    stops.reverse();
    stops
}

fn file_mark(bytes: u32) -> String {
    if bytes >= 999_950 {
        format!("{} MB", (f64::from(bytes) / 10_000.).round() / 100.)
    } else if bytes >= 10_000 {
        format!("{} KB", (f64::from(bytes) / 100.).round() / 10.)
    } else {
        format!("{} KB", f64::from(bytes) / 1000.)
    }
}

// One texture, with a faint outline of the original footprint for scale.
fn paint_preview(
    ui: &Ui,
    photo: Rect,
    image: &ExportImage,
    texture: &egui::TextureHandle,
    current: (u32, u32),
    target: Option<(u32, u32)>,
) {
    let pixels = &image.source.pixels;
    let longest = current.0.max(current.1).max(1) as f32;
    let ratio = target.map_or(1., |(w, h)| w.max(h) as f32 / longest);
    let scale = (photo.shrink(10.).size() / vec2(current.0 as f32, current.1 as f32)).min_elem()
        / ratio.max(1.);
    let bounds = Rect::from_center_size(
        photo.center(),
        (vec2(pixels.width() as f32, pixels.height() as f32) * scale * ratio).max(Vec2::splat(1.)),
    );
    egui::Image::new(texture)
        .rotate(image.angle.to_radians(), Vec2::splat(0.5))
        .paint_at(ui, bounds);
    if target.is_some_and(|dims| dims != current) {
        let original_rect = Rect::from_center_size(
            photo.center(),
            vec2(current.0 as f32, current.1 as f32) * scale,
        );
        ui.painter().rect_stroke(
            original_rect,
            2,
            Stroke::new(1.0_f32, ui.visuals().weak_text_color().gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
    }
}

fn percentage(ui: &mut Ui, size: &mut Size, current: (u32, u32), allow_enlargement: bool) {
    let maximum = if allow_enlargement { 200 } else { 100 };
    let mut percent = match *size {
        Size::Original => 100,
        Size::Percent(p) => p,
        Size::Fit { .. } => {
            let (w, h) = output::scaled_dimensions(current, *size).unwrap_or(current);
            let edge = current.0.max(current.1).max(1);
            ((w.max(h) * 100 + edge / 2) / edge).max(1)
        }
    };
    // Merely looking at the percentage should not round a precise pixel edit.
    let approximate = matches!(size, Size::Fit { .. })
        && output::scaled_dimensions(current, *size)
            != output::scaled_dimensions(current, Size::Percent(percent));
    let mut changed = false;
    ui.horizontal(|ui| {
        let width = ui.available_width() - 84.;
        let slider = theme::adjustment_slider(
            ui,
            egui::Slider::new(&mut percent, 1..=maximum)
                .clamping(egui::SliderClamping::Edits)
                .show_value(false),
            width,
        );
        ui.ctx()
            .accesskit_node_builder(slider.id, |node| node.set_label(tr("By Percentage")));
        changed |= slider.changed() || slider.dragged();
        if theme::repeat_click(ui, &slider) {
            percent = 100;
            changed = true;
        }
        let prefix = if approximate && !changed { "≈ " } else { "" };
        if let Some(text) = number_entry(
            ui,
            "By Percentage",
            vec2(78., 29.),
            percent.to_string(),
            prefix,
            "%",
        ) && let Ok(n) = text.trim().parse::<u32>()
            && !changed
        {
            percent = n.clamp(1, maximum);
            changed = true;
        }
        let rail = slider.rect.x_range().shrink(slider.rect.height() / 2.5);
        let y = slider.rect.bottom() + 1.;
        // Extend the slider's hit area over the ruler for touch and trackpads.
        let ruler = ui.interact(
            Rect::from_min_size(slider.rect.left_bottom(), vec2(slider.rect.width(), 26.)),
            slider.id.with("ruler"),
            Sense::click_and_drag(),
        );
        if let Some(pos) = ruler.interact_pointer_pos() {
            percent = egui::remap_clamp(pos.x, rail, 1.0..=maximum as f32).round() as u32;
            changed = true;
        }
        let muted = ui.visuals().weak_text_color();
        for n in 0..=20 {
            let tick = (n * maximum / 20).max(1);
            let x = egui::lerp(rail, (tick - 1) as f32 / (maximum - 1) as f32);
            let major = n % 5 == 0;
            ui.painter().vline(
                x,
                y..=y + if major { 5. } else { 2. },
                Stroke::new(1.0_f32, muted),
            );
            if major {
                ui.painter().text(
                    egui::pos2(x, y + 8.),
                    Align2::CENTER_TOP,
                    format!("{tick}%"),
                    FontId::proportional(11.),
                    muted,
                );
            }
        }
    });
    if changed {
        *size = if percent == 100 {
            Size::Original
        } else {
            Size::Percent(percent)
        };
    }
}

// Give common sizes equal space, with continuous interpolation between marks.
// The authoritative value stays in pixels or bytes, even when typed.
fn position_for(stops: &[u32], value: u32) -> f64 {
    let i = stops
        .partition_point(|&v| v < value)
        .clamp(1, stops.len() - 1);
    (i - 1) as f64
        + egui::remap_clamp(
            f64::from(value),
            f64::from(stops[i - 1])..=f64::from(stops[i]),
            0.0..=1.0,
        )
}

fn value_at(stops: &[u32], position: f64) -> u32 {
    let i = (position as usize).min(stops.len() - 2);
    egui::remap_clamp(
        position,
        i as f64..=(i + 1) as f64,
        f64::from(stops[i])..=f64::from(stops[i + 1]),
    )
    .round() as u32
}

fn graduated_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut u32,
    stops: &[u32],
    reset: u32,
    format: impl Fn(u32) -> String,
) -> bool {
    let before = *value;
    if stops.len() == 1 {
        // A one-pixel image has no smaller size.
        ui.add_sized(
            [ui.available_width(), 55.],
            egui::Label::new(format(stops[0])),
        );
        return false;
    }
    let last = (stops.len() - 1) as f64;
    let mut position = position_for(stops, before);
    let width = ui.available_width();
    let slider = theme::adjustment_slider(
        ui,
        egui::Slider::new(&mut position, 0.0..=last)
            .show_value(false)
            .smart_aim(false),
        width,
    );
    let rail = slider.rect.x_range().shrink(slider.rect.height() / 2.5);
    let (rect, ruler) = ui.allocate_exact_size(vec2(width, 22.), Sense::click_and_drag());
    let step = rail.span() / last as f32;
    if theme::repeat_click(ui, &slider) {
        *value = reset;
    } else if let Some(pointer) = ruler.interact_pointer_pos() {
        // The captions are shortcuts. The rail above them is continuous.
        let nearest = ((pointer.x - rail.min) / step)
            .round()
            .clamp(0., last as f32);
        *value = stops[nearest as usize];
    } else if slider.changed() || slider.interact_pointer_pos().is_some() {
        if slider.interact_pointer_pos().is_some()
            && (position - position.round()).abs() * f64::from(step) <= 4.
        {
            position = position.round();
        }
        *value = value_at(stops, position);
    }
    let label = tr(label);
    ui.ctx().accesskit_node_builder(slider.id, |node| {
        node.set_label(label);
        node.set_value(format(*value));
    });
    slider.on_hover_text(label);
    let muted = ui.visuals().weak_text_color();
    for (i, &stop) in stops.iter().enumerate() {
        let x = rail.min + step * i as f32;
        let color = if stop == *value {
            ui.visuals().selection.stroke.color
        } else {
            muted
        };
        ui.painter()
            .vline(x, rect.top()..=rect.top() + 5., Stroke::new(1.0_f32, color));
        let caption = ui
            .painter()
            .layout_no_wrap(format(stop), FontId::proportional(11.), color);
        let left = (x - caption.size().x * 0.5).clamp(rect.left(), rect.right() - caption.size().x);
        ui.painter()
            .galley(egui::pos2(left, rect.top() + 7.), caption, color);
    }
    *value != before
}

fn dimension_stops(limit: u32) -> Vec<u32> {
    let mut stops = vec![1];
    if limit < 1280 {
        for n in 1..=3 {
            let mark = (n * limit + 2) / 4;
            if mark > *stops.last().unwrap() && mark < limit {
                stops.push(mark);
            }
        }
    } else {
        stops.extend(
            [640, 1280, 1920, 2560, 3840]
                .into_iter()
                .filter(|&n| n < limit),
        );
    }
    if limit > 1 {
        stops.push(limit);
    }
    stops
}

fn dimensions(ui: &mut Ui, size: &mut Size, current: (u32, u32), allow_enlargement: bool) {
    let (w, h) = output::scaled_dimensions(current, *size).unwrap_or(current);
    let mut edge = w.max(h);
    let original = current.0.max(current.1);
    let maximum = output::max_long_edge(current);
    let stops = dimension_stops(if allow_enlargement {
        maximum
    } else {
        maximum.min(original)
    });
    let moved = graduated_slider(ui, "Longest edge", &mut edge, &stops, original, |v| {
        format!("{v} px")
    });
    if moved {
        *size = if edge == original {
            Size::Original
        } else {
            Size::Fit {
                width: edge,
                height: edge,
            }
        };
    }
    let (w, h) = output::scaled_dimensions(current, *size).unwrap_or(current);
    ui.horizontal_top(|ui| {
        let width = (ui.available_width() - 40.) / 2.;
        for (idx, (label, value, original_side)) in
            [("Width", w, current.0), ("Height", h, current.1)]
                .into_iter()
                .enumerate()
        {
            if idx == 1 {
                let (lock, hint) = ui.allocate_exact_size(vec2(28., 50.), Sense::hover());
                draw_lock(ui, lock.center() + vec2(0., 7.));
                hint.on_hover_text(tr("Proportions locked"));
            }
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label(RichText::new(tr(label)).size(11.5).weak());
                let limit = if allow_enlargement {
                    output::MAX_SIDE
                } else {
                    original_side
                };
                if let Some(text) =
                    number_entry(ui, label, vec2(width, 30.), value.to_string(), "", " px")
                    && let Ok(n) = text.trim().parse::<u32>()
                    && !moved
                {
                    let value = n.clamp(1, limit);
                    *size = if value == original_side {
                        Size::Original
                    } else if idx == 0 {
                        Size::Fit {
                            width: value,
                            height: output::MAX_SIDE,
                        }
                    } else {
                        Size::Fit {
                            width: output::MAX_SIDE,
                            height: value,
                        }
                    };
                }
            });
        }
    });
}

fn draw_lock(ui: &Ui, center: egui::Pos2) {
    let ink = ui.visuals().selection.stroke.color;
    ui.painter().rect_stroke(
        Rect::from_center_size(center - vec2(0., 3.), vec2(9., 10.)),
        4,
        Stroke::new(1.5_f32, ink),
        egui::StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        Rect::from_center_size(center + vec2(0., 3.), vec2(14., 10.)),
        3,
        ink,
    );
    ui.painter()
        .circle_filled(center + vec2(0., 3.), 1.5, ui.visuals().window_fill);
}

// Copy Resized and Save As retain their presets and fit-within controls.
fn presets(ui: &mut Ui, size: &mut Size, current: (u32, u32)) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 4. * ui.spacing().item_spacing.x) / 5.;
        for (label, choice) in [
            ("Original", Size::Original),
            ("75%", Size::Percent(75)),
            ("50%", Size::Percent(50)),
            ("25%", Size::Percent(25)),
            (
                "Custom",
                Size::Fit {
                    width: current.0,
                    height: current.1,
                },
            ),
        ] {
            let active =
                *size == choice || matches!((*size, choice), (Size::Fit { .. }, Size::Fit { .. }));
            let mut button = egui::Button::selectable(
                active,
                RichText::new(tr(label)).size(crate::theme::caption_size(
                    ui,
                    tr(label),
                    12.,
                    width - 10.,
                )),
            )
            .corner_radius(9);
            if active {
                button = button
                    .stroke(ui.visuals().selection.stroke)
                    .fill(ui.visuals().selection.bg_fill);
            }
            if ui.add_sized([width, 30.], button).clicked() && !active {
                *size = choice;
            }
        }
    });
}

fn size_controls(ui: &mut Ui, size: &mut Size) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 28.;
        if let Size::Fit { width, height } = size {
            let (lock, hint) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
            draw_lock(ui, lock.center());
            hint.on_hover_text(tr("Fit within both limits and preserve the aspect ratio"));
            for (name, value) in [("Max width", width), ("Max height", height)] {
                let label = ui.small(tr(name));
                ui.add_sized(
                    [84., 28.],
                    egui::DragValue::new(value).range(1..=32_768).suffix(" px"),
                )
                .labelled_by(label.id);
            }
        } else {
            let mut percent = match *size {
                Size::Percent(value) => value,
                _ => 100,
            };
            let label = ui.label(tr("Scale"));
            let width = ui.available_width() - 72.;
            let slider = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut percent, 1..=200).show_value(false),
                width,
            )
            .labelled_by(label.id);
            if theme::repeat_click(ui, &slider) {
                percent = 100;
            }
            ui.add_sized(
                [66., 28.],
                egui::DragValue::new(&mut percent)
                    .range(1..=200)
                    .suffix("%"),
            )
            .labelled_by(label.id);
            *size = if percent == 100 {
                Size::Original
            } else {
                Size::Percent(percent)
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Language, layout::Layout, viewer::Viewer};

    #[test]
    fn resize_slider_positions_preserve_exact_values_and_pixel_limits() {
        for limit in [
            1,
            2,
            19,
            932,
            1_000,
            9_391,
            64_321,
            999_999,
            MB,
            4_234_567,
            268_435_456,
        ] {
            let stops = file_stops(limit);
            assert_eq!(stops.last(), Some(&limit));
            assert!(stops.len() <= 7);
            assert!(
                stops
                    .windows(2)
                    .all(|s| s[0] < s[1] && file_mark(s[0]) != file_mark(s[1]))
            );
            if stops.len() > 1 {
                for n in (stops[0]..=limit).step_by(997).chain([limit]) {
                    assert_eq!(value_at(&stops, position_for(&stops, n)), n);
                }
            }
        }
        for edge in [1, 2, 3, 4, 80, 640, 1279, 1280, 1920, 3280, 4640, 32_768] {
            let stops = dimension_stops(edge);
            assert_eq!(stops[0], 1);
            assert_eq!(stops.last(), Some(&edge));
            assert!(stops.windows(2).all(|s| s[0] < s[1]));
        }
        for dims in [(1, 1), (240, 120), (120, 240), (3280, 4640), (1, 2500)] {
            let max = output::max_long_edge(dims);
            let image = image::RgbaImage::new(dims.0, dims.1);
            let at = |edge| {
                output::preview_dimensions(
                    &image,
                    0.,
                    Size::Fit {
                        width: edge,
                        height: edge,
                    },
                )
            };
            let (w, h) = at(max).unwrap();
            assert_eq!(w.max(h), max);
            assert!(at(max + 1).is_err());
        }
    }

    fn resize_controls() -> (
        ResizePanel,
        impl Fn(&mut ResizePanel, Vec<egui::Event>) -> egui::FullOutput,
    ) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let source = Arc::new(crate::decode::Decoded {
            pixels: image::RgbaImage::new(120, 240),
            format: "PNG".into(),
        });
        let image = ExportImage {
            path: Default::default(),
            source: source.clone(),
            original: source,
            angle: 0.,
        };
        let panel = ResizePanel::new(&ctx, &image);
        let frame = move |panel: &mut ResizePanel, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(404.);
                        ui.spacing_mut().interact_size.y = 29.;
                        match panel.mode {
                            Mode::Percentage => {
                                percentage(ui, &mut panel.manual, (120, 240), false)
                            }
                            Mode::Dimensions => dimensions(ui, &mut panel.manual, (120, 240), true),
                            Mode::FileSize => panel.file_target(ui, 5 * MB),
                        }
                    });
                },
            )
        };
        (panel, frame)
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn resize_numeric_fields_never_change_values_when_dragged() {
        use egui::{Event, accesskit::Role};
        let (mut panel, frame) = resize_controls();
        panel.manual = Size::Percent(57);
        for (mode, label, mb) in [
            (Mode::Percentage, "By Percentage", false),
            (Mode::Dimensions, "Width", false),
            (Mode::Dimensions, "Height", false),
            (Mode::FileSize, "Target size", true),
            (Mode::FileSize, "Target size", false),
        ] {
            panel.mode = mode;
            panel.megabytes = mb;
            let out = frame(&mut panel, vec![]);
            let nodes = out.platform_output.accesskit_update.unwrap().nodes;
            let bounds = nodes
                .iter()
                .find(|(_, n)| n.role() == Role::TextInput && n.label() == Some(label))
                .unwrap_or_else(|| panic!("Missing text input for {label}"))
                .1
                .bounds()
                .unwrap();
            let from = egui::pos2(
                (bounds.x0 + bounds.x1) as f32 / 2.,
                (bounds.y0 + bounds.y1) as f32 / 2.,
            );
            let to = from + vec2(-54., -32.);
            for event in [
                Event::PointerMoved(from),
                button(from, true),
                Event::PointerMoved(from + vec2(23., 0.)),
                Event::PointerMoved(to),
                button(to, false),
            ] {
                frame(&mut panel, vec![event]);
                assert_eq!(panel.manual, Size::Percent(57), "{label}");
                assert_eq!(panel.target_bytes, MB, "{label}");
                assert_eq!(panel.megabytes, mb);
            }
        }
    }

    #[test]
    fn resize_drag_updates_linked_pixels_and_file_units() {
        use egui::{Event, Pos2, Shape};
        let (mut panel, frame) = resize_controls();
        let point = |out: &egui::FullOutput, text: &str| -> Pos2 {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {text}"))
        };
        for (mode, start, end) in [
            (Mode::Dimensions, "640 px", "1920 px"),
            (Mode::FileSize, "500 KB", "2 MB"),
        ] {
            panel.mode = mode;
            let out = frame(&mut panel, vec![]);
            let rail = out
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, n)| n.role() == egui::accesskit::Role::Slider)
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let y = (rail.y0 + rail.y1) as f32 * 0.5;
            let from = egui::pos2(point(&out, start).x, y);
            let to = egui::pos2(point(&out, end).x, y);
            frame(&mut panel, vec![Event::PointerMoved(from)]);
            let first = frame(&mut panel, vec![button(from, true)]);
            if mode == Mode::Dimensions {
                point(&first, "320 px");
            } else {
                assert_eq!(panel.target_bytes, 500_000);
                assert!(!panel.megabytes);
            }
            let between = from.lerp(to, 0.25);
            frame(&mut panel, vec![Event::PointerMoved(between)]);
            if mode == Mode::Dimensions {
                assert_eq!(
                    output::scaled_dimensions((120, 240), panel.manual),
                    Ok((480, 960))
                );
            } else {
                assert_eq!(panel.target_bytes, 750_000);
            }
            let dragged = frame(&mut panel, vec![Event::PointerMoved(to)]);
            frame(&mut panel, vec![button(to, false)]);
            if mode == Mode::Dimensions {
                assert_eq!(
                    output::scaled_dimensions((120, 240), panel.manual),
                    Ok((960, 1920))
                );
                point(&dragged, "960 px");
            } else {
                assert_eq!(panel.target_bytes, 2 * MB);
                assert!(panel.megabytes);
                point(&dragged, "2.00");
            }
            // Double-clicking the rail restores the mode's default.
            for _ in 0..2 {
                frame(&mut panel, vec![button(to, true)]);
                frame(&mut panel, vec![button(to, false)]);
            }
            if mode == Mode::Dimensions {
                assert_eq!(panel.manual, Size::Original);
            } else {
                assert_eq!(panel.target_bytes, MB);
            }
        }
    }

    #[test]
    fn resize_modes_fit_all_languages_and_both_themes() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(crate::decode::Decoded {
            pixels: image::RgbaImage::new(80, 40),
            format: "PNG".into(),
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        std::fs::File::create(&path)
            .unwrap()
            .set_len(15_456_123)
            .unwrap();
        viewer.file = Some(path);
        viewer.original = Some(source.clone());
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "test", &source.pixels),
        ));
        viewer.open_export(ExportKind::Resize);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(680., 420.));
        let frame = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| v.export_options(ctx),
            )
        };
        frame(&mut viewer);
        // By File Size shows an estimate until its worker has read the source.
        // Wait for that state instead of assuming it is ready after two frames.
        let panel = viewer.export.as_mut().unwrap().resize.as_mut().unwrap();
        let start = std::time::Instant::now();
        while panel.sizes.original_bytes().is_none() {
            panel.sizes.poll();
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            std::thread::yield_now();
        }
        assert_eq!(panel.sizes.original_bytes(), Some(15_456_123));
        // Keep the numeric field distinct from the 100% graduation.
        panel.manual = Size::Percent(80);
        for &lang in Language::ALL {
            lang.activate();
            theme::install_ui_font(&ctx, false);
            for (layout, appearance) in [
                (Layout::FocusMode, egui::Theme::Light),
                (Layout::StudioDesk, egui::Theme::Dark),
            ] {
                ctx.set_theme(appearance);
                theme::apply(&ctx, layout);
                let mut height = None;
                for (mode, allow, control) in [
                    (Mode::Percentage, false, "100%"),
                    (Mode::Percentage, true, "200%"),
                    (Mode::Dimensions, false, "Width"),
                    (Mode::Dimensions, true, "Height"),
                    (Mode::FileSize, true, "KB"),
                ] {
                    let panel = viewer.export.as_mut().unwrap().resize.as_mut().unwrap();
                    panel.mode = mode;
                    panel.allow_enlargement = allow;
                    frame(&mut viewer);
                    let out = frame(&mut viewer);
                    let dialog = ctx
                        .read_response("seyir-export-options".into())
                        .unwrap()
                        .rect;
                    assert!(screen.contains_rect(dialog), "{lang:?} {dialog:?}");
                    assert_eq!(
                        *height.get_or_insert(dialog.height()),
                        dialog.height(),
                        "{lang:?} {control}"
                    );
                    let visible_text = |key: &str| {
                        let (rect, clip) = out
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Text(t) if t.galley.text() == tr(key) => {
                                    Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| panic!("{lang:?} {key} missing"));
                        assert!(
                            dialog.intersect(clip).expand(1.).contains_rect(rect),
                            "{lang:?} {key} at {rect:?} clipped to {clip:?}"
                        );
                        rect
                    };
                    for key in [
                        "By Percentage",
                        "By Dimensions",
                        "By File Size",
                        "Apply Resize",
                        "Cancel",
                        control,
                    ] {
                        visible_text(key);
                    }
                    let limit = format!("{} px", output::max_long_edge(source.pixels.dimensions()));
                    if mode != Mode::FileSize {
                        visible_text("Allow enlargement");
                    }
                    let marks: &[&str] = match mode {
                        Mode::Percentage if allow => &["1%", "50%", "100%", "150%", "200%"],
                        Mode::Percentage => &["1%", "25%", "50%", "75%", "100%"],
                        Mode::Dimensions if allow => &[
                            "1 px", "640 px", "1280 px", "1920 px", "2560 px", "3840 px", &limit,
                        ],
                        Mode::Dimensions => &["1 px", "20 px", "40 px", "60 px", "80 px"],
                        Mode::FileSize => &[
                            "1 KB", "500 KB", "1 MB", "2 MB", "5 MB", "10 MB", "15.46 MB",
                        ],
                    };
                    let mut right = dialog.left();
                    for mark in marks {
                        let rect = visible_text(mark);
                        assert!(rect.left() >= right, "{lang:?} {mark} overlaps");
                        right = rect.right();
                    }
                }
            }
        }
        Language::English.activate();
    }
}
