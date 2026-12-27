//! Presentation-only styling. Keep slide effects independent of image edits,
//! the normal viewing background, and the zoom level saved for browsing.
use super::{InfoPane, Slideshow, Viewer, load_texture, path_name, tr};
use crate::layout::{Backdrop, Presentation};
use eframe::egui::{self, Color32, Rect, Vec2, vec2};
use image::RgbaImage;

#[derive(Default)]
pub(super) struct Slide {
    blur: Option<egui::TextureHandle>,
    progress: f32,
}

impl Backdrop {
    fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Black => "Black",
            Self::White => "White",
            Self::Color => "Color",
            Self::Blur => "Blurred photo",
        }
    }
}

pub(super) fn options(ui: &mut egui::Ui, style: &mut Presentation) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Background"));
        egui::ComboBox::from_id_salt("slide-background")
            .selected_text(tr(style.background.label()))
            .show_ui(ui, |ui| {
                for bg in [
                    Backdrop::Theme,
                    Backdrop::Black,
                    Backdrop::White,
                    Backdrop::Color,
                    Backdrop::Blur,
                ] {
                    ui.selectable_value(&mut style.background, bg, tr(bg.label()));
                }
            });
        if style.background == Backdrop::Color {
            ui.color_edit_button_srgb(&mut style.color);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut style.filename, tr("File names"));
        ui.checkbox(&mut style.date, tr("Date taken"));
    });
    ui.checkbox(&mut style.motion, tr("Gentle pan and zoom"));
}

// A deliberately small, fixed-cost colour wash. Never copy or blur a whole
// camera original on the UI thread, even for a panorama.
fn soft_background(image: &RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    let scale = 96. / w.max(h) as f32;
    let (tw, th) = (
        (w as f32 * scale).round().max(1.) as u32,
        (h as f32 * scale).round().max(1.) as u32,
    );
    let sample = RgbaImage::from_fn(tw, th, |x, y| {
        *image.get_pixel((2 * x + 1) * w / (2 * tw), (2 * y + 1) * h / (2 * th))
    });
    image::imageops::fast_blur(&sample, 5.)
}

impl Slideshow {
    pub(super) fn paint_backdrop(&mut self, ui: &egui::Ui, image: &RgbaImage) {
        let view = ui.available_rect_before_wrap();
        if !view.is_positive() {
            return;
        }
        let painter = ui.painter().with_clip_rect(view);
        let style = self.current.presentation;
        let color = match style.background {
            Backdrop::Theme => return,
            Backdrop::Black => Color32::BLACK,
            Backdrop::White => Color32::WHITE,
            Backdrop::Color => Color32::from_rgb(style.color[0], style.color[1], style.color[2]),
            Backdrop::Blur => {
                let tex = self.slide.blur.get_or_insert_with(|| {
                    load_texture(ui.ctx(), "slide-backdrop", &soft_background(image))
                });
                let ratio = (view.size() / tex.size_vec2()).max_elem();
                let uv = Rect::from_center_size(
                    egui::pos2(0.5, 0.5),
                    view.size() / tex.size_vec2() / ratio,
                );
                painter.image(tex.id(), view, uv, Color32::WHITE);
                Color32::from_black_alpha(88)
            }
        };
        painter.rect_filled(view, 0, color);
    }

    pub(super) fn motion(&mut self, ui: &egui::Ui) -> Option<f32> {
        if !self.current.presentation.motion || ui.style().animation_time == 0. {
            self.slide.progress = 0.;
            return None;
        }
        if !self.paused && self.advance_at.is_some() {
            let dt = ui.input(|i| i.stable_dt.clamp(0., 0.1));
            self.slide.progress =
                (self.slide.progress + dt / self.current.seconds.max(1) as f32).min(1.);
            if self.slide.progress < 1. {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        let t = self.slide.progress;
        Some(t * t * (3. - 2. * t))
    }
}

fn date_label(info: &InfoPane) -> Option<String> {
    let tags = info
        .loaded
        .as_ref()
        .map(|m| &m.details)
        .or_else(|| info.overlay.as_ref().map(|m| &m.details))?;
    let date = tags
        .iter()
        .find(|(name, _)| name == "Date taken")?
        .1
        .get(..10)?;
    chrono::NaiveDate::parse_from_str(&date.replace(':', "-"), "%Y-%m-%d")
        .ok()
        .map(|d| d.to_string())
}

impl Viewer {
    pub(super) fn request_slide_date(&self) {
        if self
            .slideshow
            .as_ref()
            .is_some_and(|s| s.current.presentation.date)
            && self.info.loaded.is_none()
            && self.info.overlay.is_none()
            && !self.info.visible
            && let Some(path) = &self.file
        {
            self.details
                .submit((self.image_request, path.clone(), false));
        }
    }

    pub(super) fn slide_caption(&self, ui: &egui::Ui, view: Rect) {
        let Some(show) = &self.slideshow else { return };
        let style = show.current.presentation;
        let name = self
            .file
            .as_deref()
            .filter(|_| style.filename)
            .map(path_name);
        let date = style.date.then(|| date_label(&self.info)).flatten();
        let label = match (name, date) {
            (Some(name), Some(date)) => format!("{name}   ·   {date}"),
            (Some(s), None) | (None, Some(s)) => s,
            _ => return,
        };
        let painter = ui.painter().with_clip_rect(view);
        let mut job = egui::text::LayoutJob::simple_singleline(
            label,
            egui::FontId::proportional(15.),
            Color32::WHITE,
        );
        job.wrap.max_width = (view.width() - 56.).max(1.);
        job.wrap.max_rows = 1;
        let galley = painter.layout_job(job);
        let center = view.center_bottom() - vec2(0., 36.);
        let plate = Rect::from_center_size(center, galley.size() + Vec2::new(28., 14.));
        painter.rect_filled(plate, 12, Color32::from_black_alpha(184));
        painter.galley(center - galley.size() * 0.5, galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::{Capture, Decoded, Entry, SlideshowDefaults};
    use std::sync::Arc;

    #[test]
    fn slideshow_caption_and_motion_are_optional_and_reset_after_playback() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.slideshow_defaults = SlideshowDefaults::default();
        let photo = Arc::new(Decoded {
            format: "PNG".into(),
            pixels: RgbaImage::new(480, 360),
        });
        viewer.picture = Some((
            photo.clone(),
            load_texture(&ctx, "show-test", &photo.pixels),
        ));
        viewer.entries = ["scene.png", "another.png"]
            .map(|n| Entry::selected(n.into()))
            .into();
        viewer.file = Some("scene.png".into());
        viewer.info.overlay = Some(Capture {
            byte_len: 10,
            details: vec![("Date taken".into(), "2024:02:29 20:14:15".into())],
        });
        viewer.start_slideshow(&ctx);
        let draw = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(680., 420.))),
                    ..Default::default()
                },
                |ctx| v.workspace(ctx),
            )
        };
        let caption = |result: egui::FullOutput| {
            result
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        Some(t.galley.text())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let initial = caption(draw(&mut viewer));
        assert!(!initial.contains("scene.png") && !initial.contains("2024-02-29"));
        let show = viewer.slideshow.as_mut().unwrap();
        show.advance_at = Some(3.);
        show.current.presentation = Presentation {
            background: Backdrop::Blur,
            date: true,
            filename: true,
            motion: true,
            ..Default::default()
        };
        let text = caption(draw(&mut viewer));
        assert!(
            text.contains("scene.png") && text.contains("2024-02-29"),
            "{text}"
        );
        let value = viewer.canvas.slide_motion.unwrap();
        assert!(value > 0.);
        let show = viewer.slideshow.as_mut().unwrap();
        let blur = show.slide.blur.as_ref().unwrap();
        assert!(blur.size_vec2().max_elem() <= 96.);
        let blur_id = blur.id();
        show.paused = true;
        viewer.info.overlay = None;
        let no_date = caption(draw(&mut viewer));
        assert!(no_date.contains("scene.png") && !no_date.contains("2024-02-29"));
        assert_eq!(viewer.canvas.slide_motion, Some(value));
        assert_eq!(
            viewer
                .slideshow
                .as_ref()
                .unwrap()
                .slide
                .blur
                .as_ref()
                .unwrap()
                .id(),
            blur_id
        );
        viewer.stop_slideshow(&ctx);
        assert!(viewer.canvas.slide_motion.is_none() && viewer.canvas.zoom.is_none());
        assert_eq!(
            viewer.slideshow_defaults.presentation,
            Presentation::default()
        );
        assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &photo));
    }

    #[test]
    fn blur_is_bounded_for_small_and_extremely_wide_images() {
        for (w, h) in [(1, 1), (1, 1000), (6000, 1), (50, 30)] {
            let photo = RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
            let bg = soft_background(&photo);
            assert_eq!(bg.width().max(bg.height()), 96);
            assert!(bg.width().min(bg.height()) >= 1);
        }
    }
}
