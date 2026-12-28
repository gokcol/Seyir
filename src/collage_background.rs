//! Paper is generated from small previews. The same texture covers the gallery,
//! composition and cut-out masks. No second full-resolution canvas is needed.
use super::*;
use image::{GenericImageView, Pixel, Rgba, RgbaImage, imageops};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Background {
    #[default]
    Solid,
    Gradient([u8; 3]),
    // Use a frame number, never a path outside the project.
    Blur(usize),
}

impl Background {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid color",
            Self::Gradient(_) => "Gradient",
            Self::Blur(_) => "Blurred photo",
        }
    }

    pub(super) fn valid(self) -> bool {
        !matches!(self, Self::Blur(i) if i >= WALL_LIMIT)
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Paper {
    base: [u8; 3],
    end: Option<[u8; 3]>,
    pub(super) photo: Option<PathBuf>,
    size: [u32; 2],
}

impl Plan {
    pub(super) fn paper(&self) -> Option<Paper> {
        let size = self.size();
        let mut paper = Paper {
            base: self.background,
            end: None,
            photo: None,
            size: [size.x as u32, size.y as u32],
        };
        match self.backdrop {
            Background::Solid => return None,
            Background::Gradient(end) => paper.end = Some(end),
            Background::Blur(frame) => {
                let index = self.photo_index(frame).unwrap_or_default();
                paper.photo = Some(self.photos.get(index)?.path.clone());
            }
        }
        Some(paper)
    }

    pub(super) fn export_paper(&self) -> Result<Option<RgbaImage>, String> {
        let Some(paper) = self.paper() else {
            return Ok(None);
        };
        let pixels = paper
            .photo
            .as_ref()
            .map(|path| decode::thumbnail(path, preview_edge(self.photos.len())))
            .transpose()?;
        Ok(paper.texture(pixels.as_ref()))
    }
}

impl Paper {
    pub(super) fn texture(&self, pixels: Option<&RgbaImage>) -> Option<RgbaImage> {
        let [r, g, b] = self.base;
        if let Some(end) = self.end {
            return Some(RgbaImage::from_fn(1, 256, |_, y| {
                let [r, g, b] = std::array::from_fn(|i| {
                    ((u32::from(self.base[i]) * (255 - y) + u32::from(end[i]) * y + 127) / 255)
                        as u8
                });
                Rgba([r, g, b, 255])
            }));
        }
        let pixels = pixels?;
        let [w, h] = self.size;
        let factor = (pixels.width() as f32 / w as f32).min(pixels.height() as f32 / h as f32);
        let [cw, ch] = [w, h].map(|n| ((n as f32 * factor).round() as u32).max(1));
        let view = pixels.view(
            (pixels.width() - cw) / 2,
            (pixels.height() - ch) / 2,
            cw,
            ch,
        );
        let [tw, th] = [w, h].map(|n| (n * 144 / w.max(h)).max(1));
        let mut reduced = imageops::resize(&*view, tw, th, imageops::FilterType::Triangle);
        for pixel in reduced.pixels_mut() {
            let mut paper = Rgba([r, g, b, 255]);
            paper.blend(pixel);
            *pixel = paper;
        }
        Some(imageops::blur(&reduced, 6.))
    }
}

// Sample each photograph equally, so a large panorama doesn't drown out
// a small portrait. Choose distinct, frequent colours and ignore transparency.
pub(super) fn palette<'a>(pictures: impl Iterator<Item = &'a RgbaImage>) -> Vec<[u8; 3]> {
    let mut bins = [[0u32; 4]; 512];
    for picture in pictures {
        let (w, h) = picture.dimensions();
        for y in 0..16 {
            for x in 0..16 {
                let [r, g, b, a] = picture[((2 * x + 1) * w / 32, (2 * y + 1) * h / 32)].0;
                if a < 128 {
                    continue;
                }
                let bin = &mut bins
                    [usize::from(r >> 5) * 64 + usize::from(g >> 5) * 8 + usize::from(b >> 5)];
                for (sum, v) in bin.iter_mut().zip([r, g, b, 1]) {
                    *sum += u32::from(v);
                }
            }
        }
    }
    bins.sort_unstable_by_key(|v| std::cmp::Reverse(v[3]));
    let mut colors: Vec<[u8; 3]> = Vec::new();
    for [r, g, b, count] in bins {
        if count == 0 || colors.len() == 6 {
            break;
        }
        let rgb = [r, g, b].map(|v| (v / count) as u8);
        if colors.iter().all(|other| {
            other
                .iter()
                .zip(rgb)
                .map(|(&a, b)| i32::from(a.abs_diff(b)).pow(2))
                .sum::<i32>()
                > 45 * 45
        }) {
            colors.push(rgb);
        }
    }
    colors
}

// The footer sits near the bottom of the paper. Sample its central
// band so a dark blurred photo gets light text even with a white theme.
pub(super) fn caption_ink(paper: &RgbaImage) -> [u8; 3] {
    let mut sums = [0u32; 3];
    for i in 1..=9 {
        let color = paper[(paper.width() * i / 10, paper.height() * 9 / 10)];
        for (sum, &channel) in sums.iter_mut().zip(&color.0) {
            *sum += u32::from(channel);
        }
    }
    ink(sums.map(|v| (v / 9) as u8))
}

pub(super) fn ink(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(u32::from);
    if 3 * r + 6 * g + b > 1450 {
        [34, 35, 45]
    } else {
        [255, 252, 244]
    }
}

impl Editor {
    pub(super) fn backdrop_texture(&self) -> Option<&TextureHandle> {
        let preview = self.preview.as_ref()?;
        preview
            .paper
            .as_ref()
            .filter(|_| !matches!(self.plan.backdrop, Background::Solid))
    }

    pub(super) fn background_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Background"));
            self.palette_button(ui);
        });
        let frame = self.plan.frame_of(self.selected);
        let end = self.plan.theme.palette().1;
        let current = self.plan.backdrop;
        egui::ComboBox::from_id_salt("collage-paper")
            .width(ui.available_width())
            .selected_text(tr(current.label()))
            .show_ui(ui, |ui| {
                for option in [
                    Background::Solid,
                    Background::Gradient(end),
                    Background::Blur(frame),
                ] {
                    let selected = current.label() == option.label();
                    if ui.selectable_label(selected, tr(option.label())).clicked() && !selected {
                        self.plan.backdrop = option;
                    }
                }
            });
        if let Background::Blur(source) = &mut self.plan.backdrop {
            if !self.plan.photos.is_empty() {
                let use_photo = ui.add(
                    ActionButton::row(Glyph::Image, tr("Use selected photo"))
                        .active(*source == frame),
                );
                if use_photo.clicked() {
                    *source = frame;
                }
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            theme::color_picker(ui, &mut self.plan.background).on_hover_text(tr("Background"));
            if let Background::Gradient(other) = &mut self.plan.backdrop {
                if ui
                    .add(ActionButton::new(Glyph::Swap, "Swap sides").compact(true))
                    .clicked()
                {
                    std::mem::swap(&mut self.plan.background, other);
                }
                theme::color_picker(ui, other).on_hover_text(tr("Gradient"));
            }
        });
        if let Some(p) = &self.preview
            && !p.colors.is_empty()
        {
            ui.weak(tr("Photo colors"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for &[r, g, b] in &p.colors {
                    let label = format!("#{r:02X}{g:02X}{b:02X}");
                    let selected = self.plan.background == [r, g, b];
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            &label,
                        )
                    });
                    ui.painter()
                        .rect_filled(rect.shrink(3.), 6., Color32::from_rgb(r, g, b));
                    let stroke = if selected || response.hovered() || response.has_focus() {
                        egui::Stroke::new(1.5, ui.visuals().selection.stroke.color)
                    } else {
                        ui.visuals().window_stroke
                    };
                    ui.painter()
                        .rect_stroke(rect, 8., stroke, StrokeKind::Inside);
                    if response.on_hover_text(label).clicked() {
                        self.plan.background = [r, g, b];
                    }
                }
            });
        }
    }
}
