//! Proof the encoded file, not just the resized bitmap. No temporary file is written.
use super::*;
use crate::{
    output::Format,
    viewer::{ExportImage, load_texture},
};
use eframe::egui::{Context, Rect, TextureHandle, Ui, Vec2, vec2};
use image::RgbaImage;
struct ResultImage {
    pixels: RgbaImage,
    summary: String,
    privacy: Option<[bool; 4]>,
    name: String,
    thumbnail: Option<TextureHandle>,
}
pub(in crate::viewer) struct Proof {
    worker: mpsc::Receiver<Result<ResultImage, String>>,
    result: Option<Result<ResultImage, String>>,
    detail: Option<(Rect, TextureHandle)>,
    zoom: bool,
}
fn encode(
    sharing: Sharing,
    ext: &str,
    source: &RgbaImage,
    angle: f32,
    size: Size,
    original: (&Path, &RgbaImage),
) -> Result<ResultImage, String> {
    let format = match ext {
        _ if sharing.target_kb.is_some() => Format::Jpeg,
        "jpg" | "jpeg" => Format::Jpeg,
        "webp" => Format::WebP,
        _ => Format::Png,
    };
    let bytes = sharing.encoded(format, source, angle, size, original)?;
    let pixels = image::load_from_memory(&bytes)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let summary = format!(
        "{} × {}   ·   {}   ·   {}",
        pixels.width(),
        pixels.height(),
        format!("{format:?}").to_uppercase(),
        crate::viewer::bytes_label(bytes.len() as u64)
    );
    Ok(ResultImage {
        privacy: crate::metadata::export_privacy(&bytes),
        name: crate::viewer::path_name(original.0),
        pixels,
        summary,
        thumbnail: None,
    })
}
impl Proof {
    fn start(
        ctx: &Context,
        job: impl FnOnce() -> Result<ResultImage, String> + Send + 'static,
    ) -> Self {
        let (tx, worker) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self {
            worker,
            result: None,
            detail: None,
            zoom: false,
        }
    }
    pub(in crate::viewer) fn photo(
        ctx: &Context,
        img: &ExportImage,
        size: Size,
        sharing: Sharing,
        ext: &'static str,
        destination: Option<PathBuf>,
    ) -> Self {
        let (source, original, path, angle) = (
            img.source.clone(),
            img.original.clone(),
            img.path.clone(),
            img.angle,
        );
        Self::start(ctx, move || {
            let edited = !Arc::ptr_eq(&source, &original) || angle != 0.;
            let ext = if sharing.target_kb.is_some() {
                "jpg"
            } else {
                ext
            };
            let folder = destination
                .as_deref()
                .or_else(|| crate::archive::source(&path).parent());
            let name = suggest_name(&path, folder, ext, edited, size);
            let mut result = encode(
                sharing,
                ext,
                &source.pixels,
                angle,
                size,
                (&path, &original.pixels),
            )?;
            result.name = name;
            Ok(result)
        })
    }
    pub(super) fn batch(ctx: &Context, plan: Plan, path: PathBuf, name: String) -> Self {
        Self::start(ctx, move || {
            let (image, original) = plan.source_pair(&path)?;
            let (pixels, size) = plan.render(&image.pixels);
            let mut result = encode(
                plan.sharing,
                plan.format,
                &pixels,
                0.,
                size,
                (&path, &original.as_ref().unwrap_or(&image).pixels),
            )?;
            result.name = name;
            Ok(result)
        })
    }
    pub(super) fn busy(&self) -> bool {
        self.result.is_none()
    }
    pub(in crate::viewer) fn show(&mut self, ui: &mut Ui) -> bool {
        if self.result.is_none() {
            self.result = match self.worker.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err(tr("Export Preview").to_owned())),
            };
        }
        ui.horizontal(|ui| {
            ui.strong(tr("Export Preview"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.toggle_value(&mut self.zoom, "1:1");
            });
        });
        if let Some(Ok(img)) = &self.result {
            egui::CollapsingHeader::new(tr("Metadata & Privacy"))
                .default_open(false)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(&img.name).truncate())
                        .on_hover_text(&img.name);
                    ui.horizontal_wrapped(|ui| {
                        for (i, key) in
                            ["Location", "Camera & lens", "Personal details", "Thumbnail"]
                                .into_iter()
                                .enumerate()
                        {
                            let label = tr(key);
                            let status = match img.privacy {
                                Some(p) if p[i] => tr("Yes"),
                                Some(_) => tr("No"),
                                None => "?",
                            };
                            ui.label(format!("{label} · {status}"));
                        }
                    });
                });
        }
        let (r, res) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                (ui.ctx().content_rect().height() - ui.cursor().top().max(0.) - 167.)
                    .clamp(100., 365.),
            ),
            egui::Sense::click_and_drag(),
        );
        ui.painter().rect_filled(r, 10, ui.visuals().faint_bg_color);
        match self.result.as_mut() {
            None => {
                ui.put(r, egui::Spinner::new());
            }
            Some(Err(message)) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(message.as_str()).color(ui.visuals().error_fg_color),
                    )
                    .truncate(),
                )
                .on_hover_text(message.as_str());
            }
            Some(Ok(img)) => {
                let px = &img.pixels;
                let dims = vec2(px.width() as f32, px.height() as f32);
                let fit = Rect::from_center_size(r.center(), dims * (r.size() / dims).min_elem());
                if res.clicked() {
                    self.zoom = !self.zoom;
                }
                if self.zoom {
                    let scale = ui.ctx().pixels_per_point();
                    let size = (r.size() * scale).floor().min(dims).max(Vec2::splat(1.));
                    let focus = res
                        .hover_pos()
                        .or_else(|| res.interact_pointer_pos())
                        .map_or(Vec2::splat(0.5), |p| {
                            ((p - r.min) / r.size()).clamp(Vec2::ZERO, Vec2::splat(1.))
                        });
                    let region =
                        Rect::from_min_size(((dims - size) * focus).floor().to_pos2(), size);
                    if self.detail.as_ref().is_none_or(|(last, _)| *last != region) {
                        let tile = image::imageops::crop_imm(
                            px,
                            region.min.x as u32,
                            region.min.y as u32,
                            size.x as u32,
                            size.y as u32,
                        )
                        .to_image();
                        self.detail =
                            Some((region, load_texture(ui.ctx(), "export detail", &tile)));
                    }
                    egui::Image::new(&self.detail.as_ref().unwrap().1)
                        .paint_at(ui, Rect::from_center_size(r.center(), size / scale));
                } else {
                    let tex = img.thumbnail.get_or_insert_with(|| {
                        load_texture(
                            ui.ctx(),
                            "export proof",
                            &crate::viewer::scaled(px, 1024.min(px.width().max(px.height()))),
                        )
                    });
                    egui::Image::new(&*tex).corner_radius(6).paint_at(ui, fit);
                }
                ui.weak(&img.summary);
            }
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.add(ActionButton::new(Glyph::Check, "Close").active(true))
                    .clicked()
            },
        )
        .inner
    }
}

#[test]
fn export_proofs_match_the_file_at_full_resolution_and_target_size() {
    let dir = tempfile::tempdir().unwrap();
    let img = RgbaImage::from_fn(200, 120, |x, y| {
        image::Rgba([(2 * x + y) as u8, (x * y) as u8, (y * 5) as u8, 120])
    });
    for (ext, target_kb) in [("jpg", Some(4)), ("png", None), ("webp", None)] {
        let path = dir.path().join(format!("result.{ext}"));
        let original = (&*path, &img);
        let options = Sharing {
            target_kb,
            keep_metadata: false,
        };
        let proof = encode(options, ext, &img, 90., Size::Original, original).unwrap();
        assert!(!path.exists());
        options
            .export(&path, &img, 90., Size::Original, false, original)
            .unwrap();
        assert_eq!(proof.pixels, image::open(&path).unwrap().to_rgba8());
        if target_kb.is_some() {
            assert!(path.metadata().unwrap().len() <= 4000);
        }
    }
}

#[test]
fn batch_preview_matches_filters_stamp_and_scaling_without_writing_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let src = dir.path().join("source.png");
    let target = dir.path().join("source copy.png");
    let image = RgbaImage::from_pixel(180, 120, image::Rgba([84, 140, 40, 255]));
    image.save(&src).unwrap();
    let logo = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
    let plan = Plan {
        edited: false,
        stamp: Some(crate::viewer::stickers::Stamp::new(&logo)),
        edge: 90,
        format: "png",
        sharing: Sharing::default(),
        look: Adjustments::filters()[6].1.at_strength(75),
    };
    let proof = Proof::batch(&ctx, plan.clone(), src.clone(), "test.jpg".into());
    let result = proof
        .worker
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(!target.exists());
    assert_eq!(result.pixels.dimensions(), (90, 60));
    plan.single(&src, dir.path(), 1).unwrap();
    assert_eq!(result.pixels, image::open(target).unwrap().to_rgba8());
}
