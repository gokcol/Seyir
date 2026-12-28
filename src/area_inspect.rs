//! The magnifier samples actual composition pixels, never the low-resolution
//! area preview, selection tint, clipping overlay or crop guides.
use super::*;
use crate::{
    decode::Decoded,
    viewer::{
        light_color::Adjustments,
        magnifier::{Magnifier, Surface},
    },
    work::Latest,
};
use std::sync::{Arc, Weak, mpsc};

#[derive(Default)]
pub(super) struct Inspector {
    composition: Option<Composition>,
}

// A change in the photo or rotation replaces the worker. Within a photo, only
// the most recent stack can publish a result. Moving or resizing the lens and
// panning the photo do not trigger another composition.
pub(super) struct Composition {
    source: Weak<Decoded>,
    angle: f32,
    requested: Option<Arc<[Area]>>,
    ready: Option<Ready>,
    worker: Latest<Arc<[Area]>>,
    replies: mpsc::Receiver<Rendered>,
}

struct Ready {
    image: Arc<Decoded>,
    preview: Option<egui::TextureHandle>,
}

type Rendered = (Arc<[Area]>, Result<Ready, String>);

impl Composition {
    fn new(ctx: &egui::Context, source: &Arc<Decoded>, angle: f32, picker: bool) -> Self {
        let original = source.clone();
        let ctx = ctx.clone();
        let (send, replies) = mpsc::sync_channel(1);
        let worker = Latest::cancellable(move |areas: Arc<[Area]>, cancelled| {
            let result = canvas::oriented_pixels(&original.pixels, angle).map(|mut pixels| {
                CropSelection::render_until(&areas, &mut pixels, true, &cancelled);
                let preview = (picker && !cancelled()).then(|| {
                    let edge = pixels.width().max(pixels.height()).min(1280);
                    let proxy = crate::viewer::scaled(&pixels, edge);
                    let data = egui::ColorImage::from_rgba_unmultiplied(
                        [proxy.width() as usize, proxy.height() as usize],
                        proxy.as_raw(),
                    );
                    ctx.load_texture("Replace Color input", data, egui::TextureOptions::LINEAR)
                });
                Ready {
                    image: Arc::new(Decoded {
                        pixels,
                        format: original.format.clone(),
                    }),
                    preview,
                }
            });
            if !cancelled() && send.send((areas, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        Self {
            source: Arc::downgrade(source),
            angle,
            requested: None,
            ready: None,
            worker,
            replies,
        }
    }

    fn update(&mut self, areas: &[Area]) -> Result<Option<&Ready>, String> {
        if self
            .requested
            .as_ref()
            .is_none_or(|last| !Area::same_visible(last, areas))
        {
            let snapshot: Arc<[Area]> = Arc::from(areas);
            self.ready = None;
            self.worker.submit(snapshot.clone());
            self.requested = Some(snapshot);
        }
        for (done, result) in self.replies.try_iter() {
            if self
                .requested
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(&done, current))
            {
                self.ready = Some(result?);
            }
        }
        Ok(self.ready.as_ref())
    }

    pub(super) fn sampled_image(&self) -> Option<&image::RgbaImage> {
        self.ready.as_ref().map(|r| &r.image.pixels)
    }
}

impl CropSelection {
    pub(super) fn paint_picker_input(&mut self, ui: &egui::Ui, image: Rect) {
        let Some(source) = self.color.source.as_ref() else {
            return;
        };
        let (mut before, _) = Self::input_before(&self.areas, self.active);
        let current = &self.areas[self.active];
        if let Some(effect) = current.effect.before_picker() {
            let mut layer = current.layer.clone();
            Arc::make_mut(&mut layer).opacity = 100;
            before.push(Area {
                layer,
                effect,
                ..current.clone()
            });
        }
        if !before.iter().any(|a| a.shown() && a.effect.active()) {
            self.color.picker = None;
            return;
        }
        let angle = self.angle();
        let picker = self
            .color
            .picker
            .get_or_insert_with(|| Composition::new(ui.ctx(), source, angle, true));
        match picker.update(&before) {
            Ok(Some(ready)) => {
                if let Some(preview) = &ready.preview {
                    ui.painter().rect_filled(image, 0., theme::canvas(ui.ctx()));
                    egui::Image::new(preview).paint_at(ui, image);
                }
            }
            Ok(None) => ui.ctx().set_cursor_icon(egui::CursorIcon::Wait),
            Err(error) => {
                self.sample = None;
                self.areas[self.active].effect.stop_picking();
                self.notify(ui.ctx(), error);
            }
        }
    }
}

// For an ordinary full-image look the tile renderer can operate directly on
// the original. A selection, opacity, rotation or preceding effect needs the
// actual composited source instead.
fn direct(areas: &[Area], angle: f32) -> Option<Adjustments> {
    if angle != 0. {
        return None;
    }
    let mut visible = areas.iter().filter(|a| a.shown() && a.effect.active());
    let Some(first) = visible.next() else {
        return Some(Adjustments::default());
    };
    if first.layer.opacity != 100
        || visible.next().is_some()
        || first.rect != Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
    {
        return None;
    }
    first.effect.plain_color()
}

impl Inspector {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        lens: &mut Magnifier,
        stage: Rect,
        image: Rect,
        panel: Rect,
        source: &Arc<Decoded>,
        angle: f32,
        areas: &[Area],
    ) -> Option<String> {
        if !lens.active() {
            self.composition = None;
            return None;
        }
        let (photo, values) = if let Some(values) = direct(areas, angle) {
            self.composition = None;
            (Some(source), values)
        } else {
            if self
                .composition
                .as_ref()
                .is_some_and(|c| c.source.as_ptr() != Arc::as_ptr(source) || c.angle != angle)
            {
                self.composition = None;
            }
            let cache = self
                .composition
                .get_or_insert_with(|| Composition::new(ui.ctx(), source, angle, false));
            match cache.update(areas) {
                Ok(ready) => (ready.map(|r| &r.image), Adjustments::default()),
                Err(reason) => {
                    lens.close();
                    self.composition = None;
                    return Some(reason);
                }
            }
        };
        lens.paint_on(ui, Surface::Workspace(image), stage, panel, photo, values);
        if !lens.active() {
            self.composition = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::{Mode, Shape};
    use image::{Rgba, RgbaImage};
    use std::time::{Duration, Instant};

    fn source() -> Arc<Decoded> {
        Arc::new(Decoded {
            format: "PNG".into(),
            pixels: RgbaImage::from_fn(120, 80, |x, y| Rgba([x as u8, y as u8, 122, 200])),
        })
    }

    fn color() -> Adjustments {
        serde_json::from_str(r#"{"brightness":30,"saturation":-10,"vignette":-30}"#).unwrap()
    }

    #[test]
    fn tile_fast_path_excludes_local_masks_rotations_and_visible_overlays() {
        let ctx = egui::Context::default();
        let photo = source();
        let mut crop = CropSelection::new(0.);
        crop.set_effect(RegionEffect::new(&ctx, &photo.pixels, 0., Mode::Color).unwrap());
        assert_eq!(direct(&crop.areas, 0.), Some(Adjustments::default()));
        crop.areas[0].effect.set_color(&ctx, color());
        assert_eq!(direct(&crop.areas, 0.), None);
        crop.areas[0].rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        assert_eq!(direct(&crop.areas, 0.), Some(color()));
        assert_eq!(direct(&crop.areas, 90.), None);
        crop.areas[0].effect.shape = Shape::Ellipse;
        assert_eq!(direct(&crop.areas, 0.), None);
        crop.areas[0].effect.shape = Shape::Rectangle;
        crop.add_area(false);
        crop.areas[1].effect.quick_tool(&ctx, Mode::Fill);
        assert_eq!(direct(&crop.areas, 0.), None);
        crop.areas[1].visible = false;
        assert_eq!(direct(&crop.areas, 0.), Some(color()));
    }

    #[test]
    fn inspection_matches_latest_rotated_composition_and_reuses_it_until_edited() {
        let ctx = egui::Context::default();
        let photo = source();
        let mut crop = CropSelection::new(90.);
        crop.set_effect(RegionEffect::new(&ctx, &photo.pixels, 90., Mode::Color).unwrap());
        crop.areas[0].effect.set_color(&ctx, color());
        crop.areas[0].rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        crop.add_area(false);
        crop.areas[1].effect.quick_tool(&ctx, Mode::Mono);
        crop.areas[1].effect.shape = Shape::Ellipse;
        let mut cache = Composition::new(&ctx, &photo, 90., false);
        let until = Instant::now() + Duration::from_secs(3);
        let wait = |cache: &mut Composition, crop: &CropSelection| loop {
            if let Some(ready) = cache.update(&crop.areas).unwrap() {
                break ready.image.clone();
            }
            assert!(Instant::now() < until);
            std::thread::yield_now();
        };
        let original = wait(&mut cache, &crop);
        assert_eq!(
            original.pixels,
            crop.apply_areas(canvas::oriented_pixels(&photo.pixels, 90.).unwrap())
        );
        assert!(Arc::ptr_eq(&original, &wait(&mut cache, &crop)));
        for n in 1..12 {
            crop.areas[1].rect = Rect::from_min_size(pos2(n as f32 / 20., 0.), vec2(0.25, 0.4));
            if let Some(result) = cache.update(&crop.areas).unwrap() {
                assert!(!Arc::ptr_eq(&original, &result.image));
            }
        }
        let latest = wait(&mut cache, &crop);
        assert_ne!(original.pixels, latest.pixels);
        assert_eq!(
            latest.pixels,
            crop.apply_areas(canvas::oriented_pixels(&photo.pixels, 90.).unwrap())
        );
    }

    #[test]
    fn dragging_and_zooming_use_the_editor_photo_while_closing_drops_the_cache() {
        let ctx = egui::Context::default();
        let photo = source();
        let mut crop = CropSelection::new(0.);
        crop.set_effect(RegionEffect::new(&ctx, &photo.pixels, 0., Mode::Mono).unwrap());
        let mut lens = Magnifier::default();
        lens.toggle();
        let mut inspector = Inspector::default();
        let at = pos2(260., 200.);
        let mut frame = |lens: &mut Magnifier, events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 580.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let stage = ui.max_rect();
                        let image = Rect::from_min_size(pos2(-220., -120.), vec2(960., 640.));
                        assert!(
                            inspector
                                .paint(
                                    ui,
                                    lens,
                                    stage,
                                    image,
                                    Rect::NOTHING,
                                    &photo,
                                    0.,
                                    &crop.areas
                                )
                                .is_none()
                        );
                    });
                },
            );
            inspector.composition.is_some()
        };
        lens.place_at(at);
        assert!(frame(&mut lens, vec![egui::Event::PointerMoved(at)]));
        assert!(frame(&mut lens, vec![egui::Event::Zoom(10.)]));
        assert_eq!(lens.options.percent, 800);
        let click = |pressed| egui::Event::PointerButton {
            pos: pos2(150., 400.),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut lens, vec![click(true)]);
        frame(&mut lens, vec![click(false)]);
        assert_eq!(lens.center, Some(pos2(150., 400.)));
        lens.close();
        assert!(!frame(&mut lens, vec![]));
    }
}
