//! Display-only exposure warnings and full-resolution inspection tiles.
use super::*;
use egui::{Color32, Pos2, Rect, pos2, vec2};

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

// Maps belong to one immutable source (a preview or inspection session)
// or one adjustment pass. A different selection gets its own maps.
#[derive(Default)]
pub(in crate::viewer) struct Maps {
    pub(super) glow: Option<image::GrayImage>,
    pub(super) haze: Option<tone::Haze>,
    equalized: Option<[f32; 256]>,
}

impl Maps {
    pub(in crate::viewer) fn equalized(&mut self, source: &RgbaImage) -> &[f32; 256] {
        self.equalized.get_or_insert_with(|| {
            tone::equalized(source, [0, 0, source.width(), source.height()], |_, _| 255)
        })
    }
}

impl Adjustments {
    pub(in crate::viewer) fn selection_maps(
        &self,
        source: &RgbaImage,
        bounds: [u32; 4],
        coverage: impl Fn(u32, u32) -> u8,
    ) -> Maps {
        Maps {
            equalized: (self.equalize > 0).then(|| tone::equalized(source, bounds, coverage)),
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Sample {
    values: Adjustments,
    rect: [u32; 4],
}

pub(in crate::viewer) struct Tile {
    source: std::sync::Weak<Decoded>,
    requested: Option<Sample>,
    texture: Option<(Sample, TextureHandle)>,
    worker: Latest<Sample>,
    results: mpsc::Receiver<(Sample, ColorImage)>,
}

impl Tile {
    pub(in crate::viewer) fn matches(&self, photo: &Arc<Decoded>) -> bool {
        self.source.as_ptr() == Arc::as_ptr(photo)
    }

    pub(in crate::viewer) fn new(ctx: &egui::Context, photo: &Arc<Decoded>) -> Self {
        let source = Arc::downgrade(photo);
        let photo = photo.clone();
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
            source,
            requested: None,
            texture: None,
            worker,
            results,
        }
    }

    pub(in crate::viewer) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        glass: Rect,
        (x, y): (u32, u32),
        angle: f32,
        values: Adjustments,
        options: crate::viewer::magnifier::Options,
    ) {
        let Some(photo) = self.source.upgrade() else {
            return;
        };
        let size = photo.pixels.dimensions();
        let ctx = ui.ctx();
        let angle = angle.to_radians();
        // Percentages refer to physical display pixels even on Retina. Crop
        // the source before applying edits so 800% never scales a whole photo.
        let ppp = ctx.pixels_per_point();
        let scale = options.percent as f32 / 100. / ppp;
        let radius =
            (glass.width() * 0.5 / scale * (angle.cos().abs() + angle.sin().abs())).ceil() as u32;
        // Pad each request so small movements are instantaneous. When a new
        // tile is in flight, draw the last one at its true source location.
        let bounds = |r| {
            let (left, top) = (x.saturating_sub(r), y.saturating_sub(r));
            let w = (x + r + 1).min(size.0) - left;
            let h = (y + r + 1).min(size.1) - top;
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
        let accent = ui.visuals().selection.stroke.color;
        let painter = ui.painter();
        painter.rect_filled(
            glass.expand(4.).translate(vec2(0., 1.)),
            6,
            Color32::from_black_alpha(68),
        );
        painter.rect_filled(glass.expand(3.), 5, ui.visuals().window_fill());
        painter.rect_filled(glass, 0, crate::theme::canvas(ctx));
        if let Some((tile, texture)) = &self.texture {
            let [left, top, w, h] = tile.rect;
            let dimensions = texture.size_vec2() * scale;
            let offset = dimensions * 0.5
                - vec2(x as f32 - left as f32 + 0.5, y as f32 - top as f32 + 0.5) * scale;
            let rotation = egui::emath::Rot2::from_angle(angle);
            let center = glass.center() + rotation * offset;
            // Avoid independent rounding of the textured rectangle before
            // rotation. The grid and texture share one subpixel transform.
            let detail = painter.with_clip_rect(glass);
            let mut mesh = egui::Mesh::with_texture(texture.id());
            mesh.add_rect_with_uv(
                Rect::from_center_size(center, dimensions),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            mesh.rotate(rotation, center);
            detail.add(egui::Shape::mesh(mesh));
            if options.percent == 800 && options.grid {
                // Grid edges follow the very same transform as the photo, even
                // after fine-angle rotation or near the edge of a source tile.
                let point = |x: u32, y: u32| {
                    center + rotation * (vec2(x as f32, y as f32) * scale - dimensions * 0.5)
                };
                let line = |a, b| {
                    for (width, color) in [
                        (1.6, Color32::from_black_alpha(90)),
                        (0.8, Color32::from_white_alpha(110)),
                    ] {
                        detail.line_segment([a, b], (width / ppp, color));
                    }
                };
                // Reusing a tile from 100% should only draw the visible lines.
                let visible = |at: u32, first, count| {
                    at.saturating_sub(radius).saturating_sub(first)
                        ..=(at + radius + 1).saturating_sub(first).min(count)
                };
                for col in visible(x, left, w) {
                    line(point(col, 0), point(col, h));
                }
                for row in visible(y, top, h) {
                    line(point(0, row), point(w, row));
                }
            }
        }
        painter.rect_stroke(glass.expand(3.), 5, (1.5, accent), egui::StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Shape, Vec2};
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
            equalize: 64,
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
                    // 1040-point canvas plus the adjustment dock.
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    v.show_crop(ctx);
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
        assert!(v.color_session().unwrap().clipping);
        click(&mut v, lens);
        let p = pos2(320., 400.);
        let q = p + vec2(30., 15.);
        frame(&mut v, vec![Event::PointerMoved(p), button(p, true)]);
        frame(&mut v, vec![Event::PointerMoved(q)]);
        frame(&mut v, vec![button(q, false)]);
        let start = std::time::Instant::now();
        loop {
            let out = frame(&mut v, vec![]);
            let session = v.color_session().unwrap();
            let loupe = &session.magnifier;
            assert_eq!(loupe.center, Some(q));
            if let Some((_, actual)) = &loupe.tile.as_ref().unwrap().texture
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
        let session = v.color_session().unwrap();
        assert!(!session.clipping && !session.histogram_open && !session.magnifier.active());
        assert_eq!(session.values, Adjustments::default());
        assert!(Arc::ptr_eq(&v.picture.as_ref().unwrap().0, &photo));
        v.crop.as_mut().unwrap().selection.recover_color(
            &ctx,
            Adjustments {
                brightness: 20,
                highlights: -30,
                ..Default::default()
            },
        );
        let brightness = label(&frame(&mut v, vec![]), "Brightness");
        click(&mut v, brightness);
        assert_eq!(v.color_session().unwrap().values.brightness, 20);
        click(&mut v, brightness);
        let values = v.color_session().unwrap().values;
        assert_eq!(values.brightness, 0);
        assert_eq!(values.highlights, -30);
    }

    // Deliberately close to the top edge so that the sampled patch isn't
    // symmetrical. Rotation must keep this pixel under the lens center.
    const TARGET: (u32, u32) = (1597, 19);

    fn tile_frame(
        ctx: &egui::Context,
        tile: &mut Tile,
        values: Adjustments,
        percent: u16,
        angle: f32,
        grid: bool,
    ) -> egui::FullOutput {
        let options = crate::viewer::magnifier::Options {
            percent,
            size: 200,
            grid,
        };
        let glass = Rect::from_center_size(pos2(260., 230.), Vec2::splat(200.));
        let start = std::time::Instant::now();
        loop {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(2.);
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    tile.paint(ui, glass, TARGET, angle, values, options);
                });
            });
            if let Some((sample, _)) = &tile.texture
                && Some(*sample) == tile.requested
            {
                return out;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(8));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn retina_magnification_and_grid_follow_the_rotated_source_pixel() {
        let ctx = egui::Context::default();
        let photo = Arc::new(Decoded {
            pixels: RgbaImage::new(2048, 540),
            format: "PNG".into(),
        });
        let mut tile = Tile::new(&ctx, &photo);
        for (percent, angle, grid) in [
            (800, 23.5, false),
            (800, 23.5, true),
            (375, 0., true),
            (100, 90., true),
            (800, -17.5, true),
        ] {
            let out = tile_frame(
                &ctx,
                &mut tile,
                Adjustments::default(),
                percent,
                angle,
                grid,
            );
            let (sample, texture) = tile.texture.as_ref().unwrap();
            let [left, top, w, h] = sample.rect;
            let (mesh, clip) = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.texture_id == texture.id() => Some((m, s.clip_rect)),
                    _ => None,
                })
                .unwrap();
            let corner = mesh.vertices[0].pos;
            let dx = (mesh.vertices[1].pos - corner) / w as f32;
            let dy = (mesh.vertices[2].pos - corner) / h as f32;
            assert_eq!(out.pixels_per_point, 2.);
            let rotation = egui::emath::Rot2::from_angle(angle.to_radians());
            let factor = percent as f32 / 100.;
            assert!((dx * out.pixels_per_point - rotation * vec2(factor, 0.)).length() < 0.001);
            assert!((dy * out.pixels_per_point - rotation * vec2(0., factor)).length() < 0.001);
            let cell = corner + dx * (TARGET.0 - left) as f32 + dy * (TARGET.1 - top) as f32;
            let drift = (cell + 0.5 * (dx + dy)).distance(clip.center()) * out.pixels_per_point;
            assert!(drift < 0.02, "{drift} px drift at {percent}% and {angle}°");

            let lines: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::LineSegment { points, .. } if s.clip_rect == clip => Some(*points),
                    _ => None,
                })
                .collect();
            if grid && percent == 800 {
                // Zooming back in can reuse the large 1:1 tile. Only draw
                // lines around the visible patch, without uploading it again.
                assert!(
                    !out.textures_delta
                        .set
                        .iter()
                        .any(|(id, _)| *id == texture.id())
                );
                assert!(lines.len() < 300);
                // All four boundaries should coincide with the edges of the
                // actual textured cell, even after a non-right-angle rotation.
                for (origin, axis) in [(cell, dx), (cell + dy, dx), (cell, dy), (cell + dx, dy)] {
                    assert!(lines.iter().any(|&[a, b]| {
                        Rect::from_two_pos(a, b).expand(0.01).contains(origin)
                            && (a - origin).dot(axis.rot90()).abs() < 0.01
                            && (b - origin).dot(axis.rot90()).abs() < 0.01
                    }));
                }
            } else {
                assert!(lines.is_empty());
            }
        }
    }

    #[test]
    fn magnifier_uploads_original_pixel_detail_and_live_edits_without_changing_source() {
        let ctx = egui::Context::default();
        let pixels = RgbaImage::from_fn(2048, 128, |x, y| {
            Rgba([if x % 2 == 0 { 60 } else { 170 }, y as u8, 90, 255])
        });
        let photo = Arc::new(Decoded {
            pixels: pixels.clone(),
            format: "PNG".into(),
        });
        let mut tile = Tile::new(&ctx, &photo);
        for brightness in [0, 30, -40] {
            let values = Adjustments {
                brightness,
                ..Default::default()
            };
            let out = tile_frame(&ctx, &mut tile, values, 800, 0., false);
            let (sample, texture) = tile.texture.as_ref().unwrap();
            let [left, top, w, h] = sample.rect;
            assert!(w < 200 && h < 200);
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == texture.id())
                .unwrap();
            assert_eq!(delta.options, TextureOptions::NEAREST);
            let egui::ImageData::Color(actual) = &delta.image;
            let edited = values.render(&pixels);
            let patch = image::imageops::crop_imm(&edited, left, top, w, h).to_image();
            let expected =
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], patch.as_raw());
            assert!(actual.as_ref() == &expected, "brightness {brightness}");
        }
        assert_eq!(photo.pixels, pixels);
    }
}
