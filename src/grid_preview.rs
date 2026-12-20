//! Quick Grid peeks never open a file in the viewer or touch its edit history.
use super::super::{load_texture, path_name, work::Latest};
use crate::{decode, i18n::tr};
use eframe::egui::{self, Color32, Rect, Vec2, vec2};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(super) struct Preview {
    worker: Latest<PathBuf>,
    replies: mpsc::Receiver<(PathBuf, Option<image::RgbaImage>)>,
    current: PathBuf,
    texture: Option<egui::TextureHandle>,
    failed: bool,
}

impl Preview {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        let (tx, replies) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = Latest::start(move |path: PathBuf| {
            let pixels = decode::thumbnail(&path, 1024).ok();
            if tx.send((path, pixels)).is_ok() {
                ctx.request_repaint()
            }
        });
        Self {
            worker,
            replies,
            current: PathBuf::new(),
            texture: None,
            failed: false,
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        area: Rect,
        path: &Path,
        cached: Option<&egui::TextureHandle>,
    ) {
        if self.current != path {
            self.current = path.to_owned();
            self.texture = None;
            self.failed = false;
            self.worker.submit(path.to_owned());
        }
        for (target, image) in self.replies.try_iter() {
            if target == path {
                self.failed = image.is_none();
                self.texture = image.map(|img| load_texture(ui.ctx(), "Quick Grid preview", &img));
            }
        }
        let p = ui.painter().with_clip_rect(area);
        p.rect_filled(area, 10, Color32::from_black_alpha(216));
        let photo = area.shrink2(vec2(16., 16.));
        let bounds = Rect::from_min_max(photo.min, photo.max - vec2(0., 32.));
        if !bounds.is_positive() {
            return;
        }
        if let Some(tex) = self.texture.as_ref().or(cached) {
            let size = tex.size_vec2();
            let scale = (bounds.size() / size).min_elem().min(1.);
            p.image(
                tex.id(),
                Rect::from_center_size(bounds.center(), size * scale),
                Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.)),
                Color32::WHITE,
            );
        } else {
            p.text(
                bounds.center(),
                egui::Align2::CENTER_CENTER,
                tr(if self.failed {
                    "No preview"
                } else {
                    "Opening image…"
                }),
                egui::FontId::proportional(14.),
                Color32::WHITE,
            );
        }
        p.text(
            photo.center_bottom(),
            egui::Align2::CENTER_BOTTOM,
            path_name(path),
            egui::FontId::proportional(14.),
            Color32::WHITE,
        );
    }
}
