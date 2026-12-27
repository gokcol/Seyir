//! Small, named recipes. Keep settings only, never thumbnail or source pixels.
use super::Adjustments;
use crate::viewer::panel_ui::{ActionButton, Glyph};
use crate::{i18n::tr, path_list};
use eframe::egui;
use std::{collections::BTreeMap, fs, io, path::Path};

type Recipes = BTreeMap<String, Adjustments>;
impl Adjustments {
    // Selection stacks and presets both persist the complete recipe.
    pub(in crate::viewer) fn valid(self) -> bool {
        [
            self.exposure,
            self.blacks,
            self.whites,
            self.clarity,
            self.dehaze,
            self.brightness,
            self.contrast,
            self.warmth,
            self.tint,
            self.vibrance,
            self.shadows,
            self.highlights,
            self.saturation,
            self.vignette,
        ]
        .into_iter()
        .all(|v| (-100..=100).contains(&v))
            && [
                self.grain,
                self.glow,
                self.split_tone,
                self.sharpness,
                self.denoise,
            ]
            .into_iter()
            .all(|v| (0..=100).contains(&v))
            && self.levels.valid()
            && self.curve.valid()
            && self.equalize <= 100
            && self.mixer.valid()
    }
}

fn read(file: &Path) -> io::Result<Recipes> {
    match fs::metadata(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Recipes::new()),
        Err(e) => return Err(e),
        Ok(m) if m.len() > 256 * 1024 => return Err(io::Error::other("Preset file too large")),
        _ => {}
    }
    let recipes: Recipes = serde_json::from_slice(&fs::read(file)?)?;
    for (name, a) in &recipes {
        if name.trim().is_empty() || name.chars().count() > 48 || !a.valid() {
            return Err(io::Error::other("Invalid preset"));
        }
    }
    Ok(recipes)
}
fn edit(file: &Path, name: &str, value: Option<Adjustments>) -> io::Result<Recipes> {
    let dir = file
        .parent()
        .ok_or_else(|| io::Error::other("Invalid preset directory"))?;
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file.with_extension("lock"))?;
    lock.lock()?;
    let mut entries = read(file)?;
    match value {
        Some(v) => {
            if !v.valid() {
                return Err(io::Error::other("Invalid preset"));
            }
            if entries.contains_key(name) || entries.len() >= 128 {
                return Err(io::Error::other("Choose a new name or remove a preset"));
            }
            entries.insert(name.into(), v);
        }
        None => {
            entries.remove(name);
        }
    }
    let mut out = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut out, &entries)?;
    out.as_file().sync_all()?;
    out.persist(file)?;
    Ok(entries)
}

#[derive(Default)]
pub(super) struct Presets {
    pub(super) entries: Recipes,
    name: String,
    error: String,
}
impl Presets {
    pub(super) fn load() -> Self {
        let mut p = Self::default();
        if let Some(file) = path_list::config_path("presets.json") {
            p.receive(read(&file))
        }
        p
    }
    fn receive(&mut self, result: io::Result<Recipes>) {
        match result {
            Ok(entries) => {
                self.error.clear();
                self.entries = entries;
                self.name.clear()
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, values: Adjustments) -> Option<Adjustments> {
        let mut selected = None;
        ui.separator();
        ui.strong(tr("My presets"));
        let mut change = None;
        egui::ScrollArea::vertical()
            .max_height(132.)
            .show(ui, |ui| {
                for (name, preset) in &self.entries {
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [151., 30.],
                                ActionButton::row(Glyph::Color, name).active(values == *preset),
                            )
                            .on_hover_text(name)
                            .clicked()
                        {
                            selected = Some(*preset);
                            ui.close();
                        }
                        if ui
                            .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                            .clicked()
                        {
                            change = Some((name.clone(), None));
                        }
                    });
                }
            });
        ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .char_limit(48)
                .desired_width(182.)
                .hint_text(tr("Preset name")),
        );
        let name = self.name.trim();
        if ui
            .add_enabled(
                !name.is_empty()
                    && !self.entries.contains_key(name)
                    && values != Adjustments::default(),
                ActionButton::new(Glyph::Save, "Save preset"),
            )
            .clicked()
        {
            change = Some((name.to_owned(), Some(values)));
        }
        if let Some((name, value)) = change
            && let Some(file) = path_list::config_path("presets.json")
        {
            self.receive(edit(&file, &name, value));
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        selected
    }
}
#[test]
fn presets_persist_merge_and_reject_invalid_values() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings/presets.json");
    let mut values = Adjustments {
        denoise: 36,
        saturation: -10,
        equalize: 48,
        mixer: serde_json::from_str(r#"{"monochrome":[20,60,20]}"#).unwrap(),
        ..Default::default()
    };
    values.levels.gamma = 132;
    values.curve.insert(120, 160);
    edit(&file, "Yaz akşamı", Some(values)).unwrap();
    edit(&file, "青", Some(values.greyscale())).unwrap();
    assert_eq!(read(&file).unwrap()["Yaz akşamı"], values);
    assert!(edit(&file, "青", Some(values)).is_err());
    edit(&file, "青", None).unwrap();
    assert_eq!(read(&file).unwrap().len(), 1);
    let mut invalid = values;
    invalid.levels.white = 1;
    assert!(edit(&file, "Invalid levels", Some(invalid)).is_err());
    let mut invalid = values;
    invalid.equalize = 101;
    assert!(edit(&file, "Invalid equalization", Some(invalid)).is_err());
    assert_eq!(read(&file).unwrap()["Yaz akşamı"], values);
    for json in [
        r#"{"broken":{"denoise":840}}"#,
        r#"{"broken":{"equalize":101}}"#,
        r#"{"broken":{"mixer":{"monochrome":[10,20,-201]}}}"#,
    ] {
        fs::write(&file, json).unwrap();
        assert!(read(&file).is_err());
    }
}
