//! Only images explicitly saved by the user go into this local library.
//! A project carries the pixels, never a path into another user's library.
use super::*;
use serde::{Deserialize, Serialize};
const EDGE: u32 = 384;

#[derive(Clone, PartialEq)]
pub(super) struct Artwork(Arc<RgbaImage>);
impl Serialize for Artwork {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.0.dimensions(), self.0.as_raw()).serialize(s)
    }
}
impl<'de> Deserialize<'de> for Artwork {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let ((w, h), rgba) = <((u32, u32), Vec<u8>)>::deserialize(d)?;
        if w == 0 || h == 0 || w > EDGE || h > EDGE || rgba.len() != (w * h * 4) as usize {
            return Err(serde::de::Error::custom("Invalid sticker dimensions"));
        }
        Ok(Self(Arc::new(RgbaImage::from_raw(w, h, rgba).unwrap())))
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Stamp {
    art: Artwork,
    opacity: u8,
    width: u8,
    anchor: u8,
}
impl Stamp {
    pub(super) fn new(img: &RgbaImage) -> Self {
        Self {
            art: Artwork(Arc::new(scaled(
                img,
                EDGE.min(img.width().max(img.height())),
            ))),
            opacity: 70,
            width: 24,
            anchor: 8,
        }
    }
    pub(super) fn valid(&self) -> bool {
        (5..=80).contains(&self.width) && self.opacity <= 100 && self.anchor < 9
    }
    fn placement(&self, bounds: egui::Rect) -> egui::Rect {
        let d = egui::vec2(self.art.0.width() as f32, self.art.0.height() as f32);
        let size = d * (bounds.size() / d).min_elem() * f32::from(self.width) / 100.;
        let offset = egui::vec2((self.anchor % 3) as f32, (self.anchor / 3) as f32) * 0.5;
        let inner = bounds.shrink(bounds.size().min_elem() * 0.035);
        egui::Rect::from_min_size(inner.min + (inner.size() - size) * offset, size)
    }
    pub(super) fn apply(&self, pixels: &mut RgbaImage) {
        let rect = self.placement(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(pixels.width() as f32, pixels.height() as f32),
        ));
        let mut stamp = image::imageops::resize(
            self.art.0.as_ref(),
            rect.width().round().max(1.) as u32,
            rect.height().round().max(1.) as u32,
            image::imageops::FilterType::Lanczos3,
        );
        for p in stamp.pixels_mut() {
            p[3] = ((u16::from(p[3]) * u16::from(self.opacity) + 50) / 100) as u8;
        }
        image::imageops::overlay(
            pixels,
            &stamp,
            rect.left().round() as i64,
            rect.top().round() as i64,
        );
    }
    pub(super) fn paint(&self, ui: &egui::Ui, bounds: egui::Rect) {
        let key = egui::Id::new("active stamp");
        let texture = ui
            .data(|d| d.get_temp::<(Artwork, egui::TextureHandle)>(key))
            .filter(|(a, _)| Arc::ptr_eq(&a.0, &self.art.0))
            .map(|(_, t)| t)
            .unwrap_or_else(|| {
                let t = load_texture(ui.ctx(), "watermark", &self.art.0);
                ui.data_mut(|d| d.insert_temp(key, (self.art.clone(), t.clone())));
                t
            });
        egui::Image::new(&texture)
            .tint(Color32::from_white_alpha(
                (u16::from(self.opacity) * 255 / 100) as u8,
            ))
            .paint_at(ui, self.placement(bounds));
    }
}
fn store(dir: &Path, image: &RgbaImage) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::Builder::new()
        .prefix("sticker-")
        .suffix(".png")
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?;
    let small = scaled(image, EDGE.min(image.width().max(image.height())));
    small
        .write_to(temp.as_file_mut(), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    temp.keep().map_err(|e| e.to_string())?;
    Ok(())
}
type Library = Vec<(PathBuf, egui::TextureHandle)>;
fn thumbnails(ctx: &egui::Context, dir: &Path) -> Library {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| {
            f.file_name().to_string_lossy().starts_with("sticker-")
                && f.path().extension().is_some_and(|s| s == "png")
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.metadata().and_then(|m| m.modified()).ok()));
    files
        .into_iter()
        .filter_map(|file| {
            let path = file.path();
            let image = crate::decode::thumbnail(&path, 80).ok()?;
            Some((path, load_texture(ctx, "sticker", &image)))
        })
        .collect()
}
pub(super) fn picker(
    ui: &mut egui::Ui,
    source: Option<&dyn Fn() -> RgbaImage>,
    error: &mut Option<String>,
) -> Option<RgbaImage> {
    let mut selected = None;
    let button = if ui.layout().main_dir().is_vertical() {
        ui.add(ActionButton::row(Glyph::Star(true), tr("My Stickers")))
    } else {
        ui.add(ActionButton::new(Glyph::Star(true), "My Stickers").dropdown())
    };
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(228.);
            let Some(dir) = crate::path_list::config_path("Stickers") else {
                return;
            };
            let id = egui::Id::new("sticker library");
            if let Some(img) = source
                && ui
                    .add(ActionButton::row(Glyph::Save, tr("Save sticker")))
                    .clicked()
            {
                *error = store(&dir, &img()).err();
                ui.data_mut(|d| d.remove::<Library>(id));
            }
            let list = ui.data(|d| d.get_temp::<Library>(id)).unwrap_or_else(|| {
                let list = thumbnails(ui.ctx(), &dir);
                ui.data_mut(|d| d.insert_temp(id, list.clone()));
                list
            });
            if list.is_empty() {
                ui.weak(format!(
                    "{} → {} → {}",
                    tr("Adjust Image"),
                    tr("Insert"),
                    tr("Save sticker")
                ));
            }
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for row in list.chunks(3) {
                        ui.horizontal(|ui| {
                            for (path, tex) in row {
                                let btn = ui.add(
                                    egui::Button::image(egui::Image::new(tex).fit_to_exact_size(
                                        tex.size_vec2() * (58. / tex.size_vec2().max_elem()),
                                    ))
                                    .min_size(Vec2::splat(66.)),
                                );
                                if btn.clicked() {
                                    match crate::decode::decode(path) {
                                        Ok(img) => selected = Some(img.pixels),
                                        Err(e) => *error = Some(e),
                                    }
                                    ui.close();
                                }
                                btn.context_menu(|ui| {
                                    if ui
                                        .add(ActionButton::row(Glyph::Trash, tr("Remove")))
                                        .clicked()
                                    {
                                        *error =
                                            std::fs::remove_file(path).err().map(|e| e.to_string());
                                        ui.data_mut(|d| d.remove::<Library>(id));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    }
                });
        });
    selected
}
pub(super) fn controls(ui: &mut egui::Ui, stamp: &mut Option<Stamp>) {
    let mut error = None;
    ui.horizontal_wrapped(|ui| {
        if let Some(img) = picker(ui, None, &mut error) {
            *stamp = Some(Stamp::new(&img));
        }
        if stamp.is_some()
            && ui
                .add(ActionButton::new(Glyph::Close, "Remove").compact(true))
                .clicked()
        {
            *stamp = None;
        }
    });
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    if let Some(mark) = stamp {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                for row in 0..3 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        for i in row * 3..row * 3 + 3 {
                            ui.selectable_value(&mut mark.anchor, i, "•");
                        }
                    });
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().slider_width = 80.;
                ui.label(tr("Size"));
                let slider = ui.add(egui::Slider::new(&mut mark.width, 5..=80).suffix("%"));
                if crate::theme::repeat_click(ui, &slider) {
                    mark.width = 24;
                }
                ui.label(tr("Opacity"));
                let slider = ui.add(egui::Slider::new(&mut mark.opacity, 0..=100).suffix("%"));
                if crate::theme::repeat_click(ui, &slider) {
                    mark.opacity = 70;
                }
            });
        });
    }
}

#[test]
fn sticker_library_keeps_alpha_and_bounds_imported_art() {
    let dir = tempfile::tempdir().unwrap();
    let image = RgbaImage::from_pixel(640, 320, image::Rgba([10, 23, 254, 110]));
    store(dir.path(), &image).unwrap();
    let library = thumbnails(&egui::Context::default(), dir.path());
    assert_eq!(library.len(), 1);
    let logo = crate::decode::decode(&library[0].0).unwrap().pixels;
    assert_eq!(logo.dimensions(), (EDGE, EDGE / 2));
    assert_eq!(logo[(10, 10)][3], 110);
    for invalid in ["[[0,0],[]]", "[[384,384],[1]]", "[[65534,65534],[]]"] {
        assert!(serde_json::from_str::<Artwork>(invalid).is_err());
    }
}
