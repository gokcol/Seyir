//! Show missing fields on request. The placeholders are display-only.
use super::{ImageMetadata, egui, panel_ui, tr};
use crate::metadata::fields::Key;
use std::borrow::Cow;

const CAMERA: &[&str] = &["Camera make", "Camera model", "Lens model"];
const CAPTURE: &[&str] = &[
    "Date taken",
    "Location",
    "Exposure",
    "Aperture",
    "ISO",
    "Exposure compensation",
    "Focal length",
    "35 mm equivalent",
    "Flash fired",
    "White balance",
];
const GROUPS: &[(&str, &[&str])] = &[
    (
        "Image",
        &[
            "Pixel type",
            "Color space",
            "ICC profile",
            "Orientation",
            "Print resolution",
            "Software",
            "Date digitized",
            "EXIF modified",
        ],
    ),
    ("Camera & lens", CAMERA),
    ("Capture settings", CAPTURE),
    (
        "Metadata",
        &[
            "Title",
            "Description",
            "Rating",
            "Comments",
            "Author",
            "Copyright",
            "Keywords",
            "IPTC keywords",
            "EXIF description",
            "EXIF artist",
            "EXIF copyright",
        ],
    ),
];

fn value<'a>(info: &'a ImageMetadata, label: &str) -> Option<&'a str> {
    // Editable XMP lives separately. Archives and read-only photos already
    // include those fields in the inspected details.
    if let Some(data) = &info.editable {
        let field = match label {
            "Title" => Some(&data.title),
            "Description" => Some(&data.description),
            "Author" => Some(&data.author),
            "Copyright" => Some(&data.copyright),
            "Keywords" => Some(&data.keywords),
            _ => None,
        };
        if let Some(s) = field.filter(|s| !s.trim().is_empty()) {
            return Some(s);
        }
    }
    info.details
        .iter()
        .find(|(k, v)| k == label && !v.trim().is_empty())
        .map(|(_, s)| s.as_str())
        .or_else(|| {
            // Prefer the decoder's display units. Fill gaps in the common
            // descriptive fields from the other namespaces, without exposing GPS.
            let key = [
                Key::Title,
                Key::Description,
                Key::Comment,
                Key::Rating,
                Key::Author,
                Key::Copyright,
                Key::Keywords,
                Key::Taken,
                Key::Make,
                Key::Model,
                Key::Lens,
                Key::Software,
                Key::Digitized,
                Key::Modified,
                Key::Iso,
            ]
            .into_iter()
            .find(|k| k.label() == label)?;
            info.sources.preferred(key)
        })
}

pub(super) fn display_value<'a>(label: &str, text: &'a str) -> Cow<'a, str> {
    match label {
        "Flash fired" | "White balance" | "Location" => tr(text).into(),
        "Date taken" | "Date digitized" | "EXIF modified"
            if chrono::NaiveDateTime::parse_from_str(text, "%Y:%m:%d %H:%M:%S").is_ok() =>
        {
            text.replacen(':', "-", 2).into()
        }
        _ => text.into(),
    }
}

pub(super) fn show(ui: &mut egui::Ui, info: &ImageMetadata, show_missing: &mut bool) {
    ui.add_space(4.);
    ui.checkbox(show_missing, tr("Show missing fields"));
    if *show_missing {
        crate::i18n::paragraph(ui, "— means Seyir found no value in this file.", true);
    }
    for &(group, labels) in GROUPS {
        if *show_missing {
            ui.add_space(6.);
            ui.strong(tr(group));
            if group == "Camera & lens"
                && !CAMERA
                    .iter()
                    .chain(CAPTURE)
                    .any(|&k| !matches!(k, "Date taken" | "Location") && value(info, k).is_some())
            {
                crate::i18n::paragraph(
                    ui,
                    "Scans and shared images may lack camera details.",
                    true,
                );
            }
        }
        for &key in labels {
            if let Some(s) = value(info, key) {
                panel_ui::detail(ui, key, &display_value(key, s));
            } else if *show_missing {
                panel_ui::detail(ui, key, "—");
            }
        }
    }
    // Preserve any additional tags from the decoder outside the common list.
    for (label, text) in &info.details {
        if !GROUPS
            .iter()
            .any(|(_, labels)| labels.contains(&label.as_str()))
        {
            panel_ui::detail(ui, label, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{metadata, theme};

    fn render(info: &ImageMetadata, missing: bool, theme: egui::ThemePreference) -> Vec<String> {
        let ctx = egui::Context::default();
        theme::set_appearance(&ctx, theme);
        theme::apply(&ctx, crate::layout::Layout::StudioDesk);
        let mut expanded = missing;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(250., 2000.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, info, &mut expanded);
                    assert!(ui.min_rect().width() <= 235.);
                });
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn missing_fields_are_opt_in_and_do_not_infer_capture_time_from_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("no_camera.png");
        image::RgbImage::new(4, 3).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let info = metadata::read(&path).unwrap();
        assert!(info.modified.is_some() && value(&info, "Date taken").is_none());
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let basic = render(&info, false, theme);
            assert!(basic.contains(&"Show missing fields".into()));
            assert!(basic.contains(&"Pixel type".into()));
            assert!(!basic.contains(&"—".into()) && !basic.contains(&"Camera model".into()));
            let full = render(&info, true, theme);
            for (group, labels) in GROUPS {
                assert!(full.contains(&group.to_string()));
                for &label in *labels {
                    assert_eq!(full.iter().filter(|s| *s == label).count(), 1, "{label}");
                }
            }
            assert!(full.contains(&"Scans and shared images may lack camera details.".into()));
            assert!(full.contains(&"—".into()));
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(info.editable, Some(Default::default()));
    }

    #[test]
    fn camera_scan_and_descriptive_fields_survive_either_view() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("image.jpg");
        image::RgbImage::new(4, 3).save(&path).unwrap();
        let mut info = metadata::read(&path).unwrap();
        info.editable.as_mut().unwrap().title = "Camera test".into();
        info.details.extend([
            ("Camera model".into(), "Example 1".into()),
            ("Date digitized".into(), "2024:01:23 12:34:56".into()),
            ("IPTC keywords".into(), "travel".into()),
            ("Additional tag".into(), "Extra".into()),
        ]);
        for read_only in [false, true] {
            if read_only {
                info.editable = None;
                info.details.push(("Title".into(), "Camera test".into()));
            }
            for missing in [false, true] {
                let rows = render(&info, missing, egui::ThemePreference::Light);
                for text in [
                    "Camera test",
                    "Example 1",
                    "2024-01-23 12:34:56",
                    "travel",
                    "Extra",
                ] {
                    assert_eq!(rows.iter().filter(|s| *s == text).count(), 1, "{text}");
                }
                assert!(!rows.contains(&"Scans and shared images may lack camera details.".into()));
            }
        }
    }
}
