//! Keep a single decoder busy only after a gesture settles. Store the visible
//! region of each source, never six complete camera pictures on the GPU.
use super::*;
use crate::work::ImageCache;
use std::{sync::Mutex, time::Duration};

pub(super) struct Pane {
    pub path: PathBuf,
    pub view: Rect,
    pub img: Rect,
    pub offset: Vec2,
    pub preview: egui::TextureId,
}
const UNIT: Rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
#[derive(Clone, PartialEq)]
struct Request {
    path: PathBuf,
    uv: Rect,
}
struct Patch {
    uv: Rect,
    tex: egui::TextureHandle,
}
type Reply = (u64, PathBuf, Result<Patch, String>);
pub(super) struct Inspection {
    jobs: Latest<(u64, Vec<Request>)>,
    rx: mpsc::Receiver<Reply>,
    desired: Vec<Request>,
    due: Option<f64>,
    generation: u64,
    patches: HashMap<PathBuf, Result<Patch, String>>,
}

fn crop(source: &RgbaImage, uv: Rect) -> (RgbaImage, Rect) {
    let dim = vec2(source.width() as f32, source.height() as f32);
    let start = (uv.min.to_vec2() * dim)
        .floor()
        .clamp(Vec2::ZERO, dim - Vec2::splat(1.));
    let end = (uv.max.to_vec2() * dim)
        .ceil()
        .clamp(start + Vec2::splat(1.), dim);
    let size = end - start;
    let rect = Rect::from_min_max((start / dim).to_pos2(), (end / dim).to_pos2());
    let region = image::imageops::crop_imm(
        source,
        start.x as u32,
        start.y as u32,
        size.x as u32,
        size.y as u32,
    );
    let scale = 2048. / size.max_elem();
    if scale >= 1. {
        (region.to_image(), rect)
    } else {
        let d = (size * scale).round().max(Vec2::splat(1.));
        (
            image::imageops::thumbnail(&*region, d.x as u32, d.y as u32),
            rect,
        )
    }
}
fn uv(img: Rect, view: Rect) -> Rect {
    Rect::from_min_max(
        ((view.min - img.min) / img.size()).to_pos2(),
        ((view.max - img.min) / img.size()).to_pos2(),
    )
    .intersect(UNIT)
}
fn draw(painter: &egui::Painter, pane: &Pane, img: Rect, patch: Option<&Patch>) {
    let visible = uv(img, painter.clip_rect());
    if let Some(patch) = patch
        && patch.uv.expand(0.00001).contains_rect(visible)
    {
        let r = Rect::from_min_size(
            img.min + patch.uv.min.to_vec2() * img.size(),
            img.size() * patch.uv.size(),
        );
        painter.image(patch.tex.id(), r, UNIT, Color32::WHITE);
    } else {
        painter.image(pane.preview, img, UNIT, Color32::WHITE);
    }
}
impl Inspection {
    pub(super) fn new(ctx: &Context) -> Self {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let cache = Mutex::new(ImageCache::default());
        let jobs =
            Latest::cancellable(move |(generation, requests): (u64, Vec<Request>), cancel| {
                for r in requests {
                    if cancel() {
                        break;
                    }
                    let result = ImageCache::load(&cache, &r.path).and_then(|im| {
                        if cancel() {
                            return Err(String::new());
                        }
                        let (pixels, uv) = crop(&im.pixels, r.uv);
                        Ok(Patch {
                            uv,
                            tex: load_texture(&ctx, "compare-detail", &pixels),
                        })
                    });
                    if cancel() || tx.send((generation, r.path, result)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                cache.lock().unwrap().release_images();
            });
        Self {
            jobs,
            rx,
            desired: vec![],
            due: None,
            generation: 0,
            patches: HashMap::new(),
        }
    }
    fn patch(&self, p: &Pane) -> Option<&Patch> {
        self.patches.get(&p.path).and_then(|v| v.as_ref().ok())
    }
    pub(super) fn paint(&self, ui: &egui::Ui, p: &Pane) {
        let painter = ui.painter().with_clip_rect(p.view);
        draw(&painter, p, p.img, self.patch(p));
        if let Some(Err(_)) = self.patches.get(&p.path) {
            painter.text(
                p.view.left_top() + vec2(5., 5.),
                egui::Align2::LEFT_TOP,
                tr("Preview only"),
                egui::FontId::proportional(12.),
                ui.visuals().warn_fg_color,
            );
        }
    }
    pub(super) fn update(&mut self, ui: &egui::Ui, panes: &[Pane], zoom: f32, magnify: bool) {
        let cursor = ui.input(|i| {
            (i.focused && (magnify || (i.modifiers.is_none() && i.key_down(Key::M))))
                .then(|| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()))
                .flatten()
        });
        let point = cursor.and_then(|pos| {
            panes
                .iter()
                .find(|p| p.view.intersect(p.img).contains(pos))
                .map(|p| (pos - p.img.min) / p.img.size() - p.offset)
        });
        let mut requests = Vec::new();
        for p in panes {
            let mut region = uv(p.img, p.view);
            if let Some(point) = point {
                let target = (point + p.offset).clamp(Vec2::ZERO, Vec2::splat(1.));
                let dim = Vec2::splat(p.view.size().min_elem().clamp(1., 134.));
                let pos = (p.img.min + target * p.img.size()).clamp(
                    p.view.min + dim * 0.5,
                    (p.view.max - dim * 0.5).max(p.view.min + dim * 0.5),
                );
                let lens = Rect::from_center_size(pos, dim);
                let mag = Rect::from_min_size(pos - target * p.img.size() * 3., p.img.size() * 3.);
                let painter = ui.painter().with_clip_rect(lens);
                painter.rect_filled(lens, 0, ui.visuals().panel_fill);
                draw(&painter, p, mag, self.patch(p));
                painter.rect_stroke(
                    lens,
                    0,
                    (2., ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
                region = uv(mag, lens);
            }
            if zoom > 1. || point.is_some() {
                requests.push(Request {
                    path: p.path.clone(),
                    uv: region,
                });
            }
        }
        let now = ui.input(|i| i.time);
        if requests != self.desired {
            self.generation += 1;
            if self.due.is_none() && !self.desired.is_empty() {
                self.jobs.submit((self.generation, vec![]));
            }
            self.patches
                .retain(|path, _| requests.iter().any(|r| &r.path == path));
            self.desired = requests;
            self.due = (!self.desired.is_empty()).then_some(now + 0.115);
        }
        if let Some(due) = self.due {
            if now >= due {
                self.due = None;
                self.jobs.submit((self.generation, self.desired.clone()));
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(due - now));
            }
        }
        while let Ok((id, path, result)) = self.rx.try_recv() {
            if self.generation == id {
                self.patches.insert(path, result);
                ui.ctx().request_repaint();
            }
        }
    }
}

#[test]
fn detail_crops_original_pixels_to_visible_bounds() {
    let im = RgbaImage::from_fn(4096, 128, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
    let (out, r) = crop(
        &im,
        Rect::from_min_max(egui::pos2(0.5, 0.5), egui::pos2(0.75, 1.)),
    );
    assert_eq!(out.dimensions(), (1024, 64));
    assert_eq!(out.get_pixel(53, 8), im.get_pixel(2101, 72));
    assert_eq!(r.min, egui::pos2(0.5, 0.5));
    assert_eq!(crop(&im, UNIT).0.width(), 2048);
}

#[test]
fn synchronized_lenses_debounce_pan_and_release_detail_on_fit() {
    let ctx = Context::default();
    let tmp = tempfile::tempdir().unwrap();
    let panes = (0..6)
        .map(|i| {
            let path = tmp.path().join(format!("{i}.png"));
            RgbaImage::new(120, 80).save(&path).unwrap();
            let view = Rect::from_min_size(
                egui::pos2((i % 3) as f32 * 200., (i / 3) as f32 * 150.),
                vec2(180., 125.),
            );
            Pane {
                path,
                view,
                img: view,
                offset: vec2(i as f32 * 0.01, 0.),
                preview: egui::TextureId::default(),
            }
        })
        .collect::<Vec<_>>();
    let mut state = Inspection::new(&ctx);
    let frame = |s: &mut Inspection, time, magnify, pt| {
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                events: vec![egui::Event::PointerMoved(pt)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| s.update(ui, &panes, 1., magnify));
            },
        );
    };
    let p = panes[0].img.center();
    frame(&mut state, 0., true, p);
    assert_eq!(state.desired.len(), 6);
    for (r, p) in state.desired.iter().zip(&panes) {
        assert!((r.uv.center().x - 0.5 - p.offset.x).abs() < 0.001);
    }
    let moved = p + vec2(5., 5.);
    frame(&mut state, 0.09, true, moved);
    assert!(state.due.unwrap() > 0.2 && state.patches.is_empty());
    frame(&mut state, 0.25, true, moved);
    for i in 0..500 {
        if state.patches.len() == 6 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        frame(&mut state, 0.3 + 0.01 * i as f64, true, moved);
    }
    assert_eq!(state.patches.len(), 6);
    assert!(state.patches.values().all(Result::is_ok));
    frame(&mut state, 6., false, moved);
    assert!(state.desired.is_empty() && state.patches.is_empty() && state.due.is_none());
}
