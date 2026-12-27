//! Preview non-destructive adjustments and commit them to the working image on Apply.
use super::{Decoded, Loaded, Reply, Viewer, post, scaled};
use crate::work::Latest;
#[path = "light_color_palette.rs"]
mod palette;
pub(super) const PALETTE: &str = "seyir-light-color-palette";
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;
pub(super) use palette::preset_label;
use std::sync::{Arc, mpsc};

#[path = "photo_filters.rs"]
mod filters;
#[path = "light_color_guide.rs"]
mod guide;
#[path = "light_color_histogram.rs"]
mod histogram;
use histogram::Histogram;
#[path = "light_color_inspect.rs"]
mod inspect;
pub(super) use inspect::Tile;
#[path = "adjustment_presets.rs"]
mod presets;
#[path = "light_color_tone.rs"]
mod tone;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Adjustments {
    exposure: i32,
    whites: i32,
    blacks: i32,
    clarity: i32,
    vignette: i32,
    dehaze: i32,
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
    grain: i32,
    glow: i32,
    split_tone: i32,
}

// Both whole-image and selected-area adjustments taper to zero at black,
// middle grey and white.
pub(super) fn shadow_highlight_shift(tone: f32, shadows: i32, highlights: i32) -> f32 {
    let (strength, center) = if tone < 0.5 {
        (shadows, 0.25)
    } else {
        (highlights, 0.75)
    };
    let distance = 4. * (tone - center);
    strength as f32 * 0.30 * (1. - distance * distance)
}

pub(super) fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// Use luminance detail to avoid adding color fringes along edges.
pub(super) fn detail(source: &RgbaImage, x: u32, y: u32, center: f32) -> f32 {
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
    pub(super) fn local([exposure, brightness, contrast, warmth, saturation]: [i32; 5]) -> Self {
        Self {
            exposure,
            brightness,
            contrast,
            warmth,
            saturation,
            ..Default::default()
        }
    }

    pub(super) fn export_choices() -> Vec<(String, Self)> {
        let mut choices = vec![(crate::i18n::tr("Original").to_owned(), Self::default())];
        choices.extend(
            Self::filters()
                .into_iter()
                .chain(Self::presets())
                .map(|(label, a)| (preset_label(label).to_owned(), a)),
        );
        choices.extend(
            presets::Presets::load()
                .entries
                .into_iter()
                .map(|(name, a)| (format!("★ {name}"), a)),
        );
        choices
    }

    pub(super) fn presets() -> [(&'static str, Self); 10] {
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
            (
                "Portrait",
                Self {
                    contrast: -8,
                    warmth: 11,
                    shadows: 14,
                    clarity: -12,
                    highlights: -9,
                    ..base
                },
            ),
            (
                "Landscape",
                Self {
                    contrast: 12,
                    clarity: 20,
                    vibrance: 28,
                    dehaze: 10,
                    sharpness: 12,
                    ..base
                },
            ),
            (
                "Golden Hour",
                Self {
                    warmth: 42,
                    tint: 9,
                    brightness: 4,
                    highlights: -16,
                    vibrance: 12,
                    ..base
                },
            ),
            (
                "Vintage",
                Self {
                    warmth: 18,
                    contrast: -8,
                    saturation: -22,
                    blacks: 28,
                    vignette: 18,
                    ..base
                },
            ),
            (
                "Dramatic",
                Self {
                    contrast: 30,
                    shadows: -18,
                    highlights: -15,
                    clarity: 24,
                    vignette: 28,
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

    pub(super) fn render(self, source: &RgbaImage) -> RgbaImage {
        self.render_region(
            source,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        )
    }

    // A collage may render just one crop. Keep lens effects centred on the
    // original photograph, as they are in the interactive template previews.
    pub(super) fn render_region(self, source: &RgbaImage, region: egui::Rect) -> RgbaImage {
        self.render_patch(
            source,
            region,
            [0, 0, source.width(), source.height()],
            &mut Default::default(),
        )
    }

    // Render the loupe with the same pixel coordinates and neighbourhoods as Apply.
    fn render_patch(
        self,
        source: &RgbaImage,
        region: egui::Rect,
        [x0, y0, w, h]: [u32; 4],
        maps: &mut inspect::Maps,
    ) -> RgbaImage {
        let mut output = if source.dimensions() == (w, h) {
            source.clone()
        } else {
            image::imageops::crop_imm(source, x0, y0, w, h).to_image()
        };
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
            let value =
                (tone::exposed(i as f32, self.exposure) - 127.5) * contrast + 127.5 + brightness;
            [
                value + weight * (warmth + tint),
                value - weight * tint,
                value + weight * (tint - warmth),
            ]
        });
        let glow = (self.glow > 0).then(|| {
            maps.glow
                .get_or_insert_with(|| filters::highlight_mask(source))
        });
        let mut local = (self.clarity != 0).then(|| tone::LocalMean::new(source, x0, y0, w));
        let haze =
            (self.dehaze != 0).then(|| maps.haze.get_or_insert_with(|| tone::Haze::new(source)));
        for (dx, dy, pixel) in output.enumerate_pixels_mut() {
            let (x, y) = (x0 + dx, y0 + dy);
            if dx == 0
                && let Some(local) = &mut local
            {
                local.next_row(source, y as usize);
            }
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
            let rgb = if let Some(haze) = &haze {
                let gain = haze.transmission_gain(x, y, self.dehaze);
                rgb.map(|c| 245. + (c - 245.) * gain)
            } else {
                rgb
            };
            let luma = luminance(rgb);
            let tone = luma.clamp(0., 255.) / 255.;
            let mut shift = shadow_highlight_shift(tone, self.shadows, self.highlights);
            // End-point controls retain influence at pure black and white,
            // where Shadows and Highlights taper to zero.
            let endpoint = (2. * tone - 1.).abs().powi(3);
            shift += (if tone < 0.5 { self.blacks } else { self.whites }) as f32 * 0.55 * endpoint;
            if let Some(local) = &local {
                let original = luminance([r, g, b].map(f32::from));
                shift += local.contrast(x, original)
                    * (self.clarity as f32 * 0.009)
                    * (4. * tone * (1. - tone));
            }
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
            let falloff = if self.vignette != 0 {
                1. - self.vignette as f32 * 0.007 * tone::falloff(x, y, source.dimensions(), region)
            } else {
                1.
            };
            let [r, g, b] = rgb.map(|channel| {
                ((luma + shift + saturation * (channel - luma)) * falloff).round() as u8
            });
            pixel.0 = [r, g, b, a];
            if self.grain != 0 || self.split_tone != 0 || glow.is_some() {
                self.finish_look(pixel, x, y, tone, glow.as_deref());
            }
        }
        output
    }
}

#[derive(Default)]
struct PreviewRequest {
    values: Adjustments,
    render: bool,
    histogram: bool,
    clipping: bool,
}

enum Preview {
    Ready {
        thumb: RgbaImage,
        thumbnails: Vec<ColorImage>,
        levels: Adjustments,
        enhance: Adjustments,
    },
    SourceHistogram(Box<Histogram>),
    Clipping(Adjustments, inspect::Warning),
    Adjusted {
        values: Adjustments,
        image: Option<ColorImage>,
        histogram: Option<Box<Histogram>>,
    },
}

pub(super) struct Session {
    presets: presets::Presets,
    levels: Option<Adjustments>,
    enhance: Option<Adjustments>,
    recipe: Option<Adjustments>,
    filter: Option<Adjustments>,
    strength: i32,
    histogram_open: bool,
    clipping: bool,
    clip_mask: Option<(Adjustments, TextureHandle, [f32; 2])>,
    guide: guide::Guide,
    pub(super) magnifier: super::magnifier::Magnifier,
    source: Arc<Decoded>,
    source_histogram: Option<Box<Histogram>>,
    histogram: Option<Box<Histogram>>,
    split: Option<f32>,
    dragging_split: bool,
    panel: egui::Rect,
    fade_next: bool,
    fade: Option<(f64, Option<TextureHandle>)>,
    values: Adjustments,
    thumbnails: Vec<TextureHandle>,
    tab: palette::Tab,
    pub(super) comparing: bool,
    adjusted: Option<TextureHandle>,
    worker: Latest<PreviewRequest>,
    previews: mpsc::Receiver<Preview>,
    applying: bool,
}

impl Session {
    pub(super) fn applying(&self) -> bool {
        self.applying
    }

    fn new(ctx: &egui::Context, source: Arc<Decoded>, angle: f32) -> Self {
        let original = source.clone();
        let (send, previews) = mpsc::channel();
        let repaint = ctx.clone();
        let mut base = None;
        let mut rendered: Option<(Adjustments, RgbaImage)> = None;
        let mut source_histogram_sent = false;
        let mut maps = inspect::Maps::default();
        let worker = Latest::cancellable(move |request: PreviewRequest, cancelled| {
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
                    .chain(Adjustments::filter_choices())
                    .map(|(_, preset)| to_texture(&preset.render(&thumb)))
                    .collect();
                let levels = Adjustments::auto_levels(&source.pixels);
                publish(Preview::Ready {
                    thumb,
                    thumbnails,
                    levels,
                    enhance: levels.enhance(&p),
                });
                p
            });
            // Keep only the latest, display-sized result. Opening the histogram
            // can use it without applying the edits or uploading a texture again.
            let values = request.values;
            if request.histogram && !source_histogram_sent {
                publish(Preview::SourceHistogram(Box::new(Histogram::new(pixels))));
                source_histogram_sent = true;
            }
            if values == Adjustments::default() {
                rendered = None;
                if request.clipping && !cancelled() {
                    publish(Preview::Clipping(values, inspect::warnings(pixels)));
                }
                return;
            }
            // A request to open the graph may supersede a queued slider change.
            let cached = rendered.as_ref().is_some_and(|(v, _)| *v == values);
            if !cached {
                // The preview source is fixed. Reuse its haze and glow maps across
                // slider changes instead of rescanning it for every frame.
                drop(rendered.take());
                let [w, h] = [pixels.width(), pixels.height()];
                let bounds = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                rendered = Some((
                    values,
                    values.render_patch(pixels, bounds, [0, 0, w, h], &mut maps),
                ));
            }
            let (_, adjusted) = rendered.as_ref().unwrap();
            publish(Preview::Adjusted {
                values,
                image: (request.render || !cached).then(|| to_texture(adjusted)),
                histogram: request
                    .histogram
                    .then(|| Box::new(Histogram::new(adjusted))),
            });
            if request.clipping && !cancelled() {
                publish(Preview::Clipping(values, inspect::warnings(adjusted)));
            }
        });
        worker.submit(PreviewRequest::default());
        Self {
            values: Adjustments::default(),
            thumbnails: Vec::new(),
            tab: palette::Tab::Light,
            comparing: false,
            adjusted: None,
            levels: None,
            enhance: None,
            recipe: None,
            filter: None,
            strength: 100,
            histogram_open: false,
            clipping: false,
            clip_mask: None,
            guide: Default::default(),
            magnifier: Default::default(),
            source: original,
            source_histogram: None,
            histogram: None,
            split: None,
            dragging_split: false,
            panel: egui::Rect::NOTHING,
            fade_next: false,
            fade: None,
            presets: presets::Presets::load(),
            worker,
            previews,
            applying: false,
        }
    }

    pub(super) fn adjustments(&self) -> Adjustments {
        self.values
    }

    pub(super) fn recover(&mut self, values: Adjustments) {
        self.values = values;
        self.request_preview(true);
    }

    fn request_preview(&self, changed: bool) {
        self.worker.submit(PreviewRequest {
            values: self.values,
            render: changed || self.adjusted.is_none(),
            histogram: self.histogram_open,
            clipping: self.clipping,
        });
    }

    fn receive_preview(&mut self, ctx: &egui::Context) {
        for preview in self.previews.try_iter() {
            match preview {
                Preview::Ready {
                    thumb,
                    thumbnails,
                    levels,
                    enhance,
                } => {
                    self.guide.thumb = Some(thumb);
                    self.enhance = Some(enhance);
                    self.thumbnails = thumbnails
                        .into_iter()
                        .map(|image| {
                            ctx.load_texture("Light & Color preset", image, TextureOptions::LINEAR)
                        })
                        .collect();
                    self.levels = Some(levels);
                }
                Preview::SourceHistogram(histogram) => self.source_histogram = Some(histogram),
                Preview::Clipping(
                    values,
                    inspect::Warning {
                        mask: image,
                        percentages,
                    },
                ) => {
                    if self.clipping && self.values == values {
                        if let Some((last, texture, counts)) = &mut self.clip_mask {
                            *counts = percentages;
                            *last = values;
                            texture.set(image, TextureOptions::NEAREST);
                        } else {
                            self.clip_mask = Some((
                                values,
                                ctx.load_texture(
                                    "Exposure warning",
                                    image,
                                    TextureOptions::NEAREST,
                                ),
                                percentages,
                            ));
                        }
                    }
                }
                Preview::Adjusted {
                    values,
                    image,
                    histogram,
                } => {
                    // While dragging, display the latest completed frame. Ignore
                    // late results after a reset or a different preset selection.
                    if self.values == Adjustments::default()
                        || (values != self.values
                            && (self.fade_next || !ctx.input(|i| i.pointer.primary_down())))
                    {
                        continue;
                    }
                    if values == self.values || image.is_some() {
                        self.histogram = histogram;
                    }
                    let Some(image) = image else { continue };
                    if self.fade_next && ctx.style().animation_time > 0. {
                        self.fade = Some((ctx.input(|i| i.time), self.adjusted.take()));
                    }
                    self.fade_next = false;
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

    pub(super) fn paint_comparison(
        &mut self,
        ui: &mut egui::Ui,
        canvas: &super::Canvas,
        view: egui::Rect,
        source: egui::TextureId,
        size: [u32; 2],
    ) {
        use egui::{Rect, pos2, vec2};
        if self.comparing {
            self.dragging_split = false;
            super::view_tools::pill(
                ui,
                view.left_top() + vec2(66., 26.),
                crate::i18n::tr("Original"),
                1.,
            );
            return;
        }
        if let Some((start, old)) = &self.fade {
            let t = ((ui.input(|i| i.time) - start) / 0.14).clamp(0., 1.) as f32;
            if t >= 1. {
                self.fade = None;
            } else {
                let previous = old.as_ref().map_or(source, TextureHandle::id);
                ui.scope(|ui| {
                    ui.set_opacity(1. - t * t * (3. - 2. * t));
                    canvas.paint_region(ui, previous, size, view, view);
                });
                ui.ctx().request_repaint();
            }
        }
        if self.clipping
            && !self.applying
            && let Some((values, mask, _)) = &self.clip_mask
            && *values == self.values
        {
            canvas.paint_region(ui, mask.id(), size, view, view);
        }
        if !self.applying {
            self.magnifier
                .paint(ui, canvas, view, self.panel, &self.source, self.values);
        }
        let Some(fraction) = &mut self.split else {
            return;
        };
        let x = |f: f32| view.left() + view.width() * f;
        let hit = Rect::from_center_size(
            pos2(x(*fraction), view.center().y),
            vec2(28., view.height()),
        )
        .intersect(view);
        // The palette is modal. Admit just the divider gesture on the canvas,
        // excluding presses on the palette itself and its floating menus.
        let blocked = self.applying || egui::Popup::is_any_open(ui.ctx());
        let resize = ui.input(|input| {
            let p = &input.pointer;
            let Some(pos) = p.interact_pos().filter(|_| input.focused && !blocked) else {
                self.dragging_split = false;
                return false;
            };
            let over = hit.contains(pos) && !self.panel.contains(pos);
            if p.primary_pressed() {
                self.dragging_split = over;
            }
            if self.dragging_split {
                *fraction = ((pos.x - view.left()) / view.width()).clamp(0.02, 0.98);
                if p.button_double_clicked(egui::PointerButton::Primary) {
                    *fraction = 0.5;
                }
                self.dragging_split = p.primary_down();
            }
            over || self.dragging_split
        });
        if resize {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let edge = x(*fraction);
        let left = Rect::from_min_max(view.min, pos2(edge, view.bottom()));
        ui.painter()
            .rect_filled(left, 0, crate::theme::canvas(ui.ctx()));
        canvas.paint_region(ui, source, size, view, left);
        super::split_view::divider(ui, view, edge, false);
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
            let mut session = Session::new(ctx, source.clone(), self.canvas.angle);
            session.magnifier.options = self.tools.magnifier.options;
            self.tools.magnifier.close();
            self.light_color = Some(session);
            ctx.request_repaint();
            self.editing_image = true;
        }
    }

    pub(super) fn show_light_color(&mut self, ctx: &egui::Context) {
        let confirming = self.confirming_preview();
        let Some(session) = &mut self.light_color else {
            return;
        };
        let action = session.show(ctx, &mut self.copied_adjustments, confirming);
        if confirming || matches!(action, Some(DialogAction::Cancel)) {
            let changed = session.values != Adjustments::default();
            if !self.confirm_preview_exit(ctx, "Light & Color", changed, true) {
                return;
            }
        } else if !matches!(action, Some(DialogAction::Apply)) {
            return;
        }
        let (Some(session), Some((source, _))) = (&mut self.light_color, &self.picture) else {
            return;
        };
        session.applying = true;
        let values = session.values;
        use super::image_edit::Operation;
        let operation = match session
            .filter
            .map(|look| look.at_strength(session.strength))
        {
            Some(look) if look != Adjustments::default() => Operation::Filter { look, values },
            _ => Operation::Color(values),
        };
        self.edit_history.stage(0., operation);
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
                    "Exposure",
                    "Brightness",
                    "Highlights",
                    "Whites",
                    "Blacks",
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
                let session = viewer.light_color.as_mut().unwrap();
                assert!(!session.histogram_open);
                session.histogram_open = true;
                session.source_histogram = Some(Box::new(Histogram::new(
                    &viewer.original.as_ref().unwrap().pixels,
                )));
                session.values = Adjustments::presets()[0].1;
                session.recipe = Some(session.values);
                frame(&mut viewer, vec![]);
                let expanded = frame(&mut viewer, vec![]);
                for label in ["Strength", "RGB histogram", "Compare", "Reset", "Apply"] {
                    let (rect, clip) = expanded
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.job.text == label => {
                                Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                            }
                            Shape::Rect(r)
                                if label == "RGB histogram"
                                    && r.rect.width() > 260.
                                    && (r.rect.height() - 66.).abs() < 0.5 =>
                            {
                                Some((r.rect, s.clip_rect))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} in {layout:?} {mode:?}"));
                    assert!(
                        screen.contains_rect(rect) && clip.expand(1.).contains_rect(rect),
                        "{layout:?} {mode:?} {label} {rect:?} clipped by {clip:?}"
                    );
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
                // Resetting all adjustments leaves no changes to confirm.
                viewer.light_color.as_mut().unwrap().values = Adjustments::default();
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
        let track = |out: &egui::FullOutput, name: &str| {
            let pos = label(out, name);
            out.shapes
                .iter()
                .find_map(|s| {
                    let rect = match &s.shape {
                        Shape::Rect(r) if r.fill != ctx.style().visuals.window_fill => r.rect,
                        Shape::Mesh(m) if m.texture_id == TextureId::default() => m.calc_bounds(),
                        _ => return None,
                    };
                    (rect.width() > 150.
                        && rect.height() < 10.
                        && rect.center().y > pos.y
                        && rect.center().y < pos.y + 35.)
                        .then_some(rect)
                })
                .unwrap_or_else(|| panic!("missing {name} track"))
        };
        // Check the painted knob and the number next to its label, not just the recipe.
        let check_slider = |out: &egui::FullOutput, name: &str, value: i32| {
            let rail = track(out, name);
            let knob = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c)
                        if (c.center.y - rail.center().y).abs() < 0.5 && c.radius >= 5. =>
                    {
                        Some(c.center.x)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name} knob"));
            let min = match name {
                "Sharpness" | "Noise reduction" | "Film grain" => 0.,
                _ => -100.,
            };
            let x = egui::remap(value as f32, min..=100., rail.x_range());
            assert!(
                (knob - x).abs() < 1.,
                "{name} {value} expected {x}, got {knob}"
            );
            let row = label(out, name);
            let number = if value == 0 {
                "0".into()
            } else {
                format!("{value:+}")
            };
            let displayed = out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Text(t)
                    if t.galley.job.text == number
                        && t.pos.x > row.x
                        && (t.pos.y + t.galley.size().y * 0.5 - row.y).abs() < 3.)
            });
            assert!(displayed, "{name} should show {number}");
        };
        let marked_tabs = |out: &egui::FullOutput| {
            out.shapes.iter().filter(|s| {
                matches!(&s.shape, Shape::Circle(c) if c.radius == 2.4 && c.fill == ctx.style().visuals.selection.stroke.color)
            }).count()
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
            for (i, (name, expected)) in Adjustments::presets().into_iter().enumerate() {
                if i == 5 {
                    click(&mut viewer, label(&out, "›"));
                    out = frame(&mut viewer, vec![]);
                }
                click(&mut viewer, label(&out, name));
                assert_eq!(viewer.light_color.as_ref().unwrap().values, expected);
                out = frame(&mut viewer, vec![]);
                let focus = match name {
                    "Portrait" | "Vintage" | "Dramatic" => "Exposure",
                    _ => "Warmth",
                };
                label(&out, focus);
                if focus != "Warmth" {
                    click(&mut viewer, label(&out, "Color"));
                    out = frame(&mut viewer, vec![]);
                }
                check_slider(&out, "Warmth", expected.warmth);
                check_slider(&out, "Tint", expected.tint);
                check_slider(&out, "Saturation", expected.saturation);
                check_slider(&out, "Vibrance", expected.vibrance);
                let count = match name {
                    "Natural" | "Landscape" | "Portrait" | "Vintage" => 3,
                    "Warm" | "Cool" => 1,
                    _ => 2,
                };
                assert_eq!(marked_tabs(&out), count, "{name}");
                click(&mut viewer, label(&out, "Detail"));
                out = frame(&mut viewer, vec![]);
                check_slider(&out, "Sharpness", expected.sharpness);
                check_slider(&out, "Clarity", expected.clarity);
                check_slider(&out, "Dehaze", expected.dehaze);
                check_slider(&out, "Vignette", expected.vignette);
                check_slider(&out, "Noise reduction", expected.denoise);
                click(&mut viewer, label(&out, "Light"));
                out = frame(&mut viewer, vec![]);
                check_slider(&out, "Contrast", expected.contrast);
                check_slider(&out, "Brightness", expected.brightness);
                check_slider(&out, "Shadows", expected.shadows);
                check_slider(&out, "Highlights", expected.highlights);
                check_slider(&out, "Exposure", expected.exposure);
                check_slider(&out, "Whites", expected.whites);
                check_slider(&out, "Blacks", expected.blacks);
            }
            click(&mut viewer, label(&out, "‹"));
            out = frame(&mut viewer, vec![]);
            click(&mut viewer, label(&out, "Reset"));
            out = frame(&mut viewer, vec![]);
            assert_eq!(marked_tabs(&out), 0);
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
                    let rail = track(&out, name);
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
            assert_eq!(
                viewer.light_color.as_ref().unwrap().thumbnails.len(),
                Adjustments::presets().len() + Adjustments::filter_choices().count()
            );
            let levels = Adjustments::auto_levels(&source.pixels);
            let (button_name, preset) = if apply {
                ("Auto Enhance", levels.enhance(&source.pixels))
            } else {
                ("Auto Greyscale", levels.greyscale())
            };
            if apply {
                click(&mut viewer, label(&out, "Color"));
            }
            click(&mut viewer, label(&out, button_name));
            assert_eq!(viewer.light_color.as_ref().unwrap().values, preset);
            out = frame(&mut viewer, vec![]);
            if !apply {
                check_slider(&out, "Saturation", -100);
                click(&mut viewer, label(&out, "Light"));
                out = frame(&mut viewer, vec![]);
            }
            check_slider(&out, "Brightness", preset.brightness);
            check_slider(&out, "Contrast", preset.contrast);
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
                assert!(viewer.confirming_preview());
                let prompt = frame(&mut viewer, vec![]);
                click(&mut viewer, label(&prompt, "Discard"));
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
