//! Illustrate a slider on the same small crop used by the preset strip.
//! Only the currently hovered example needs its own texture.
use super::{Adjustments, RgbaImage, TextureHandle, inspect};
use crate::{i18n::tr, viewer::load_texture};
use eframe::egui::{self, Color32, Rect, Ui, vec2};

#[derive(Default)]
pub(super) struct Guide {
    pub(super) thumb: Option<RgbaImage>,
    example: Option<(Adjustments, TextureHandle)>,
}

fn sample(name: &str, preset: Option<Adjustments>) -> (&'static str, Adjustments) {
    let mut example = Adjustments::default();
    let hint = match name {
        "Strength" => {
            example = preset.unwrap_or_default();
            "Adjust the strength of the selected look."
        }
        "Exposure" => {
            example.exposure = 44;
            "Change exposure by up to two stops."
        }
        "Brightness" => {
            example.brightness = 38;
            "Lighten or darken the whole photo."
        }
        "Contrast" => {
            example.contrast = 38;
            "Increase or soften the difference between light and dark."
        }
        "Shadows" => {
            example.shadows = 100;
            "Adjust dark areas while keeping pure black."
        }
        "Highlights" => {
            example.highlights = -100;
            "Adjust bright areas while keeping pure white."
        }
        "Whites" => {
            example.whites = -100;
            "Set the brightest tones, including pure white."
        }
        "Blacks" => {
            example.blacks = 100;
            "Set the darkest tones, including pure black."
        }
        "Warmth" => {
            example.warmth = 96;
            "Balance cool blue and warm amber tones."
        }
        "Tint" => {
            example.tint = 90;
            "Correct a green or magenta cast."
        }
        "Saturation" => {
            example.saturation = 72;
            "Change the intensity of all colors."
        }
        "Vibrance" => {
            example.vibrance = 100;
            "Adjust muted colors more than vivid ones."
        }
        "Clarity" => {
            example.clarity = 94;
            "Bring out texture or soften fine contrast."
        }
        "Dehaze" => {
            example.dehaze = 84;
            "Reduce or add atmospheric haze."
        }
        "Vignette" => {
            example.vignette = 85;
            "Darken or lighten the edges of the photo."
        }
        "Film grain" => {
            example.grain = 100;
            "Add fine, film-like texture."
        }
        "Sharpness" => {
            example.sharpness = 100;
            "Make edges more distinct."
        }
        "Noise reduction" => {
            example.denoise = 100;
            "Smooth grainy areas while preserving edges."
        }
        _ => unreachable!("unknown Light & Color slider"),
    };
    (hint, example)
}

impl Guide {
    pub(super) fn tip(
        &mut self,
        ui: &mut Ui,
        name: &str,
        original: Option<&TextureHandle>,
        preset: Option<Adjustments>,
        changed: bool,
    ) {
        ui.set_width(224.);
        ui.strong(tr(name));
        let (hint, values) = sample(name, preset);
        if let (Some(source), Some(before)) = (&self.thumb, original) {
            if !self
                .example
                .as_ref()
                .is_some_and(|(last, _)| *last == values)
            {
                let texture = load_texture(ui.ctx(), "Adjustment example", &values.render(source));
                self.example = Some((values, texture));
            }
            let after = &self.example.as_ref().unwrap().1;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                for (label, image) in [("Before", before), ("After", after)] {
                    let (r, _) = ui.allocate_exact_size(vec2(109., 102.), egui::Sense::hover());
                    egui::Image::new(image)
                        .corner_radius(6)
                        .paint_at(ui, Rect::from_min_size(r.min, vec2(109., 83.)));
                    ui.painter().text(
                        r.center_bottom(),
                        egui::Align2::CENTER_BOTTOM,
                        tr(label),
                        egui::FontId::proportional(11.),
                        ui.visuals().weak_text_color(),
                    );
                }
            });
        }
        ui.label(tr(hint));
        if changed {
            ui.weak(tr("Double-click to reset."));
        }
    }
}

pub(super) fn clipping_tip(ui: &mut Ui) {
    ui.set_width(218.);
    ui.strong(tr("Show clipping"));
    let (band, _) = ui.allocate_exact_size(vec2(216., 16.), egui::Sense::hover());
    for i in 0..18 {
        let rect = Rect::from_min_size(
            band.min + vec2(i as f32 * 12., 0.),
            vec2(11., band.height()),
        );
        let color = match i {
            0 => inspect::SHADOW,
            17 => inspect::LIGHT,
            _ => Color32::from_gray(i * 15),
        };
        ui.painter().rect_filled(rect, 2, color);
    }
    ui.label(tr("Blue marks pure black. Red marks pure white."));
}

fn percentage(value: f32) -> String {
    if value == 0. {
        "0%".into()
    } else if value < 0.1 {
        "<0.1%".into()
    } else {
        format!("{value:.1}%")
    }
}

pub(super) fn clipping_summary(ui: &mut Ui, values: Option<[f32; 2]>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let width = (ui.available_width() - 6.) * 0.5;
        for (i, (name, color)) in [("Shadows", inspect::SHADOW), ("Highlights", inspect::LIGHT)]
            .into_iter()
            .enumerate()
        {
            let pct = values.map_or_else(|| "…".into(), |v| percentage(v[i]));
            let text = format!("{}  {pct}", tr(name));
            let (rect, response) = ui.allocate_exact_size(vec2(width, 23.), egui::Sense::hover());
            let face = ui.visuals().window_fill.lerp_to_gamma(color, 0.12);
            let painter = ui.painter();
            painter.rect_filled(rect, 7, face);
            painter.circle_filled(rect.left_center() + vec2(10., 0.), 4., color);
            let size = crate::theme::caption_size(ui, &text, 12., width - 24.);
            painter.text(
                rect.center() + vec2(5., 0.),
                egui::Align2::CENTER_CENTER,
                &text,
                egui::FontId::proportional(size),
                ui.visuals().text_color(),
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
            response.on_hover_text(format!(
                "{} · {}",
                tr("Preview"),
                tr("Blue marks pure black. Red marks pure white.")
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn examples_only_render_on_the_small_preview_and_keep_alpha() {
        let photo = RgbaImage::from_fn(36, 30, |x, y| {
            image::Rgba([(7 * x) as u8, (8 * y) as u8, 80, 174])
        });
        for name in [
            "Strength",
            "Exposure",
            "Brightness",
            "Contrast",
            "Shadows",
            "Highlights",
            "Whites",
            "Blacks",
            "Warmth",
            "Tint",
            "Saturation",
            "Vibrance",
            "Clarity",
            "Dehaze",
            "Vignette",
            "Film grain",
            "Sharpness",
            "Noise reduction",
        ] {
            let (hint, example) = sample(name, Some(Adjustments::filters()[0].1));
            assert!(!hint.is_empty());
            assert_ne!(example, Adjustments::default(), "{name}");
            let out = example.render(&photo);
            assert_eq!(out.dimensions(), photo.dimensions());
            assert!(out.pixels().all(|p| p[3] == 174));
        }
        assert_eq!(percentage(0.), "0%");
        assert_eq!(percentage(0.01), "<0.1%");
        assert_eq!(percentage(11.23), "11.2%");
    }
}
