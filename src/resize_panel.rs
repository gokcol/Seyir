//! Visual sizing controls shared by Resize Image, Copy Resized and Save As.
use super::{
    ExportImage, ExportKind, ExportOptions, Size, canvas, output,
    panel_ui::{self, ActionButton, Glyph},
    path_name,
};
use crate::i18n::tr;
use crate::theme;
use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

fn file_size(bytes: u64) -> String {
    match bytes {
        1..=99 => "<0.1 KB".into(),
        0 | 100..=999_949 => format!("{:.1} KB", bytes as f64 / 1_000.),
        _ => format!("{:.2} MB", bytes as f64 / 1_000_000.),
    }
}

enum Measurement {
    Disk(String),
    Estimate(Size, String),
}

pub(super) struct FileSizes {
    worker: super::Latest<Option<Size>>,
    results: mpsc::Receiver<Measurement>,
    disk: String,
    estimate: String,
    requested: Option<Size>,
    due: Option<Instant>,
}

impl FileSizes {
    fn new(ctx: &egui::Context, image: &ExportImage) -> Self {
        let ctx = ctx.clone();
        let (send, results) = mpsc::channel();
        let source = image.source.clone();
        let angle = image.angle;
        let format = output::Format::from_path(&image.path).unwrap_or(output::Format::Png);
        let mut path = Some(image.path.clone());
        let worker = super::Latest::start(move |job: Option<Size>| {
            if let Some(path) = path.take() {
                let disk = crate::archive::byte_len(&path)
                    .map(file_size)
                    .unwrap_or_else(|| "Unavailable".into());
                if send.send(Measurement::Disk(disk)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let Some(size) = job else { return };
            let name = match format {
                output::Format::Jpeg => "JPEG",
                output::Format::Png => "PNG",
                output::Format::WebP => "WebP",
            };
            let result = output::render(&source.pixels, angle, size)
                .and_then(|image| output::encoded_len(&image, format))
                .map(|bytes| format!("≈ {} · {name}", file_size(bytes)))
                .unwrap_or_else(|_| "Estimate unavailable".into());
            if send.send(Measurement::Estimate(size, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        worker.submit(None);
        Self {
            worker,
            results,
            disk: "…".into(),
            estimate: String::new(),
            requested: None,
            due: None,
        }
    }

    fn update(&mut self, ctx: &egui::Context, request: Option<Size>) {
        if self.requested != request {
            self.requested = request;
            self.estimate = tr("Estimating…").into();
            self.due = request.map(|_| Instant::now() + Duration::from_millis(220));
            // Discard any queued request while the slider is still moving.
            self.worker.submit(None);
        }
        for measurement in self.results.try_iter() {
            match measurement {
                Measurement::Disk(value) => self.disk = value,
                Measurement::Estimate(size, value) if Some(size) == request => {
                    self.estimate = value;
                    self.due = None;
                }
                _ => {}
            }
        }
        if let Some(due) = self.due {
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(delay);
            } else {
                self.worker.submit(request);
                self.due = None;
            }
        }
    }

    fn proposed(&self) -> &str {
        if self.requested.is_some() {
            &self.estimate
        } else {
            &self.disk
        }
    }
}

impl ExportOptions {
    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        let (title, submit, icon) = match self.kind {
            ExportKind::Resize => ("Resize Image", "Apply Resize", Glyph::Resize),
            ExportKind::Copy => ("Copy Image", "Copy", Glyph::Copy),
            ExportKind::SaveAs => ("Save Image As", "Choose File…", Glyph::Export),
        };
        ui.set_width(360.);
        let compact =
            ui.ctx().content_rect().height() < 520. && matches!(self.kind, ExportKind::SaveAs);
        ui.spacing_mut().item_spacing = vec2(6., if compact { 5. } else { 9. });
        let path = &self.image.path;
        let name = if path.as_os_str().is_empty() {
            tr("Clipboard image").to_owned()
        } else {
            path_name(path)
        };
        panel_ui::title(ui, icon, title, Some((&name, &path.display().to_string())));
        if let Some(proof) = &mut self.proof {
            if proof.show(ui) {
                self.proof = None;
            }
            return false;
        }
        let pixels = &self.image.source.pixels;
        let current = canvas::oriented_size(pixels.dimensions(), self.image.angle);
        // Reserve the preview first, then paint it with this frame's input.
        let resize = matches!(self.kind, ExportKind::Resize);
        let save = matches!(self.kind, ExportKind::SaveAs);
        if save {
            super::sharing::recipes(ui, &mut self.size, &mut self.ext, &mut self.sharing);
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
        let height = if resize {
            146.
        } else if compact {
            80.
        } else {
            128.
        };
        let (preview, summary) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        presets(ui, &mut self.size, current);
        size_controls(ui, &mut self.size);
        let result = output::preview_dimensions(pixels, self.image.angle, self.size);
        if resize {
            let sizes = self
                .file_sizes
                .get_or_insert_with(|| FileSizes::new(ui.ctx(), &self.image));
            let changed =
                self.image.angle != 0. || !Arc::ptr_eq(&self.image.original, &self.image.source);
            let estimate = result
                .as_ref()
                .is_ok_and(|&dims| dims != current || changed);
            sizes.update(ui.ctx(), estimate.then_some(self.size));
        }
        self.comparison(ui, preview, current, &result);
        summary.widget_info(|| {
            let label = match &result {
                Ok((width, height)) => format!(
                    "{} by {} pixels to {width} by {height} pixels",
                    current.0, current.1
                ),
                Err(message) => message.clone(),
            };
            let label = match &self.file_sizes {
                Some(sizes) if result.is_ok() => format!(
                    "{label}, on disk {}, proposed {}",
                    sizes.disk,
                    sizes.proposed()
                ),
                _ => label,
            };
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
        });
        let enabled = result.is_ok_and(|dims| !resize || dims != current);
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

        if let Some(sizes) = &self.file_sizes {
            let caption = |area: Rect, text: &str| {
                painter.text(
                    area.center_bottom() - vec2(0., 15.),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(11.5),
                    v.weak_text_color(),
                );
            };
            caption(left, &format!("{} · {}", tr("On disk"), tr(&sizes.disk)));
            if result.is_ok() {
                caption(right, tr(sizes.proposed()));
            }
            left.max.y -= 18.;
        }
        let right = right.with_max_y(left.bottom());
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
            let ink = ui.visuals().selection.stroke.color;
            let center = lock.center();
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
    use image::RgbaImage;

    #[test]
    fn file_sizes_use_decimal_kb_and_mb() {
        assert_eq!(file_size(65), "<0.1 KB");
        assert_eq!(file_size(126_400), "126.4 KB");
        assert_eq!(file_size(1_000_000), "1.00 MB");
        assert_eq!(file_size(4_230_000), "4.23 MB");
    }

    #[test]
    fn resize_estimates_match_exports_and_drop_outdated_results() {
        let ctx = egui::Context::default();
        let temp = tempfile::tempdir().unwrap();
        let sample = RgbaImage::from_fn(120, 60, |x, y| {
            image::Rgba([x as u8, y as u8, (x * y) as u8, 200])
        });
        for (ext, label) in [
            ("jpg", "JPEG"),
            ("png", "PNG"),
            ("webp", "WebP"),
            ("bmp", "PNG"),
        ] {
            let path = temp.path().join(format!("photo.{ext}"));
            if ext == "bmp" {
                sample.save(&path).unwrap();
            } else {
                output::save_as(&path, &sample, 0., Size::Original, false).unwrap();
            }
            let source = Arc::new(crate::decode::decode(&path).unwrap());
            let original = std::fs::read(&path).unwrap();
            let image = ExportImage {
                path,
                source: source.clone(),
                original: source.clone(),
                angle: 90.,
            };
            let mut sizes = FileSizes::new(&ctx, &image);
            let size = Size::Percent(50);
            let dest = temp.path().join(format!(
                "export-{ext}.{}",
                if ext == "bmp" { "png" } else { ext }
            ));
            output::save_as(&dest, &source.pixels, image.angle, size, false).unwrap();
            let bytes = dest.metadata().unwrap().len();
            let pixels = output::render(&source.pixels, image.angle, size).unwrap();
            assert_eq!(
                output::encoded_len(&pixels, output::Format::from_path(&dest).unwrap()).unwrap(),
                bytes
            );

            sizes.update(&ctx, Some(size));
            sizes.due = Some(Instant::now());
            let start = Instant::now();
            while sizes.proposed() == "Estimating…" {
                sizes.update(&ctx, Some(size));
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(sizes.disk, file_size(original.len() as u64));
            assert_eq!(
                sizes.proposed(),
                format!("≈ {} · {label}", file_size(bytes))
            );
            assert_eq!(std::fs::read(&image.path).unwrap(), original);

            let (sender, receiver) = mpsc::channel();
            sizes.results = receiver;
            sender
                .send(Measurement::Estimate(size, "stale".into()))
                .unwrap();
            sizes.update(&ctx, Some(Size::Percent(25)));
            assert_eq!(sizes.proposed(), "Estimating…");
            sizes.update(&ctx, None);
            assert_eq!(sizes.proposed(), sizes.disk);
        }
    }
}
