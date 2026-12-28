//! Full Image and Selected Area are targets in the same ordered composition.
//! Only the settings live in history. Inspection tools and previews are transient.
use super::*;
use crate::{
    decode::Decoded,
    viewer::{
        light_color::{Adjustments, Analysis, Guides, PreviewMaps, Readout, Session},
        magnifier::Options,
        region_effect::Mode,
    },
    work::Latest,
};
use image::RgbaImage;
use std::sync::{Arc, mpsc};

#[derive(Default)]
pub(super) struct Workspace {
    pub(super) last_local: Option<usize>,
    pub(super) palette: Option<Session>,
    pub(super) clipboard: Option<Adjustments>,
    inspector: area_inspect::Inspector,
    options: Options,
    pub(super) source: Option<Arc<Decoded>>,
    pub(super) picker: Option<area_inspect::Composition>,
    pub(super) preview: Option<Preview>,
    pub(super) cancel: bool,
    confirming: bool,
}

impl Area {
    fn make_full(&mut self) {
        self.rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        self.full = true;
        self.layer = Layer::base();
        self.locked = true;
    }
}

impl CropSelection {
    pub(crate) fn start_full(&mut self, color: bool) {
        self.areas[0].make_full();
        self.toolbar.open_adjust(color);
        if color {
            self.color.palette = Some(Session::new());
        }
    }

    pub(crate) fn resume_full_color(&mut self, ctx: &egui::Context) {
        self.change_scope(ctx, true);
        self.areas[0].effect.select_color(ctx);
        self.toolbar.open_adjust(true);
    }

    pub(crate) fn full_image(&self) -> bool {
        self.areas.get(self.active).is_some_and(|a| a.full)
    }

    // The fixed base is separate from the numbered selections.
    pub(super) fn area_number(&self, index: usize) -> usize {
        index + usize::from(!self.areas[0].full)
    }

    pub(super) fn area_label(&self, index: usize, effect: &str) -> String {
        let area = &self.areas[index];
        if area.full {
            return tr("Full Image").to_owned();
        }
        let number = self.area_number(index);
        let name = if area.name.trim().is_empty() {
            effect
        } else {
            &area.name
        };
        format!("{number}  {name}")
    }

    pub(super) fn change_scope(&mut self, ctx: &egui::Context, full: bool) {
        if self.full_image() == full {
            return;
        }
        // Restoring a hidden global adjustment changes the picture and must
        // remain undoable. Other target changes only create neutral settings.
        if full && self.areas[0].full && !self.areas[0].visible {
            self.select_target(full);
        } else {
            self.navigate_scope(|editor| editor.select_target(full));
        }
        ctx.request_repaint();
    }

    fn select_target(&mut self, full: bool) {
        if full {
            if !self.areas[0].full {
                let mut base = self.areas[self.active].clone();
                base.effect = base.effect.fresh();
                base.visible = true;
                base.look = None;
                base.name.clear();
                base.make_full();
                self.areas.insert(0, base);
                self.active += 1;
            }
            self.color.last_local = Some(self.active);
            self.activate(0);
        } else {
            let allowed = |a: &Area| {
                !a.full
                    && a.shown()
                    && !a.effect.unrestricted_healing()
                    && !a.effect.mode().insert()
            };
            if let Some(i) = self
                .color
                .last_local
                .filter(|i| self.areas.get(*i).is_some_and(allowed))
                .or_else(|| self.areas.iter().rposition(allowed))
            {
                self.activate(i);
            } else {
                self.add_area(false);
            }
        }
        self.areas[self.active].visible = true;
        self.toolbar.open_adjust(false);
    }

    pub(crate) fn connect_color(
        &mut self,
        source: &Arc<Decoded>,
        options: Options,
        clipboard: Option<Adjustments>,
        confirming: bool,
    ) {
        self.color.confirming = confirming;
        self.color.source = Some(source.clone());
        self.color.options = options;
        self.color.clipboard = clipboard;
        if let Some(p) = self.color.palette.as_mut() {
            p.magnifier.options = options;
        }
    }

    pub(crate) fn color_state(&self) -> (Options, Option<Adjustments>) {
        (
            self.color
                .palette
                .as_ref()
                .map_or(self.color.options, |p| p.magnifier.options),
            self.color.clipboard,
        )
    }

    pub(crate) fn recover_color(&mut self, ctx: &egui::Context, values: Adjustments) {
        self.areas[self.active].effect.set_color(ctx, values);
        if let Some(p) = self.color.palette.as_mut() {
            p.sync(values, None);
        }
    }

    pub(crate) fn global_color(&self) -> Option<(Adjustments, Option<Adjustments>)> {
        let a = self.areas.first().filter(|a| a.full && a.shown())?;
        let values = a.effect.plain_color()?;
        Some((
            values,
            a.look
                .filter(|l| l.matches(values))
                .and_then(|l| l.filter()),
        ))
    }

    pub(crate) fn carry_preview(&mut self, previous: &Self) {
        self.inventory_open = previous.inventory_open;
        self.toolbar.carry_preview(&previous.toolbar);
    }

    pub(crate) fn release_preview(&mut self) {
        self.color = Workspace::default();
        self.toolbar = Default::default();
    }

    #[cfg(test)]
    pub(crate) fn color_texture(&self) -> Option<egui::TextureId> {
        self.toolbar.composed_texture()
    }

    #[cfg(test)]
    pub(crate) fn color_session(&self) -> Option<&Session> {
        self.color.palette.as_ref()
    }

    pub(super) fn palette_open(&self) -> bool {
        self.toolbar.settings_open()
            && self.trim_editor.is_none()
            && self.drawing.is_none()
            && self.ink.is_none()
            && self
                .areas
                .get(self.active)
                .is_some_and(|a| a.shown() && a.effect.mode() == Mode::Color)
    }

    pub(super) fn color_input(&mut self, ui: &egui::Ui, stage: Rect) -> bool {
        self.color.cancel = false;
        if !self.palette_open() {
            if let Some(p) = &mut self.color.palette {
                p.dismiss_guides();
            }
            self.color.inspector = Default::default();
            return false;
        }
        if self.color.confirming || !ui.is_enabled() || self.compare || self.clean {
            return false;
        }
        let p = self.color.palette.get_or_insert_with(Session::new);
        p.magnifier.options = self.color.options;
        self.color.cancel = p.shortcuts(ui.ctx());
        p.magnifier.active() || p.divider_input(ui, stage)
    }

    pub(super) fn color_comparing(&self) -> bool {
        self.palette_open() && self.color.palette.as_ref().is_some_and(|p| p.comparing)
    }

    pub(super) fn paint_color_guides(
        &mut self,
        ui: &mut egui::Ui,
        stage: Rect,
        image: Rect,
        texture: egui::TextureId,
        source_size: Vec2,
    ) -> bool {
        if !self.palette_open() {
            return false;
        }
        let angle = self.angle();
        let Some(p) = &mut self.color.palette else {
            return false;
        };
        p.paint_guides(ui, image);
        if let Some(edge) = p.split_edge(stage) {
            let left = Rect::from_min_max(stage.min, pos2(edge, stage.bottom()));
            ui.painter().rect_filled(left, 0, theme::canvas(ui.ctx()));
            ui.scope(|ui| {
                ui.set_clip_rect(left.intersect(ui.clip_rect()));
                egui::Image::new((texture, source_size))
                    .rotate(angle.to_radians(), vec2(0.5, 0.5))
                    .paint_at(ui, Rect::from_center_size(image.center(), source_size));
            });
            Session::paint_split(ui, stage, edge);
            return true;
        }
        let inspecting = p.magnifier.active();
        if let Some(source) = &self.color.source
            && let Some(error) = self.color.inspector.paint(
                ui,
                &mut p.magnifier,
                stage,
                image,
                p.panel,
                source,
                angle,
                &self.areas,
            )
        {
            self.notify(ui.ctx(), error);
        }
        inspecting
    }

    // The normal non-colour path can continue to use its cheap individual
    // textures. Complex colour, preset and histogram work stays off the UI.
    pub(super) fn color_preview(&mut self, ctx: &egui::Context) -> Option<Frame> {
        let palette = self.palette_open() && !self.clean && self.toolbar.preview.is_none();
        let active = palette.then_some(self.active);
        let guides = if palette {
            self.color
                .palette
                .as_ref()
                .map_or_else(Guides::default, Session::guides)
        } else {
            Guides::default()
        };
        let preview = self.color.preview.get_or_insert_with(|| Preview::new(ctx));
        let previous = preview.last.as_ref();
        if previous.is_none_or(|p| {
            p.active != active
                || p.guides != guides
                || !Area::same_visible(&p.areas, &self.areas)
                || active.is_some_and(|i| {
                    p.areas[i].effect.current_step() != self.areas[i].effect.current_step()
                })
        }) {
            let mut request = Request {
                analysis_id: previous.map_or(0, |p| p.analysis_id),
                areas: self.areas.clone(),
                active,
                guides,
                source: self.color.source.clone(),
                angle: self.initial_angle,
            };
            if previous.is_none_or(|last| !request.same_input(last)) {
                request.analysis_id += 1;
                if let Some(p) = &mut self.color.palette {
                    p.clear_analysis();
                }
            }
            let job = Arc::new(request);
            preview.worker.submit(job.clone());
            preview.last = Some(job);
        }
        let mut frame = None;
        let last = preview.last.as_ref()?;
        for result in preview.receiver.try_iter() {
            let current = Arc::ptr_eq(&result.job, last);
            if let Some(p) = &mut self.color.palette {
                if let Some(data) = result.analysis
                    && result.job.analysis_id == last.analysis_id
                {
                    p.set_analysis(ctx, data);
                }
                if current && let Some(data) = result.readout {
                    p.set_readout(ctx, data);
                }
            }
            if current
                || (result.job.active == last.active && ctx.input(|i| i.pointer.primary_down()))
            {
                frame = Some(result.frame);
            }
        }
        frame
    }
}

struct Request {
    areas: Vec<Area>,
    analysis_id: u64,
    active: Option<usize>,
    guides: Guides,
    source: Option<Arc<Decoded>>,
    angle: f32,
}

impl Request {
    fn refined(
        &self,
        source: &RgbaImage,
        edge: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Frame> {
        if cancelled() {
            return None;
        }
        let mut full = canvas::oriented_pixels(source, self.angle).ok()?;
        CropSelection::render_until(&self.areas, &mut full, true, cancelled);
        if cancelled() {
            return None;
        }
        let small = crate::viewer::scaled(&full, edge);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [small.width() as usize, small.height() as usize],
            small.as_raw(),
        );
        Some(Frame {
            image,
            alpha: small.pixels().any(|p| p[3] != 255),
            areas: self.areas.clone(),
        })
    }

    fn same_input(&self, other: &Self) -> bool {
        let Some(i) = self.active else { return false };
        if other.active != Some(i) {
            return false;
        }
        let (a, b) = (&self.areas[i], &other.areas[i]);
        a.layer.id == b.layer.id
            && a.layer.opacity == b.layer.opacity
            && a.layer.blend == b.layer.blend
            && a.rect == b.rect
            && a.full == b.full
            && a.effect.same_color_input(&b.effect)
            && Area::same_visible(&self.areas[..i], &other.areas[..i])
    }
}

pub(super) struct Frame {
    pub(super) image: egui::ColorImage,
    pub(super) alpha: bool,
    pub(super) areas: Vec<Area>,
}

struct ResultFrame {
    job: Arc<Request>,
    frame: Frame,
    analysis: Option<Analysis>,
    readout: Option<Readout>,
}

pub(super) struct Preview {
    last: Option<Arc<Request>>,
    worker: Latest<Arc<Request>>,
    receiver: mpsc::Receiver<ResultFrame>,
}

impl Preview {
    fn new(ctx: &egui::Context) -> Self {
        let (send, receiver) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let mut input: Option<(u64, RgbaImage)> = None;
        let mut large = None;
        let mut maps = PreviewMaps::default();
        let mut last_frame: Option<std::time::Instant> = None;
        let worker = Latest::cancellable(move |job: Arc<Request>, cancelled| {
            let first = &job.areas[0];
            // Retain the larger Light & Color proxy for a simple global edit.
            let global = first.full
                && job.areas[1..]
                    .iter()
                    .all(|a| !a.shown() || !a.effect.active())
                && !first.effect.stacked()
                && first.effect.mode() == Mode::Color;
            let source = if global && let Some(photo) = &job.source {
                large.get_or_insert_with(|| {
                    let pixels = &photo.pixels;
                    let small = crate::viewer::scaled(
                        pixels,
                        1280.min(pixels.width().max(pixels.height())),
                    );
                    canvas::oriented_pixels(&small, job.angle).unwrap_or(small)
                })
            } else {
                first.effect.sample_image()
            };
            let mut analysis = None;
            let mut readout = None;
            let rendered = if global
                && first.visible
                && let Some(values) = first.effect.plain_color()
            {
                maps.render(source, values)
            } else {
                let mut rendered = source.clone();
                // Skip superseded layers during a drag. Always finish the
                // first frame and allow periodic progress even if input never stops.
                let skippable = last_frame
                    .is_some_and(|time| time.elapsed() < std::time::Duration::from_millis(100));
                CropSelection::render_until(&job.areas, &mut rendered, true, &|| {
                    skippable && cancelled()
                });
                if skippable && cancelled() {
                    return;
                }
                rendered
            };
            if let Some(index) = job.active {
                let a = &job.areas[index];
                let rect = a.fitted([source.width(), source.height()]);
                let whole = a.full && !a.effect.uses_range();
                if input.as_ref().is_none_or(|(last, before)| {
                    *last != job.analysis_id || before.dimensions() != source.dimensions()
                }) {
                    let mut before = source.clone();
                    let (prior, _) = CropSelection::input_before(&job.areas, index);
                    CropSelection::render_into(&prior, &mut before, true);
                    a.effect.color_input(&mut before, rect);
                    let original = if whole && !a.effect.stacked() {
                        job.source.as_ref().map(|p| &p.pixels)
                    } else {
                        None
                    };
                    let selected = if whole {
                        before
                    } else {
                        a.effect.color_sample(&before, rect)
                    };
                    analysis = Some(Analysis::new(&selected, original));
                    input = Some((job.analysis_id, selected));
                }
                if job.guides != Guides::default() && !cancelled() {
                    let selected = &input.as_ref().unwrap().1;
                    let masked;
                    let after = if whole {
                        &rendered
                    } else {
                        masked = RegionEffect::guide_output(&rendered, selected);
                        &masked
                    };
                    readout = Some(job.guides.measure(selected, after));
                }
            } else {
                input = None;
            }
            let alpha = rendered.pixels().any(|p| p[3] != 255);
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [rendered.width() as usize, rendered.height() as usize],
                rendered.as_raw(),
            );
            let frame = Frame {
                image,
                alpha,
                areas: job.areas.clone(),
            };
            if send
                .send(ResultFrame {
                    job: job.clone(),
                    frame,
                    analysis,
                    readout,
                })
                .is_ok()
            {
                last_frame = Some(std::time::Instant::now());
                ctx.request_repaint();
            }
            // The cheap frame tracks the drag. At rest, filter the original
            // pixels first, just as Apply does, and only then reduce for display.
            let Some(photo) = job.source.as_ref() else {
                return;
            };
            let edge = source.width().max(source.height());
            if !job
                .areas
                .iter()
                .any(|a| a.shown() && a.effect.pixel_detail())
                || photo.pixels.width().max(photo.pixels.height()) <= edge
            {
                return;
            }
            for _ in 0..6 {
                if cancelled() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            if cancelled() {
                return;
            }
            if let Some(frame) = job.refined(&photo.pixels, edge, cancelled)
                && !cancelled()
                && send
                    .send(ResultFrame {
                        job,
                        frame,
                        analysis: None,
                        readout: None,
                    })
                    .is_ok()
            {
                ctx.request_repaint();
            }
        });
        Self {
            last: None,
            worker,
            receiver,
        }
    }
}

#[test]
fn detail_preview_downsamples_after_sharpening_in_both_scopes() {
    let ctx = egui::Context::default();
    let src = RgbaImage::from_fn(161, 129, |x, y| {
        image::Rgba([(x % 5 * 43) as u8, (y % 7 * 31) as u8, 90, 255])
    });
    for full in [false, true] {
        let mut edit = CropSelection::new(0.);
        edit.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Sharpen).unwrap());
        if full {
            edit.start_full(false);
        }
        assert!(edit.areas[0].effect.pixel_detail());
        let job = Request {
            areas: edit.areas.clone(),
            analysis_id: 0,
            active: None,
            guides: Default::default(),
            source: None,
            angle: 0.,
        };
        assert!(job.refined(&src, 42, &|| true).is_none());
        let actual = job.refined(&src, 42, &|| false).unwrap();
        let expected = crate::viewer::scaled(&edit.apply_areas(src.clone()), 42);
        assert_eq!(
            actual.image.pixels,
            egui::ColorImage::from_rgba_unmultiplied(
                [expected.width() as usize, expected.height() as usize],
                expected.as_raw()
            )
            .pixels
        );
    }
}
