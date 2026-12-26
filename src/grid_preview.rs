//! Quick Grid and folder peeks never open a file in the viewer or touch its edit history.
use super::{
    load_texture, path_name,
    thumbnail_disk::{self, Unavailable},
    work::Latest,
};
use crate::{decode, i18n::tr};
use eframe::egui::{self, Color32, Rect, Vec2, vec2};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(super) struct Preview {
    worker: Latest<PathBuf>,
    replies: mpsc::Receiver<(PathBuf, Result<image::RgbaImage, Unavailable>)>,
    current: PathBuf,
    texture: Option<egui::TextureHandle>,
    unavailable: Option<Unavailable>,
}

impl Preview {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        let (tx, replies) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = Latest::start(move |path: PathBuf| {
            let pixels = thumbnail_disk::preview(decode::online_only(&path), || {
                decode::local_thumbnail(&path, 1024).ok()
            });
            if tx.send((path, pixels)).is_ok() {
                ctx.request_repaint()
            }
        });
        Self {
            worker,
            replies,
            current: PathBuf::new(),
            texture: None,
            unavailable: None,
        }
    }
    pub(super) fn show(
        &mut self,
        painter: &egui::Painter,
        area: Rect,
        path: &Path,
        cached: Option<&egui::TextureHandle>,
    ) {
        if self.current != path {
            self.current = path.to_owned();
            self.texture = None;
            self.unavailable = None;
            self.worker.submit(path.to_owned());
        }
        for (target, image) in self.replies.try_iter() {
            if target == path {
                self.unavailable = image.as_ref().err().copied();
                self.texture = image
                    .ok()
                    .map(|img| load_texture(painter.ctx(), "Photo preview", &img));
            }
        }
        let p = painter.with_clip_rect(area);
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
                tr(match self.unavailable {
                    Some(Unavailable::OnlineOnly(_)) => "Online only · Open to download",
                    Some(Unavailable::Failed) => "No preview",
                    None => "Opening image…",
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

impl super::Viewer {
    pub(super) fn can_peek(&self, ctx: &egui::Context) -> bool {
        !self.settings_open
            && !self.image_dialog_open()
            && !self.tools.review.active
            && self.slideshow.is_none()
            && self.tools.grid.is_none()
            && !super::native_menu::text_focused(ctx)
            && !egui::Popup::is_any_open(ctx)
            && ctx.input(|i| i.focused && i.modifiers.is_none() && i.key_down(egui::Key::Space))
    }

    pub(super) fn folder_peek(&mut self, ctx: &egui::Context) {
        let Some((path, row)) = self
            .tools
            .hover_photo
            .as_ref()
            .filter(|_| self.can_peek(ctx))
        else {
            self.tools.peek = None;
            return;
        };
        // Paint on a separate layer so moving between rows keeps working.
        let mut area = ctx.content_rect().shrink(14.);
        if row.top() > area.center().y
            && row.top() - area.top()
                > (area.right() - row.right()).max(row.left() - area.left()) * 0.66
        {
            area.max.y = row.top() - 16.;
        } else if row.center().x < area.center().x {
            area.min.x = (row.right() + 20.).min(area.right() - 200.);
        } else {
            area.max.x = (row.left() - 20.).max(area.left() + 200.);
        }
        let cached = self.thumbnails.texture(path);
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            "folder-peek".into(),
        ));
        self.tools
            .peek
            .get_or_insert_with(|| Preview::new(ctx))
            .show(&p, area, path, cached);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::Viewer;
    use std::time::{Duration, Instant};

    #[test]
    fn folder_quick_look_follows_hover_and_preserves_unsaved_changes() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let paths = ["first.png", "second.png", "third.png"].map(|name| {
            let path = dir.path().join(name);
            image::RgbaImage::new(48, 36).save(&path).unwrap();
            path
        });
        v.open_file(paths[0].clone());
        let start = Instant::now();
        while v.loading || v.entries.len() != 3 {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        v.canvas.angle = 90.;
        let token = v.image_request;
        for mode in ["folder", "compact", "contact sheet", "filmstrip"] {
            v.focus_folder_file = true;
            let frame = |v: &mut Viewer, events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(940., 640.))),
                        ..Default::default()
                    },
                    |ctx| {
                        v.shortcuts(ctx);
                        v.tools.hover_photo = None;
                        if mode == "filmstrip" {
                            egui::TopBottomPanel::bottom(mode)
                                .exact_height(165.)
                                .show(ctx, |ui| v.thumbnail_browser(ui, false));
                        } else {
                            egui::SidePanel::left(mode)
                                .default_width(320.)
                                .show(ctx, |ui| {
                                    if mode == "contact sheet" {
                                        v.thumbnail_browser(ui, true);
                                    } else {
                                        v.browser_panel(ui, mode == "compact");
                                    }
                                });
                        }
                        v.folder_peek(ctx);
                    },
                )
            };
            let key = |pressed| egui::Event::Key {
                key: egui::Key::Space,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut v, vec![]);
            let out = frame(&mut v, vec![]);
            let hover = |name: &str| {
                egui::Event::PointerMoved(
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text == name => {
                                Some(t.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {name} in {mode}")),
                )
            };
            frame(&mut v, vec![hover("second.png")]);
            frame(&mut v, vec![key(true)]);
            assert_eq!(v.tools.peek.as_ref().unwrap().current, paths[1]);
            frame(&mut v, vec![hover("third.png")]);
            assert_eq!(v.tools.peek.as_ref().unwrap().current, paths[2]);
            while v.tools.peek.as_ref().unwrap().texture.is_none() {
                frame(&mut v, vec![]);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
            frame(&mut v, vec![key(false)]);
            assert!(v.tools.peek.is_none() && v.pending_leave.is_none());
            assert_eq!(v.image_request, token);
            assert_eq!(v.file.as_ref(), Some(&paths[0]));
            assert_eq!(v.canvas.angle, 90.);
        }
    }
}
