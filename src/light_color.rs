//! Preview non-destructive adjustments and commit them to the working image on Apply.
use super::{Decoded, Loaded, Reply, Viewer, panel_ui, post, scaled};
use crate::{theme, work::Latest};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Adjustments {
    brightness: i32,
    contrast: i32,
    shadows: i32,
    highlights: i32,
    warmth: i32,
    saturation: i32,
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

impl Adjustments {
    fn auto_levels(source: &RgbaImage) -> Self {
        let mut preset = Self::default();
        let mut histogram = [0_u64; 256];
        for pixel in source.pixels() {
            let [r, g, b, alpha] = pixel.0;
            let luma = luminance([r, g, b].map(f32::from)).round();
            histogram[luma as usize] += u64::from(alpha);
        }

        // Ignore the outer 1% at each end so isolated bright or dark pixels
        // don't dictate the exposure. Flat and transparent images need no stretch.
        let mut total = 0;
        for bin in &mut histogram {
            total += *bin;
            *bin = total;
        }
        if total == 0 {
            return preset;
        }
        let tail = total / 100;
        let low = histogram.partition_point(|&count| count <= tail);
        let high = histogram.partition_point(|&count| count < total - tail);
        let range = (high - low) as f32;
        if range < 4. {
            return preset;
        }

        // Express the stretch using the existing slider transfer functions.
        // Leave headroom and cap the gain to avoid amplifying noise in flat photos.
        let shift = 127.5 - (low + high) as f32 * 0.5;
        let gain = (240. / range).clamp(1., 3.).min(127.5 / shift.abs());
        preset.contrast = (50. * gain.log2()).round() as i32;
        let gain = 2.0_f32.powf(preset.contrast as f32 / 50.);
        preset.brightness = (shift * gain / 1.275).round().clamp(-100., 100.) as i32;
        preset
    }

    fn greyscale(self) -> Self {
        Self {
            saturation: -100,
            ..self
        }
    }

    fn enhance(self) -> Self {
        // Use a gentler stretch for color photos to limit channel clipping.
        Self {
            brightness: (self.brightness / 2).clamp(-25, 25),
            contrast: (self.contrast / 2).clamp(0, 20),
            ..Default::default()
        }
    }

    fn render(self, source: &RgbaImage) -> RgbaImage {
        let mut output = source.clone();
        if self == Self::default() {
            return output;
        }

        let contrast = 2.0_f32.powf(self.contrast as f32 / 50.);
        let brightness = self.brightness as f32 * 1.275;
        let warmth = self.warmth as f32 * 0.45;
        let saturation = 1. + self.saturation as f32 / 100.;
        // Tint midtones most strongly so neutral black and white stay neutral.
        let levels: [[f32; 3]; 256] = std::array::from_fn(|i| {
            let midtone = (i as f32 - 127.5) / 127.5;
            let tint = warmth * (1. - midtone * midtone);
            let value = (i as f32 - 127.5) * contrast + 127.5 + brightness;
            [value + tint, value, value - tint]
        });
        for pixel in output.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            if a == 0 {
                continue;
            }
            let rgb = [
                levels[r as usize][0],
                levels[g as usize][1],
                levels[b as usize][2],
            ];
            let luma = luminance(rgb);
            // Taper each adjustment to zero at black, middle grey, and white.
            let tone = luma.clamp(0., 255.) / 255.;
            let (strength, center) = if tone < 0.5 {
                (self.shadows, 0.25)
            } else {
                (self.highlights, 0.75)
            };
            let distance = 4. * (tone - center);
            let shift = strength as f32 * 0.30 * (1. - distance * distance);
            let [r, g, b] =
                rgb.map(|channel| (luma + shift + saturation * (channel - luma)).round() as u8);
            pixel.0 = [r, g, b, a];
        }
        output
    }
}

enum Preview {
    Original {
        image: ColorImage,
        levels: Adjustments,
    },
    Adjusted(ColorImage),
}

pub(super) struct Session {
    levels: Option<Adjustments>,
    values: Adjustments,
    original: TextureHandle,
    adjusted: Option<TextureHandle>,
    worker: Latest<Adjustments>,
    previews: mpsc::Receiver<Preview>,
    applying: bool,
}

impl Session {
    fn new(ctx: &egui::Context, source: Arc<Decoded>, original: TextureHandle) -> Self {
        let (send, previews) = mpsc::channel();
        let repaint = ctx.clone();
        let mut base = None;
        let worker = Latest::start(move |values: Adjustments| {
            let to_texture = |pixels: &RgbaImage| {
                ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                )
            };
            let publish = |preview| {
                if send.send(preview).is_ok() {
                    repaint.request_repaint();
                }
            };
            let pixels = base.get_or_insert_with(|| {
                let p = if source.pixels.width().max(source.pixels.height()) > 1280 {
                    scaled(&source.pixels, 1280)
                } else {
                    source.pixels.clone()
                };
                publish(Preview::Original {
                    image: to_texture(&p),
                    levels: Adjustments::auto_levels(&source.pixels),
                });
                p
            });
            if values != Adjustments::default() {
                publish(Preview::Adjusted(to_texture(&values.render(pixels))));
            }
        });
        worker.submit(Adjustments::default());
        Self {
            values: Adjustments::default(),
            original,
            adjusted: None,
            levels: None,
            worker,
            previews,
            applying: false,
        }
    }

    fn receive_preview(&mut self, ctx: &egui::Context) {
        for preview in self.previews.try_iter() {
            match preview {
                Preview::Original { image, levels } => {
                    self.original =
                        ctx.load_texture("Light & Color original", image, TextureOptions::LINEAR);
                    self.levels = Some(levels);
                }
                Preview::Adjusted(image) => {
                    if let Some(texture) = &mut self.adjusted {
                        texture.set(image, TextureOptions::LINEAR);
                    } else {
                        self.adjusted = Some(ctx.load_texture(
                            "Light & Color preview",
                            image,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
    }

    fn preview(&self, compare: bool) -> &TextureHandle {
        if compare || self.values == Adjustments::default() {
            &self.original
        } else {
            self.adjusted.as_ref().unwrap_or(&self.original)
        }
    }

    fn show(&mut self, ctx: &egui::Context, size: egui::Vec2, angle: f32) -> Option<DialogAction> {
        use panel_ui::{Glyph, dialog_button};
        self.receive_preview(ctx);
        let before = self.values;
        let available = ctx.content_rect().size();
        let width = (available.x - 64.).clamp(300., 1040.);
        let height = (available.y - 150.).clamp(190., 590.);
        let modal = egui::Modal::new("light-color".into())
            .frame(theme::floating(ctx).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.heading("Light & Color");
                ui.add_space(8.);
                let rect = ui
                    .horizontal_top(|ui| {
                        let controls_width = (width * 0.32).clamp(150., 206.);
                        let preview_width = width - controls_width - ui.spacing().item_spacing.x;
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(preview_width, height),
                            egui::Sense::hover(),
                        );
                        ui.vertical(|ui| {
                            if self.applying {
                                ui.disable();
                            }
                            ui.set_width(controls_width);
                            egui::ScrollArea::vertical()
                                .max_height(height)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        for (name, preset, hint) in [
                                            (
                                                "Auto Enhance",
                                                self.levels.map(Adjustments::enhance),
                                                "Gently adjust brightness and contrast in color",
                                            ),
                                            (
                                                "Auto Greyscale",
                                                self.levels.map(Adjustments::greyscale),
                                                "Adjust brightness and contrast and remove color",
                                            ),
                                        ] {
                                            if ui
                                                .add_enabled(
                                                    preset.is_some_and(|p| p != self.values),
                                                    egui::Button::new(name),
                                                )
                                                .on_hover_text(hint)
                                                .clicked()
                                                && let Some(preset) = preset
                                            {
                                                self.values = preset;
                                            }
                                        }
                                    });
                                    ui.add_space(4.);
                                    for (name, value) in [
                                        ("Brightness", &mut self.values.brightness),
                                        ("Contrast", &mut self.values.contrast),
                                        ("Shadows", &mut self.values.shadows),
                                        ("Highlights", &mut self.values.highlights),
                                        ("Warmth", &mut self.values.warmth),
                                        ("Saturation", &mut self.values.saturation),
                                    ] {
                                        let label = ui
                                            .horizontal(|ui| {
                                                let label = ui.label(name);
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.add(
                                                            egui::DragValue::new(value)
                                                                .range(-100..=100),
                                                        )
                                                        .labelled_by(label.id);
                                                    },
                                                );
                                                label
                                            })
                                            .inner;
                                        theme::adjustment_slider(
                                            ui,
                                            egui::Slider::new(value, -100..=100).show_value(false),
                                            ui.available_width(),
                                        )
                                        .labelled_by(label.id);
                                        ui.add_space(4.);
                                    }
                                });
                        });
                        rect
                    })
                    .inner;
                ui.add_space(8.);
                let changed = self.values != Adjustments::default();
                let mut compare = false;
                let mut action = None;
                ui.horizontal(|ui| {
                    if self.applying {
                        ui.disable();
                    }
                    let button = ui
                        .add_enabled(changed, egui::Button::new("Compare"))
                        .on_hover_text("Hold to see the image before these adjustments");
                    compare = button.enabled()
                        && ui.input(|i| i.focused)
                        && (button.is_pointer_button_down_on()
                            || (button.has_focus()
                                && ui.input(|i| {
                                    i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter)
                                })));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled_ui(changed, |ui| {
                                dialog_button(ui, Glyph::Check, "Apply", true)
                            })
                            .inner
                            .clicked()
                        {
                            action = Some(DialogAction::Apply);
                        }
                        if dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                            action = Some(DialogAction::Cancel);
                        }
                        if ui
                            .add_enabled_ui(changed, |ui| {
                                dialog_button(ui, Glyph::Refresh, "Reset", false)
                            })
                            .inner
                            .clicked()
                        {
                            self.values = Adjustments::default();
                        }
                        if self.applying {
                            ui.spinner();
                        }
                    });
                });
                let radians = angle.to_radians();
                let (sin, cos) = radians.sin_cos();
                let bounds = egui::vec2(
                    size.x * cos.abs() + size.y * sin.abs(),
                    size.x * sin.abs() + size.y * cos.abs(),
                );
                let scale = (rect.size() / bounds).min_elem();
                ui.painter().rect_filled(rect, 4., theme::canvas(ctx));
                egui::Image::new(self.preview(compare))
                    .rotate(radians, egui::vec2(0.5, 0.5))
                    .paint_at(
                        ui,
                        egui::Rect::from_center_size(rect.center(), size * scale),
                    );
                action
            });
        if self.values != before {
            self.worker.submit(self.values);
        }
        modal
            .inner
            .or_else(|| (!self.applying && modal.should_close()).then_some(DialogAction::Cancel))
    }
}

#[derive(Clone, Copy)]
enum DialogAction {
    Apply,
    Cancel,
}

impl Viewer {
    pub(super) fn start_light_color(&mut self, ctx: &egui::Context) {
        if !self.can_transform_image() {
            return;
        }
        self.stop_slideshow(ctx);
        if let Some((source, texture)) = &self.picture {
            self.light_color = Some(Session::new(ctx, source.clone(), texture.clone()));
            self.editing_image = true;
        }
    }

    pub(super) fn show_light_color(&mut self, ctx: &egui::Context) {
        let (Some(session), Some((source, _))) = (&mut self.light_color, &self.picture) else {
            return;
        };
        let size = egui::vec2(source.pixels.width() as f32, source.pixels.height() as f32);
        match session.show(ctx, size, self.canvas.angle) {
            Some(DialogAction::Apply) => {
                session.applying = true;
                let values = session.values;
                let source = source.clone();
                let token = self.image_request;
                let max_side = self.max_texture_side;
                let post = post(self.sender.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let image = Arc::new(Decoded {
                        pixels: values.render(&source.pixels),
                        format: source.format.clone(),
                    });
                    post(Reply::ImageEdited {
                        token,
                        result: Ok(Loaded::new(image, max_side)),
                        keep_view: true,
                    });
                });
            }
            Some(DialogAction::Cancel) => {
                self.light_color = None;
                self.editing_image = false;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2, Rect, Shape, TextureId, pos2, vec2};
    use image::Rgba;
    use std::time::{Duration, Instant};

    #[test]
    fn adjustments_are_neutral_at_zero_and_preserve_transparency() {
        let gray = Rgba([96, 96, 96, 75]);
        let color = Rgba([180, 90, 50, 255]);
        let clear = Rgba([10, 20, 30, 0]);
        let pixels = RgbaImage::from_fn(3, 1, |x, _| [gray, color, clear][x as usize]);
        assert_eq!(Adjustments::default().render(&pixels), pixels);
        let sample = |settings: Adjustments| {
            let result = settings.render(&pixels);
            assert_eq!(result.get_pixel(0, 0)[3], 75);
            assert_eq!(*result.get_pixel(2, 0), clear);
            [*result.get_pixel(0, 0), *result.get_pixel(1, 0)]
        };
        let brighter = sample(Adjustments {
            brightness: 30,
            ..Default::default()
        });
        assert!(brighter[0][0] > gray[0]);
        let contrast = sample(Adjustments {
            contrast: 50,
            ..Default::default()
        });
        assert!(contrast[1][0] > color[0] && contrast[1][2] < color[2]);
        let warm = sample(Adjustments {
            warmth: 50,
            ..Default::default()
        });
        let cool = sample(Adjustments {
            warmth: -50,
            ..Default::default()
        });
        assert!(warm[0][0] > warm[0][2] && cool[0][0] < cool[0][2]);
        let grayscale = sample(Adjustments {
            saturation: -100,
            ..Default::default()
        });
        assert_eq!(grayscale[1][0], grayscale[1][1]);
        assert_eq!(grayscale[1][0], grayscale[1][2]);
    }

    #[test]
    fn shadows_and_highlights_adjust_separate_tonal_ranges() {
        let tones = [0, 64, 128, 192, 255];
        let pixels = RgbaImage::from_fn(5, 1, |x, _| {
            let v = tones[x as usize];
            Rgba([v, v, v, 180])
        });
        for strength in [-100, 100] {
            for (shadows, highlights, affected) in [(strength, 0, 1), (0, strength, 3)] {
                let result = Adjustments {
                    shadows,
                    highlights,
                    ..Default::default()
                }
                .render(&pixels);
                for (i, (before, after)) in pixels.pixels().zip(result.pixels()).enumerate() {
                    if i == affected {
                        assert_eq!(
                            (i32::from(after[0]) - i32::from(before[0])).signum(),
                            strength.signum()
                        );
                        assert_eq!(after[3], before[3]);
                    } else {
                        assert_eq!(before, after);
                    }
                }
            }
        }
    }

    #[test]
    fn auto_greyscale_balances_tones_and_ignores_outliers_and_transparency() {
        let gray = |v, a| Rgba([v, v, v, a]);
        for (start, direction) in [(25, 1), (160, -1)] {
            let pixels = RgbaImage::from_fn(301, 1, |x, _| match x {
                0 => gray(255, 255),
                1..=200 => gray(start + (x % 60) as u8, 255),
                _ => gray(0, 0),
            });
            let preset = Adjustments::auto_levels(&pixels).greyscale();
            assert_eq!(preset.saturation, -100);
            assert_eq!(preset.brightness.signum(), direction);
            assert!(preset.contrast > 0);
            let result = preset.render(&pixels);
            assert!(result.get_pixel(59, 0)[0] - result.get_pixel(60, 0)[0] > 59);
            assert_eq!(result.get_pixel(300, 0)[3], 0);
        }
        for alpha in [0, 255] {
            let preset =
                Adjustments::auto_levels(&RgbaImage::from_pixel(4, 4, gray(60, alpha))).greyscale();
            assert_eq!(
                preset,
                Adjustments {
                    saturation: -100,
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn live_comparison_cancel_and_full_resolution_apply_use_one_edit() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_fn(1350, 60, |x, _| Rgba([(x % 190) as u8, 80, 60, 200])),
            format: "PNG".into(),
        });
        viewer.original = Some(source.clone());
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        viewer.canvas.rotate_by(90.);
        viewer.canvas.set_zoom(2.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 540.));
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| v.show_light_color(ctx),
            )
        };
        let label = |out: &egui::FullOutput, name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == name => {
                        let center = t.pos + t.galley.size() * 0.5;
                        assert!(screen.contains(center), "{name} outside the window");
                        Some(center)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let painted = |out: &egui::FullOutput| -> TextureId {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) => Some(m.texture_id),
                    _ => None,
                })
                .expect("image preview")
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |v: &mut Viewer, p| {
            frame(v, vec![Event::PointerMoved(p)]);
            frame(v, vec![button(p, true)]);
            frame(v, vec![button(p, false)]);
        };

        // Open and cancel a changed preview, then repeat and apply it.
        theme::apply(&ctx, crate::layout::Layout::FloatingControls);
        for apply in [false, true] {
            ctx.set_theme(if apply {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            viewer.start_light_color(&ctx);
            frame(&mut viewer, vec![]);
            let out = frame(&mut viewer, vec![]);
            let mut last_value = None;
            for name in [
                "Brightness",
                "Contrast",
                "Shadows",
                "Highlights",
                "Warmth",
                "Saturation",
            ] {
                let pos = label(&out, name);
                let rail = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Rect(r)
                            if r.rect.width() > 100.
                                && r.rect.height() < 12.
                                && r.rect.center().y > pos.y
                                && r.rect.center().y < pos.y + 35. =>
                        {
                            assert_ne!(
                                r.fill,
                                ctx.style().visuals.window_fill,
                                "visible slider track"
                            );
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .expect("adjustment slider");
                click(
                    &mut viewer,
                    pos2(rail.left() + rail.width() * 0.7, rail.center().y),
                );
                let values = viewer.light_color.as_ref().unwrap().values;
                assert_ne!(last_value, Some(values));
                last_value = Some(values);
            }
            let start = Instant::now();
            while viewer.light_color.as_ref().unwrap().levels.is_none() {
                frame(&mut viewer, vec![]);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            let levels = Adjustments::auto_levels(&source.pixels);
            let (button_name, preset) = if apply {
                ("Auto Enhance", levels.enhance())
            } else {
                ("Auto Greyscale", levels.greyscale())
            };
            click(&mut viewer, label(&out, button_name));
            assert_eq!(viewer.light_color.as_ref().unwrap().values, preset);
            let start = Instant::now();
            let adjusted = loop {
                let out = frame(&mut viewer, vec![]);
                let s = viewer.light_color.as_ref().unwrap();
                if let Some(texture) = &s.adjusted {
                    assert_eq!(painted(&out), texture.id());
                    break texture.id();
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            };
            let compare = label(&out, "Compare");
            frame(&mut viewer, vec![Event::PointerMoved(compare)]);
            let held = frame(&mut viewer, vec![button(compare, true)]);
            assert_eq!(
                painted(&held),
                viewer.light_color.as_ref().unwrap().original.id()
            );
            let released = frame(&mut viewer, vec![button(compare, false)]);
            assert_eq!(painted(&released), adjusted);
            assert!(!viewer.edit_history.can_undo());
            assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));

            let expected = preset.render(&source.pixels);
            click(
                &mut viewer,
                label(&out, if apply { "Apply" } else { "Cancel" }),
            );
            if !apply {
                assert!(viewer.light_color.is_none());
                assert!(!viewer.edit_history.can_undo());
                continue;
            }
            let start = Instant::now();
            while viewer.editing_image {
                viewer.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
            assert_eq!(viewer.canvas.angle, 90.);
            assert_eq!(viewer.canvas.zoom_ratio(), 2.);
            viewer.step_edit_history(false);
            assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));
            assert!(!viewer.edit_history.can_undo());
            viewer.step_edit_history(true);
            assert_eq!(viewer.picture.as_ref().unwrap().0.pixels, expected);
        }
    }
}
