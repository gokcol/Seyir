//! Preview non-destructive adjustments and commit them to the working image on Apply.
use super::{Decoded, Loaded, Reply, Viewer, post, scaled};
use crate::work::Latest;
#[path = "light_color_palette.rs"]
mod palette;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;
use std::sync::{Arc, mpsc};

#[path = "adjustment_presets.rs"]
mod presets;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Adjustments {
    brightness: i32,
    contrast: i32,
    shadows: i32,
    highlights: i32,
    warmth: i32,
    saturation: i32,
    tint: i32,
    vibrance: i32,
    sharpness: i32,
    denoise: i32,
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// Use luminance detail to avoid adding color fringes along edges.
fn detail(source: &RgbaImage, x: u32, y: u32, center: f32) -> f32 {
    let mut sum = 0.;
    let mut weight = 0.;
    for (nx, ny) in [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ] {
        if let Some(pixel) = source.get_pixel_checked(nx, ny) {
            let [r, g, b, a] = pixel.0;
            weight += f32::from(a);
            sum += f32::from(a) * luminance([r, g, b].map(f32::from));
        }
    }
    if weight == 0. {
        0.
    } else {
        center - sum / weight
    }
}

// Range-weighted 3x3 smoothing. Ignore transparent pixels and strong colour edges.
fn smooth(image: &RgbaImage, x: u32, y: u32, center: [u8; 3], strength: i32) -> [u8; 3] {
    let amount = strength as f32 / 100.;
    let cutoff = 16. + 44. * amount;
    let mut total = 0.;
    let mut sum = [0.; 3];
    for ny in y.saturating_sub(1)..=(y + 1).min(image.height() - 1) {
        for nx in x.saturating_sub(1)..=(x + 1).min(image.width() - 1) {
            let other = image[(nx, ny)].0;
            let diff = (0..3).map(|i| other[i].abs_diff(center[i])).max().unwrap();
            let weight = (1. - f32::from(diff) / cutoff).max(0.) * f32::from(other[3]);
            for i in 0..3 {
                sum[i] += weight * f32::from(other[i]);
            }
            total += weight;
        }
    }
    std::array::from_fn(|i| {
        (f32::from(center[i]) * (1. - amount) + amount * sum[i] / total).round() as u8
    })
}

impl Adjustments {
    fn presets() -> [(&'static str, Self); 5] {
        let base = Self::default();
        [
            (
                "Natural",
                Self {
                    contrast: 4,
                    vibrance: 10,
                    sharpness: 10,
                    ..base
                },
            ),
            (
                "Vivid",
                Self {
                    contrast: 10,
                    vibrance: 32,
                    saturation: 8,
                    ..base
                },
            ),
            (
                "Warm",
                Self {
                    warmth: 32,
                    tint: 5,
                    ..base
                },
            ),
            (
                "Cool",
                Self {
                    warmth: -28,
                    tint: -4,
                    ..base
                },
            ),
            (
                "Mono",
                Self {
                    contrast: 10,
                    saturation: -100,
                    ..base
                },
            ),
        ]
    }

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
        let tint = self.tint as f32 * 0.3;
        let vibrance = self.vibrance as f32 / 100.;
        let sharpness = self.sharpness as f32 / 100.;
        let saturation = 1. + self.saturation as f32 / 100.;
        // Tint midtones most strongly so neutral black and white stay neutral.
        let levels: [[f32; 3]; 256] = std::array::from_fn(|i| {
            let midtone = (i as f32 - 127.5) / 127.5;
            let weight = 1. - midtone * midtone;
            let value = (i as f32 - 127.5) * contrast + 127.5 + brightness;
            [
                value + weight * (warmth + tint),
                value - weight * tint,
                value + weight * (tint - warmth),
            ]
        });
        for (x, y, pixel) in output.enumerate_pixels_mut() {
            let [r, g, b, a] = pixel.0;
            if a == 0 {
                continue;
            }
            let [r, g, b] = if self.denoise > 0 {
                smooth(source, x, y, [r, g, b], self.denoise)
            } else {
                [r, g, b]
            };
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
            let mut shift = strength as f32 * 0.30 * (1. - distance * distance);
            if sharpness > 0. {
                shift += sharpness * detail(source, x, y, luminance([r, g, b].map(f32::from)));
            }
            // Boost muted colors more than already saturated ones.
            let saturation = if vibrance != 0. {
                let [r, g, b] = rgb;
                let chroma = (r.max(g).max(b) - r.min(g).min(b)).min(255.);
                saturation * (1. + vibrance * (1. - chroma / 255.))
            } else {
                saturation
            };
            let [r, g, b] =
                rgb.map(|channel| (luma + shift + saturation * (channel - luma)).round() as u8);
            pixel.0 = [r, g, b, a];
        }
        output
    }
}

enum Preview {
    Ready {
        thumbnails: Vec<ColorImage>,
        levels: Adjustments,
    },
    Adjusted(Adjustments, ColorImage),
}

pub(super) struct Session {
    presets: presets::Presets,
    levels: Option<Adjustments>,
    values: Adjustments,
    thumbnails: Vec<TextureHandle>,
    tab: palette::Tab,
    pub(super) comparing: bool,
    adjusted: Option<TextureHandle>,
    worker: Latest<Adjustments>,
    previews: mpsc::Receiver<Preview>,
    applying: bool,
}

impl Session {
    fn new(ctx: &egui::Context, source: Arc<Decoded>, angle: f32) -> Self {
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
                let small = scaled(&p, 180);
                let oriented = crate::canvas::oriented_pixels(&small, angle).unwrap_or(small);
                let thumb = image::DynamicImage::ImageRgba8(oriented)
                    .resize_to_fill(110, 84, image::imageops::FilterType::Triangle)
                    .into_rgba8();
                let thumbnails = Adjustments::presets()
                    .into_iter()
                    .map(|(_, preset)| to_texture(&preset.render(&thumb)))
                    .collect();
                publish(Preview::Ready {
                    thumbnails,
                    levels: Adjustments::auto_levels(&source.pixels),
                });
                p
            });
            if values != Adjustments::default() {
                publish(Preview::Adjusted(
                    values,
                    to_texture(&values.render(pixels)),
                ));
            }
        });
        worker.submit(Adjustments::default());
        Self {
            values: Adjustments::default(),
            thumbnails: Vec::new(),
            tab: palette::Tab::Light,
            comparing: false,
            adjusted: None,
            levels: None,
            presets: presets::Presets::load(),
            worker,
            previews,
            applying: false,
        }
    }

    fn receive_preview(&mut self, ctx: &egui::Context) {
        for preview in self.previews.try_iter() {
            match preview {
                Preview::Ready { thumbnails, levels } => {
                    self.thumbnails = thumbnails
                        .into_iter()
                        .map(|image| {
                            ctx.load_texture("Light & Color preset", image, TextureOptions::LINEAR)
                        })
                        .collect();
                    self.levels = Some(levels);
                }
                Preview::Adjusted(values, image) => {
                    // While dragging, display the latest completed frame. Ignore
                    // late results after a reset or a different preset selection.
                    if self.values == Adjustments::default()
                        || (values != self.values && !ctx.input(|i| i.pointer.primary_down()))
                    {
                        continue;
                    }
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

    pub(super) fn preview(&self) -> Option<egui::TextureId> {
        if self.comparing || self.values == Adjustments::default() {
            None
        } else {
            self.adjusted.as_ref().map(TextureHandle::id)
        }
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
        if let Some((source, _)) = &self.picture {
            self.transition = None;
            self.light_color = Some(Session::new(ctx, source.clone(), self.canvas.angle));
            ctx.request_repaint();
            self.editing_image = true;
        }
    }

    pub(super) fn show_light_color(&mut self, ctx: &egui::Context) {
        let (Some(session), Some((source, _))) = (&mut self.light_color, &self.picture) else {
            return;
        };
        match session.show(ctx, &mut self.copied_adjustments) {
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
    use crate::theme;
    use egui::{Event, Pos2, Rect, Shape, TextureId, pos2, vec2};
    use image::Rgba;
    use std::time::{Duration, Instant};

    #[test]
    fn noise_reduction_smooths_flat_areas_without_bleeding_across_edges() {
        let mut p = RgbaImage::from_pixel(5, 3, Rgba([105, 105, 105, 255]));
        p[(1, 1)] = Rgba([120, 120, 120, 200]);
        for y in 0..3 {
            p[(3, y)] = Rgba([255, 0, 0, 255]);
            p[(4, y)] = Rgba([255, 99, 99, 0]);
        }
        let adjusted = Adjustments {
            denoise: 80,
            ..Default::default()
        }
        .render(&p);
        assert!((105..120).contains(&adjusted[(1, 1)][0]));
        assert_eq!(adjusted[(1, 1)][3], 200);
        for x in [3, 4] {
            assert_eq!(adjusted[(x, 1)], p[(x, 1)]);
        }
    }
    #[test]
    fn color_and_detail_controls_preserve_alpha_and_respect_edges() {
        let source = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(
                [
                    [110, 110, 110, 255],
                    [140, 140, 140, 225],
                    [0, 0, 0, 0],
                    [128, 128, 128, 128],
                ][x as usize],
            )
        });
        let sharp = Adjustments {
            sharpness: 100,
            ..Default::default()
        }
        .render(&source);
        assert_eq!(sharp[(1, 0)], Rgba([170, 170, 170, 225]));
        assert_eq!(sharp[(2, 0)], source[(2, 0)]);
        assert_eq!(sharp[(3, 0)], source[(3, 0)]);
        let tinted = Adjustments {
            tint: 50,
            ..Default::default()
        }
        .render(&source);
        assert!(tinted[(0, 0)][0] > tinted[(0, 0)][1]);
        assert_eq!(tinted[(0, 0)][0], tinted[(0, 0)][2]);
        let colors = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([145, 120, 120, 255])
            } else {
                Rgba([255, 0, 0, 255])
            }
        });
        let vivid = Adjustments {
            vibrance: 100,
            ..Default::default()
        }
        .render(&colors);
        assert!(vivid[(0, 0)][0] > 145);
        assert_eq!(vivid[(1, 0)], colors[(1, 0)]);
        for (name, preset) in Adjustments::presets() {
            let adjusted = preset.render(&colors);
            assert_ne!(adjusted, colors, "{name}");
            if name == "Mono" {
                assert!(adjusted.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
            }
        }
    }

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
    fn palette_fits_the_minimum_window_in_every_layout_and_theme() {
        use crate::layout::Layout;
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let source = Arc::new(Decoded {
            pixels: RgbaImage::from_pixel(180, 120, Rgba([180, 90, 10, 255])),
            format: "PNG".into(),
        });
        viewer.picture = Some((
            source.clone(),
            super::super::load_texture(&ctx, "source", &source.pixels),
        ));
        viewer.original = Some(source);
        viewer.browser = false;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let mut app = eframe::Frame::_new_kittest();
        let mut frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| eframe::App::update(v, ctx, &mut app),
            )
        };
        for layout in [
            Layout::StudioDesk,
            Layout::Filmstrip,
            Layout::ContactSheet,
            Layout::ToolRail,
            Layout::FocusMode,
            Layout::FloatingControls,
        ] {
            viewer.layout = layout;
            theme::apply(&ctx, layout);
            for mode in [egui::Theme::Light, egui::Theme::Dark] {
                ctx.set_theme(mode);
                frame(&mut viewer, vec![]);
                viewer.start_light_color(&ctx);
                frame(&mut viewer, vec![]);
                frame(&mut viewer, vec![]);
                let out = frame(&mut viewer, vec![]);
                for label in [
                    "Light & Color",
                    "Auto Enhance",
                    "Auto Greyscale",
                    "Natural",
                    "Vivid",
                    "Warm",
                    "Cool",
                    "Mono",
                    "Light",
                    "Color",
                    "Detail",
                    "Brightness",
                    "Highlights",
                    "Compare",
                    "Reset",
                    "Apply",
                ] {
                    let (rect, clip) = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.job.text == label => {
                                Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} in {layout:?} {mode:?}"));
                    assert!(
                        screen.contains_rect(rect) && clip.expand(1.).contains_rect(rect),
                        "{layout:?} {mode:?} {label} {rect:?} clipped by {clip:?}"
                    );
                    if label == "Apply" {
                        assert_eq!(
                            ctx.layer_id_at(rect.center()),
                            ctx.memory(|m| m.top_modal_layer()),
                            "palette obscured in {layout:?}"
                        );
                    }
                }
                let pos = pos2(35., 130.);
                for pressed in [true, false] {
                    frame(
                        &mut viewer,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                assert!(viewer.light_color.is_some());
                for pressed in [true, false] {
                    frame(
                        &mut viewer,
                        vec![Event::Key {
                            key: egui::Key::Escape,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                }
                assert!(viewer.light_color.is_none() && !viewer.editing_image);
            }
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
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 760.));
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    v.show_light_color(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
                },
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
            let mut out = frame(&mut viewer, vec![]);
            let title = label(&out, "Light & Color");
            let dest = title + vec2(if apply { 90. } else { -90. }, -32.);
            frame(&mut viewer, vec![Event::PointerMoved(title)]);
            frame(&mut viewer, vec![button(title, true)]);
            frame(&mut viewer, vec![Event::PointerMoved(dest)]);
            frame(&mut viewer, vec![button(dest, false)]);
            out = frame(&mut viewer, vec![]);
            assert!(label(&out, "Light & Color").distance(dest) < 3.);
            let menu = |v: &mut Viewer, out: &egui::FullOutput, item: &str| {
                click(v, label(out, "…"));
                frame(v, vec![]);
                let opened = frame(v, vec![]);
                click(v, label(&opened, item));
                frame(v, vec![]);
            };
            if apply {
                // A copied recipe survives Cancel and a fresh session.
                assert_eq!(
                    viewer.light_color.as_ref().unwrap().values,
                    Adjustments::default()
                );
                menu(&mut viewer, &out, "Paste adjustments");
                assert_eq!(
                    viewer.light_color.as_ref().unwrap().values,
                    Adjustments::auto_levels(&source.pixels).greyscale()
                );
            }
            for (name, expected) in Adjustments::presets() {
                click(&mut viewer, label(&out, name));
                assert_eq!(viewer.light_color.as_ref().unwrap().values, expected);
            }
            click(&mut viewer, label(&out, "Reset"));
            assert_eq!(
                viewer.light_color.as_ref().unwrap().values,
                Adjustments::default()
            );
            for (tab, sliders) in [
                (
                    "Light",
                    &["Brightness", "Contrast", "Shadows", "Highlights"][..],
                ),
                ("Color", &["Warmth", "Tint", "Saturation", "Vibrance"][..]),
                ("Detail", &["Sharpness"][..]),
            ] {
                click(&mut viewer, label(&out, tab));
                out = frame(&mut viewer, vec![]);
                for name in sliders {
                    let pos = label(&out, name);
                    let rail = out
                        .shapes
                        .iter()
                        .find_map(|s| {
                            let rect = match &s.shape {
                                Shape::Rect(r) if r.fill != ctx.style().visuals.window_fill => {
                                    r.rect
                                }
                                Shape::Mesh(m) if m.texture_id == TextureId::default() => {
                                    m.calc_bounds()
                                }
                                _ => return None,
                            };
                            (rect.width() > 150.
                                && rect.height() < 10.
                                && rect.center().y > pos.y
                                && rect.center().y < pos.y + 35.)
                                .then_some(rect)
                        })
                        .unwrap_or_else(|| panic!("missing {name} track"));
                    let old = viewer.light_color.as_ref().unwrap().values;
                    click(
                        &mut viewer,
                        pos2(rail.left() + rail.width() * 0.7, rail.center().y),
                    );
                    assert_ne!(viewer.light_color.as_ref().unwrap().values, old, "{name}");
                }
            }
            click(&mut viewer, label(&out, "Light"));
            out = frame(&mut viewer, vec![]);
            let start = Instant::now();
            while viewer.light_color.as_ref().unwrap().levels.is_none() {
                frame(&mut viewer, vec![]);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            assert_eq!(viewer.light_color.as_ref().unwrap().thumbnails.len(), 5);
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
            assert_eq!(painted(&held), viewer.picture.as_ref().unwrap().1.id());
            label(&held, "Original");
            let released = frame(&mut viewer, vec![button(compare, false)]);
            assert_eq!(painted(&released), adjusted);
            assert!(!viewer.edit_history.can_undo());
            assert!(Arc::ptr_eq(&viewer.picture.as_ref().unwrap().0, &source));

            if !apply {
                menu(&mut viewer, &out, "Copy adjustments");
                assert_eq!(viewer.copied_adjustments, Some(preset));
            }
            let expected = preset.render(&source.pixels);
            if apply {
                click(&mut viewer, label(&out, "Apply"));
            } else {
                frame(
                    &mut viewer,
                    vec![Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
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
