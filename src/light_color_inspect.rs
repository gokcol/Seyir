//! Display-only exposure warnings and a one-source-pixel-per-display-pixel inspector.
use super::*;
use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};

pub(super) const SHADOW: Color32 = Color32::from_rgb(45, 126, 255);
pub(super) const LIGHT: Color32 = Color32::from_rgb(255, 68, 64);

pub(super) struct Warning {
    pub(super) mask: ColorImage,
    pub(super) percentages: [f32; 2],
}

pub(super) fn warnings(photo: &RgbaImage) -> Warning {
    let mut visible = 0usize;
    let mut counts = [0usize; 2];
    let pixels = photo
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            if a == 0 {
                return Color32::TRANSPARENT;
            }
            visible += 1;
            let ink = if r.max(g).max(b) == 0 {
                counts[0] += 1;
                SHADOW
            } else if r.min(g).min(b) == 255 {
                counts[1] += 1;
                LIGHT
            } else {
                return Color32::TRANSPARENT;
            };
            ink.gamma_multiply(0.81 * f32::from(a) / 255.)
        })
        .collect();
    Warning {
        mask: ColorImage::new([photo.width() as usize, photo.height() as usize], pixels),
        percentages: counts.map(|n| 100. * n as f32 / visible.max(1) as f32),
    }
}

// Both global maps depend only on the source photo. Reuse them when moving
// the inspector, and release them as soon as the inspector is dismissed.
#[derive(Default)]
pub(super) struct Maps {
    pub(super) glow: Option<image::GrayImage>,
    pub(super) haze: Option<tone::Haze>,
}

#[derive(Clone, Copy, PartialEq)]
struct Sample {
    values: Adjustments,
    rect: [u32; 4],
}

pub(super) struct Loupe {
    size: (u32, u32),
    center: Option<Pos2>,
    dragging: bool,
    requested: Option<Sample>,
    texture: Option<(Sample, TextureHandle)>,
    worker: Latest<Sample>,
    results: mpsc::Receiver<(Sample, ColorImage)>,
}

impl Loupe {
    pub(super) fn new(ctx: &egui::Context, photo: Arc<Decoded>) -> Self {
        let size = photo.pixels.dimensions();
        let (send, results) = mpsc::channel();
        let mut maps = Maps::default();
        let repaint = ctx.clone();
        let worker = Latest::start(move |sample: Sample| {
            let region = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            let tile = sample
                .values
                .render_patch(&photo.pixels, region, sample.rect, &mut maps);
            let image = ColorImage::from_rgba_unmultiplied(
                [tile.width() as usize, tile.height() as usize],
                tile.as_raw(),
            );
            if send.send((sample, image)).is_ok() {
                repaint.request_repaint();
            }
        });
        Self {
            size,
            center: None,
            dragging: false,
            requested: None,
            texture: None,
            worker,
            results,
        }
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        canvas: &super::super::Canvas,
        view: Rect,
        panel: Rect,
        values: Adjustments,
    ) {
        let ctx = ui.ctx();
        let side = view.size().min_elem().min(172.);
        if side < 50. {
            return;
        }
        // Moving the pointer back to a slider keeps the last inspected spot visible.
        let pos = ui.input(|i| {
            if !i.focused || !i.pointer.primary_down() {
                self.dragging = false;
            }
            (i.pointer.primary_pressed() || self.dragging)
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if let Some(pos) = pos
            && !egui::Popup::is_any_open(ctx)
            && !panel.contains(pos)
            && canvas.pixel_at(pos, self.size).is_some()
        {
            self.center = Some(pos);
            self.dragging = true;
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let origin = self
            .center
            .filter(|&p| canvas.pixel_at(p, self.size).is_some())
            .unwrap_or_else(|| {
                let center = view.center();
                let side = if panel.center().x >= center.x {
                    -1.
                } else {
                    1.
                };
                (0..8)
                    .map(|n| center + vec2(side * n as f32 * view.width() / 16., 0.))
                    .find(|&p| {
                        !panel.expand(96.).contains(p) && canvas.pixel_at(p, self.size).is_some()
                    })
                    .unwrap_or(center)
            });
        let Some((x, y)) = canvas.pixel_at(origin, self.size) else {
            return;
        };
        let ppp = ctx.pixels_per_point();
        let angle = canvas.angle.to_radians();
        let radius = ((side * ppp * 0.5) * (angle.cos().abs() + angle.sin().abs())).ceil() as u32;
        // Pad each request so small movements are instantaneous. When a new
        // tile is in flight, draw the last one at its true source location.
        let bounds = |r| {
            let (left, top) = (x.saturating_sub(r), y.saturating_sub(r));
            let w = (x + r + 1).min(self.size.0) - left;
            let h = (y + r + 1).min(self.size.1) - top;
            [left, top, w, h]
        };
        let [left, top, w, h] = bounds(radius);
        if self.requested.is_none_or(|last| {
            let [a, b, width, height] = last.rect;
            last.values != values
                || left < a
                || top < b
                || left + w > a + width
                || top + h > b + height
        }) {
            let sample = Sample {
                values,
                rect: bounds(radius + 48),
            };
            self.requested = Some(sample);
            self.worker.submit(sample);
        }
        for (done, image) in self.results.try_iter() {
            if done.values == values {
                if let Some((current, t)) = &mut self.texture {
                    *current = done;
                    t.set(image, TextureOptions::NEAREST);
                } else {
                    self.texture = Some((
                        done,
                        ctx.load_texture("Actual Pixels", image, TextureOptions::NEAREST),
                    ));
                }
            }
        }
        let glass = Rect::from_center_size(origin, Vec2::splat(side));
        let accent = ui.visuals().selection.stroke.color;
        let painter = ui.painter().with_clip_rect(view);
        painter.rect_filled(glass.expand(3.), 5, ui.visuals().window_fill());
        painter.rect_filled(glass, 0, crate::theme::canvas(ctx));
        if let Some((tile, texture)) = &self.texture {
            let [left, top, ..] = tile.rect;
            let size = texture.size_vec2() / ppp;
            let offset =
                size * 0.5 - vec2(x as f32 - left as f32 + 0.5, y as f32 - top as f32 + 0.5) / ppp;
            let center = origin + egui::emath::Rot2::from_angle(angle) * offset;
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(glass));
            ui.set_clip_rect(glass.intersect(view));
            egui::Image::new(texture)
                .rotate(angle, Vec2::splat(0.5))
                .paint_at(&ui, Rect::from_center_size(center, size));
        }
        painter.rect_stroke(glass.expand(3.), 5, (1.5, accent), egui::StrokeKind::Inside);
        let tag = Rect::from_min_size(glass.min + vec2(4., 4.), vec2(34., 19.));
        painter.rect_filled(tag, 5, Color32::from_black_alpha(184));
        painter.text(
            tag.center(),
            egui::Align2::CENTER_CENTER,
            "1:1",
            egui::FontId::proportional(12.),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Shape};
    use image::Rgba;

    #[test]
    fn warnings_only_tint_visible_clipped_tones() {
        let pixels = RgbaImage::from_fn(5, 1, |x, _| {
            Rgba(
                [
                    [0, 0, 0, 255],
                    [255, 255, 255, 255],
                    [0, 0, 0, 0],
                    [255, 0, 0, 255],
                    [128, 128, 128, 255],
                ][x as usize],
            )
        });
        let warning = warnings(&pixels);
        assert_eq!(warning.percentages, [25., 25.]);
        assert_eq!(warnings(&RgbaImage::new(4, 8)).percentages, [0., 0.]);
        let mask = warning.mask;
        assert!(mask.pixels[0].b() > mask.pixels[0].r());
        assert!(mask.pixels[1].r() > mask.pixels[1].b());
        assert!(mask.pixels[2..].iter().all(|p| *p == Color32::TRANSPARENT));
        let bright = Adjustments {
            brightness: 100,
            ..Default::default()
        }
        .render(&pixels);
        assert!(warnings(&bright).mask.pixels[4].a() > 0);
        assert_eq!(pixels[(4, 0)].0, [128, 128, 128, 255]);
    }

    #[test]
    fn actual_pixels_match_apply_at_center_and_edges_with_global_and_local_filters() {
        let source = RgbaImage::from_fn(604, 256, |x, y| {
            Rgba([
                (x % 255) as u8,
                (x * y % 255) as u8,
                y as u8,
                (x % 256) as u8,
            ])
        });
        let values = Adjustments {
            clarity: 88,
            sharpness: 83,
            denoise: 42,
            grain: 19,
            glow: 10,
            brightness: -4,
            vignette: 37,
            dehaze: 53,
            shadows: 47,
            ..Default::default()
        };
        let applied = values.render(&source);
        let mut maps = Maps::default();
        for [x, y, w, h] in [
            [0, 0, 80, 90],
            [315, 51, 203, 135],
            [525, 193, 79, 63],
            [1, 1, 4, 4],
        ] {
            let preview = values.render_patch(
                &source,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                [x, y, w, h],
                &mut maps,
            );
            assert_eq!(
                preview,
                image::imageops::crop_imm(&applied, x, y, w, h).to_image()
            );
        }
    }

    #[test]
    fn inspection_tools_move_update_and_dismiss_without_applying() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let pixels = RgbaImage::from_pixel(1480, 820, Rgba([85, 120, 160, 255]));
        let tex = super::super::super::load_texture(&ctx, "photo", &pixels);
        let photo = Arc::new(Decoded {
            pixels,
            format: "PNG".into(),
        });
        v.original = Some(photo.clone());
        v.picture = Some((photo.clone(), tex));
        v.start_light_color(&ctx);
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1040., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    v.show_light_color(ctx);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| v.image_stage(ui, false));
                },
            )
        };
        let label = |out: &egui::FullOutput, name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let click = |v: &mut Viewer, p| {
            frame(v, vec![Event::PointerMoved(p)]);
            frame(v, vec![button(p, true)]);
            frame(v, vec![button(p, false)]);
            frame(v, vec![])
        };
        frame(&mut v, vec![]);
        let out = frame(&mut v, vec![]);
        let lens = label(&out, "1:1");
        let warning = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Circle(c) if c.fill == SHADOW && (c.center.y - lens.y).abs() < 4. => {
                    Some(c.center)
                }
                _ => None,
            })
            .expect("clipping button");
        click(&mut v, warning);
        assert!(v.light_color.as_ref().unwrap().clipping);
        click(&mut v, lens);
        let p = pos2(320., 400.);
        let q = p + vec2(30., 15.);
        frame(&mut v, vec![Event::PointerMoved(p), button(p, true)]);
        frame(&mut v, vec![Event::PointerMoved(q)]);
        frame(&mut v, vec![button(q, false)]);
        let start = std::time::Instant::now();
        loop {
            let out = frame(&mut v, vec![]);
            let session = v.light_color.as_ref().unwrap();
            let loupe = session.loupe.as_ref().unwrap();
            assert_eq!(loupe.center, Some(q));
            if let Some((_, actual)) = &loupe.texture
                && session.clip_mask.is_some()
            {
                let bounds = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Mesh(m) if m.texture_id == actual.id() => Some(m.calc_bounds()),
                        _ => None,
                    })
                    .unwrap();
                assert!(
                    (bounds.size() * ctx.pixels_per_point() - actual.size_vec2()).length() < 0.1
                );
                break;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(8));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        click(&mut v, lens);
        click(&mut v, warning);
        let session = v.light_color.as_ref().unwrap();
        assert!(!session.clipping && !session.histogram_open && session.loupe.is_none());
        assert_eq!(session.values, Adjustments::default());
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &photo));
        v.light_color.as_mut().unwrap().recover(Adjustments {
            brightness: 20,
            highlights: -30,
            ..Default::default()
        });
        let brightness = label(&frame(&mut v, vec![]), "Brightness");
        click(&mut v, brightness);
        assert_eq!(v.light_color.as_ref().unwrap().values.brightness, 20);
        click(&mut v, brightness);
        let values = v.light_color.as_ref().unwrap().values;
        assert_eq!(values.brightness, 0);
        assert_eq!(values.highlights, -30);
    }
}
