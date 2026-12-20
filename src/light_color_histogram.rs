use eframe::egui::{self, Color32, Rect, Stroke, vec2};
use image::RgbaImage;

/// A bounded sample from the same pixels shown in the preview, weighted by alpha.
pub(super) struct Histogram([[u32; 128]; 3]);
impl Histogram {
    pub(super) fn new(photo: &RgbaImage) -> Self {
        let mut rgb = [[0; 128]; 3];
        let step = (photo.as_raw().len() / 4).div_ceil(90_000).max(1);
        for pix in photo.pixels().step_by(step) {
            for (c, bins) in rgb.iter_mut().enumerate() {
                bins[pix[c] as usize / 2] += u32::from(pix[3]);
            }
        }
        Self(rgb)
    }
    pub(super) fn paint(&self, ui: &egui::Ui, area: Rect) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(area));
        p.rect_filled(area, 8, Color32::from_rgb(23, 30, 43));
        let inner = area.shrink(6.);
        for i in 1..4 {
            p.vline(
                inner.left() + inner.width() * i as f32 / 4.,
                inner.y_range(),
                (1., Color32::from_white_alpha(34)),
            );
        }
        let peak = (*self.0.iter().flatten().max().unwrap()).max(1) as f32;
        for (bins, ink) in self.0.iter().zip([
            Color32::from_rgb(255, 120, 111),
            Color32::from_rgb(79, 218, 156),
            Color32::from_rgb(100, 173, 255),
        ]) {
            let line = bins
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let point = inner.left_bottom()
                        + vec2(
                            i as f32 * inner.width() / 127.,
                            -inner.height() * (*n as f32 / peak).sqrt(),
                        );
                    p.vline(
                        point.x,
                        point.y..=inner.bottom(),
                        (inner.width() / 127., ink.gamma_multiply(0.17)),
                    );
                    point
                })
                .collect();
            p.add(egui::Shape::line(line, Stroke::new(1.35_f32, ink)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn histogram_updates_from_visible_pixels_and_preserves_channel_order() {
        let mut photo = RgbaImage::from_pixel(5, 1, Rgba([255, 0, 32, 0]));
        photo[(0, 0)] = Rgba([110, 20, 232, 64]);
        let hist = Histogram::new(&photo);
        assert_eq!(hist.0[0].iter().sum::<u32>(), 64);
        assert_eq!((hist.0[0][55], hist.0[1][10], hist.0[2][116]), (64, 64, 64));
        let adjusted = super::super::Adjustments {
            brightness: 20,
            ..Default::default()
        }
        .render(&photo);
        assert_ne!(hist.0, Histogram::new(&adjusted).0);
    }
}
