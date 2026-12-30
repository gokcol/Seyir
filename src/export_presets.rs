use super::*;
use crate::output;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
struct Recipe {
    name: String,
    size: Size,
    ext: String,
    sharing: Sharing,
}
fn extension(ext: &str) -> &'static str {
    match ext {
        "jpg" => "jpg",
        "webp" => "webp",
        _ => "png",
    }
}
#[derive(Default, Clone)]
struct Saved {
    items: Vec<Recipe>,
    name: String,
    error: Option<String>,
}
const FILE: &str = "export-presets.json";
impl Saved {
    fn update(&mut self, items: Vec<Recipe>) {
        match super::super::remember::save(FILE, &items) {
            Ok(()) => {
                self.items = items;
                self.error = None;
                self.name.clear();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}
pub(in crate::viewer) fn recipes(
    ui: &mut egui::Ui,
    size: &mut Size,
    ext: &mut &'static str,
    sharing: &mut Sharing,
    favourites: &[PathBuf],
    destination: &mut ExportFolder,
) {
    ui.horizontal_wrapped(|ui| {
        let compact = ui.ctx().content_rect().height() < 520.;
        let button = ui.add(
            ActionButton::new(Glyph::Star(false), "Export presets")
                .dropdown()
                .compact(compact),
        );
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(264.);
                let id = egui::Id::new("export recipes");
                let mut saved = ui
                    .data(|d| d.get_temp::<Saved>(id))
                    .unwrap_or_else(|| Saved {
                        items: super::super::remember::load(FILE).unwrap_or_default(),
                        ..Default::default()
                    });
                egui::ScrollArea::vertical()
                    .max_height(160.)
                    .show(ui, |ui| {
                        let mut remove = None;
                        for (idx, r) in saved.items.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let label = if r.sharing.keep_metadata {
                                    format!("EXIF + XMP · {}", r.name)
                                } else {
                                    r.name.clone()
                                };
                                if ui
                                    .add_sized([210., 28.], egui::Button::new(label).truncate())
                                    .clicked()
                                {
                                    *size = r.size;
                                    *sharing = r.sharing;
                                    *ext = extension(&r.ext);
                                    ui.close();
                                }
                                if ui
                                    .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                                    .clicked()
                                {
                                    remove = Some(idx);
                                }
                            });
                        }
                        if let Some(i) = remove {
                            let mut items = saved.items.clone();
                            items.remove(i);
                            saved.update(items);
                        }
                    });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut saved.name)
                            .desired_width(178.)
                            .char_limit(48)
                            .hint_text(tr("Name")),
                    );
                    let name = saved.name.trim();
                    if ui
                        .add_enabled(
                            !name.is_empty(),
                            ActionButton::new(Glyph::Save, "Save").compact(true),
                        )
                        .clicked()
                    {
                        let mut items = saved.items.clone();
                        items.retain(|r| r.name != name);
                        items.insert(
                            0,
                            Recipe {
                                name: name.into(),
                                size: *size,
                                ext: ext.to_string(),
                                sharing: *sharing,
                            },
                        );
                        saved.update(items);
                        if saved.error.is_none() {
                            ui.close();
                        }
                    }
                });
                if let Some(error) = &saved.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.data_mut(|d| d.insert_temp(id, saved));
            });
        destinations(ui, favourites, destination);
        for (suffix, name) in [("jpg", "JPEG"), ("png", "PNG"), ("webp", "WebP")] {
            if sharing.target_kb.is_some() {
                *ext = "jpg";
            }
            if ui.selectable_value(ext, suffix, name).clicked() && suffix != "jpg" {
                sharing.target_kb = None;
            }
        }
    });
}

pub(super) const PER_PAGE: usize = 20;
#[cfg(test)]
pub(super) fn sheet(
    group: &[PathBuf],
    folder: &Path,
    page: usize,
    names: bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    use std::io::Write;
    let data = sheet_bytes(group, names, cancel)?;
    output::write_file(
        &folder.join(format!("Contact Sheet {page:03}.png")),
        None,
        |f| f.write_all(&data).map_err(|e| e.to_string()),
    )
}
pub(super) fn sheet_bytes(
    group: &[PathBuf],
    names: bool,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let paper = sheet_page(group, names, false, cancel)?;
    Sharing::default().encoded(
        output::Format::Png,
        &paper,
        0.,
        Size::Original,
        (Path::new(""), &paper),
    )
}

pub(super) fn sheet_page(
    group: &[PathBuf],
    names: bool,
    dates: bool,
    cancel: &AtomicBool,
) -> Result<image::RgbaImage, String> {
    use super::super::collage::render::{Theme, title_image};
    use image::{Rgba, RgbaImage, imageops};
    let mut paper = RgbaImage::from_pixel(2480, 3508, Rgba([255; 4]));
    for (idx, path) in group.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr("Cancel").into());
        }
        let x = 385 + (idx % 4) as i64 * 570;
        let y = 104 + (idx / 4) as i64 * 660;
        let height = 616 - u32::from(names) * 62 - u32::from(dates) * 56;
        let small =
            decode::thumbnail(path, 620).map_err(|e| format!("{} · {e}", path_name(path)))?;
        let photo = imageops::thumbnail(
            &small,
            520.min(
                (height as f32 * small.width() as f32 / small.height() as f32)
                    .round()
                    .max(1.) as u32,
            ),
            height.min(
                (520. * small.height() as f32 / small.width() as f32)
                    .round()
                    .max(1.) as u32,
            ),
        );
        imageops::overlay(
            &mut paper,
            &photo,
            x - i64::from(photo.width()) / 2,
            y + i64::from(height - photo.height()) / 2,
        );
        if names {
            let text = path_name(path)
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>();
            let label = if text.chars().count() > 40 {
                format!(
                    "{}…{}",
                    text.chars().take(28).collect::<String>(),
                    text.chars()
                        .rev()
                        .take(10)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                )
            } else {
                text
            };
            let pixels = title_image(&label, Theme::White, [30, 36, 42])?;
            let line = image::DynamicImage::ImageRgba8(pixels)
                .resize(525, 60, imageops::FilterType::Lanczos3)
                .into_rgba8();
            imageops::overlay(
                &mut paper,
                &line,
                x - i64::from(line.width()) / 2,
                y + i64::from(height) + 10,
            );
        }
        if dates && let Some(taken) = crate::metadata::date_taken(path) {
            let pixels = title_image(
                &taken.format("%Y-%m-%d").to_string(),
                Theme::White,
                [73, 84, 99],
            )?;
            let line = image::DynamicImage::ImageRgba8(pixels)
                .resize(500, 51, imageops::FilterType::Lanczos3)
                .into_rgba8();
            imageops::overlay(&mut paper, &line, x - i64::from(line.width()) / 2, y + 570);
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(tr("Cancel").into());
    }
    Ok(paper)
}

#[test]
fn recipes_roundtrip_and_contact_sheets_never_replace_existing_pages() {
    use image::{Rgba, RgbaImage};
    let original = Recipe {
        name: "Web".to_owned(),
        size: Size::Fit {
            width: 1800,
            height: 1200,
        },
        sharing: Sharing {
            target_kb: Some(800),
            keep_metadata: false,
        },
        ext: "jpg".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(FILE);
    super::super::remember::write(&file, &original).unwrap();
    let restored: Recipe = super::super::remember::read(&file).unwrap();
    assert_eq!(original.size, restored.size);
    assert_eq!(original.sharing, restored.sharing);
    assert_eq!(extension(&restored.ext), "jpg");
    let paths = ["first & photo.png", "second.png"].map(|name| dir.path().join(name));
    for path in &paths {
        RgbaImage::from_pixel(32, 16, Rgba([50, 180, 30, 255]))
            .save(path)
            .unwrap();
    }
    let flag = AtomicBool::new(false);
    sheet(&paths, dir.path(), 1, true, &flag).unwrap();
    let page = dir.path().join("Contact Sheet 001.png");
    let pixels = image::open(&page).unwrap().into_rgba8();
    assert_eq!(pixels.dimensions(), (2480, 3508));
    assert_eq!(pixels[(385, 340)], Rgba([50, 180, 30, 255]));
    assert!((670..720).any(|y| (120..630).any(|x| pixels[(x, y)][0] < 180)));
    assert!(sheet(&paths, dir.path(), 1, false, &flag).is_err());
    flag.store(true, Ordering::Relaxed);
    assert!(sheet(&paths, dir.path(), 2, true, &flag).is_err());
    assert!(!dir.path().join("Contact Sheet 002.png").exists());
}
