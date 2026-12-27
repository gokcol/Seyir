//! Session-only navigation. Only move the history cursor after the edit guard.
use super::*;
#[derive(Default)]
pub(super) struct Trail {
    entries: Vec<PathBuf>,
    cursor: usize,
}
impl Trail {
    pub(super) fn record(&mut self, path: &Path) {
        if self.entries.get(self.cursor).is_some_and(|p| p == path) {
            return;
        }
        self.entries.truncate(self.cursor + 1);
        if self.entries.len() == 256 {
            self.entries.remove(0);
        }
        self.entries.push(path.to_owned());
        self.cursor = self.entries.len() - 1;
    }
    pub(super) fn adjacent(&self, forward: bool) -> Option<&Path> {
        self.index(forward).map(|i| self.entries[i].as_path())
    }

    // Apply only after the unsaved-edits and folder-access prompts have succeeded.
    pub(super) fn follow(&mut self, forward: bool, target: &Path) {
        if let Some(i) = self.index(forward)
            && self.entries[i] == target
        {
            self.cursor = i;
        }
    }

    fn index(&self, forward: bool) -> Option<usize> {
        if forward {
            (self.cursor + 1 < self.entries.len()).then_some(self.cursor + 1)
        } else {
            self.cursor.checked_sub(1)
        }
    }
}

const DISPLAY_FILE: &str = "display.json";

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Appearance {
    #[serde(default)]
    pub viewing: crate::canvas::Preferences,
    pub smooth: bool,
    pub ambient: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_folder: Option<PathBuf>,
}

impl Appearance {
    pub(super) fn save(&self) -> std::io::Result<()> {
        remember::save(DISPLAY_FILE, self)
    }
}
#[derive(Default)]
pub(super) struct Extras {
    pub folders: folder_memory::Memory,
    pub notice: Option<(u64, Instant)>,
    pub draft: Option<PathBuf>,
    pub resume: Option<culling::Bookmark>,
    pub trail: Trail,
    pub appearance: Appearance,
    pub file_bytes: Option<u64>,
    pub tint: Option<Color32>,
    pub last_destination: Option<PathBuf>,
    pub export: Option<(Size, output::Sharing, output::Format)>,
    pub pending_export: Option<(Size, output::Sharing)>,
}
impl Extras {
    pub(super) fn load() -> Self {
        Self {
            folders: folder_memory::Memory::load(),
            draft: collage::recovery::latest(),
            resume: remember::load("review-position.json"),
            appearance: remember::load(DISPLAY_FILE).unwrap_or_default(),
            ..Self::default()
        }
    }
}
pub(super) fn tint(pixels: &RgbaImage) -> Color32 {
    let mut sums = [0u64; 3];
    let mut n = 0;
    for p in pixels.pixels().step_by((pixels.len() / 4096).max(1)) {
        for (c, sum) in sums.iter_mut().enumerate() {
            *sum += u64::from(p[c]) * u64::from(p[3]);
        }
        n += u64::from(p[3]);
    }
    let [r, g, b] = sums.map(|v| (v / n.max(1)) as u8);
    Color32::from_rgb(r, g, b)
}
impl Viewer {
    pub(super) fn edit_folder(&self) -> PathBuf {
        // Resolving the system Pictures folder may involve a shell lookup.
        // The Settings preview runs every frame, including during scrolling.
        static DEFAULT: std::sync::LazyLock<PathBuf> =
            std::sync::LazyLock::new(super::edit_project::default_folder);
        self.extras
            .appearance
            .edit_folder
            .clone()
            .unwrap_or_else(|| DEFAULT.clone())
    }

    // The native picker completes outside the Settings frame. Save here so
    // choosing a folder never depends on changing another display preference.
    pub(super) fn set_edit_folder(&mut self, folder: Option<PathBuf>) {
        if self.extras.appearance.edit_folder == folder {
            return;
        }
        let updated = Appearance {
            edit_folder: folder,
            ..self.extras.appearance
        };
        match updated.save() {
            Ok(()) => self.extras.appearance = updated,
            Err(error) => self.report(Err(format!("Could not save settings: {error}"))),
        }
    }

    pub(super) fn edit_folder_settings(&mut self, ui: &mut egui::Ui) {
        ui.strong(tr("Default edit folder"));
        ui.weak(tr(super::edit_project::WARNING));
        ui.add(
            egui::Label::new(RichText::new(self.edit_folder().display().to_string()).small())
                .selectable(true)
                .wrap(),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.picker.is_none(),
                    ActionButton::new(Glyph::Folder, "Choose edit folder…"),
                )
                .clicked()
            {
                self.pick(PickKind::EditFolder);
            }
            if ui
                .add_enabled(
                    self.picker.is_none() && self.extras.appearance.edit_folder.is_some(),
                    ActionButton::new(Glyph::Refresh, "Use default folder"),
                )
                .clicked()
            {
                self.set_edit_folder(None);
            }
        });
    }

    pub(super) fn can_travel(&self, forward: bool) -> bool {
        !self.browse.private
            && self.slideshow.is_none()
            && self.tools.grid.is_none()
            && !self.loading
            && self.extras.trail.index(forward).is_some()
    }
    pub(super) fn travel(&mut self, forward: bool) {
        if self.can_travel(forward) && !self.guard_edits(Destination::Travel(forward)) {
            self.finish_travel(forward);
        }
    }
    pub(super) fn finish_travel(&mut self, forward: bool) {
        let t = &mut self.extras.trail;
        let Some(index) = t.index(forward) else {
            return;
        };
        let path = t.entries[index].clone();
        t.cursor = index;
        self.end_review();
        if path.is_dir() || crate::archive::is_archive(&path) {
            self.load_folder(path);
        } else {
            self.load_file(path, self.browse_transition, forward);
        }
    }
    pub(super) fn quick_export(&mut self) {
        if let Some((size, sharing, format)) = self.extras.export
            && let Some(image) = self.output_image()
        {
            self.export_dialog(
                image,
                size,
                sharing,
                match format {
                    output::Format::Png => "png",
                    output::Format::Jpeg => "jpg",
                    output::Format::WebP => "webp",
                },
                self.extras
                    .last_destination
                    .clone()
                    .filter(|p| p.is_dir())
                    .as_deref(),
            );
        } else {
            self.open_export(ExportKind::SaveAs);
        }
    }
    pub(super) fn finish_recipe(&mut self, saved: Option<&PathBuf>) {
        if let Some((size, sharing)) = self.extras.pending_export.take()
            && let Some(format) = saved.and_then(|p| output::Format::from_path(p))
        {
            self.extras.export = Some((size, sharing, format));
            self.extras.last_destination = saved.and_then(|p| p.parent()).map(Path::to_owned);
        }
    }
    pub(super) fn stage_color(&self, ctx: &egui::Context) -> Color32 {
        let base = crate::theme::canvas(ctx);
        if self.extras.appearance.ambient
            && let Some(color) = self.extras.tint
            && (self.picture.is_some() || self.transition.is_some())
        {
            return base.lerp_to_gamma(color, 0.16);
        }
        base
    }
}

impl Viewer {
    // The timed notice already includes Undo and, when available, Re-edit Areas.
    pub(super) fn notify_edit(&mut self) {
        self.clear_status();
        self.browse.note = None;
        self.extras.notice = Some((self.image_request, Instant::now()));
    }

    pub(super) fn edit_notice(&mut self, ctx: &egui::Context) {
        use super::panel_ui::{ActionButton, Glyph};
        let Some((request, start)) = self.extras.notice else {
            return;
        };
        let life = Duration::from_secs(3);
        if request != self.image_request
            || self.image_dialog_open()
            || !self.can_transform_image()
            || !self.edit_history.can_undo()
            || start.elapsed() >= life
        {
            self.extras.notice = None;
            return;
        }
        let remaining = life.saturating_sub(start.elapsed());
        let smooth = crate::theme::smooth(ctx);
        let fade = Duration::from_millis(160);
        if smooth && remaining <= fade {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(if smooth { remaining - fade } else { remaining });
        }
        egui::Area::new("edit-notice".into())
            .fade_in(smooth)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0., -80.))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                if smooth {
                    ui.multiply_opacity((remaining.as_secs_f32() / fade.as_secs_f32()).min(1.));
                }
                ui.set_max_width((ctx.content_rect().width() - 40.).clamp(160., 640.));
                crate::theme::floating(ctx).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Image edit applied."));
                        if self.can_reedit()
                            && ui
                                .add(ActionButton::new(Glyph::Crop, "Re-edit Adjustments…"))
                                .clicked()
                        {
                            self.reedit(ctx);
                        }
                        if self.can_save_project()
                            && ui
                                .add(
                                    ActionButton::new(Glyph::Save, edit_project::SAVE).active(true),
                                )
                                .on_hover_text(tr(edit_project::WARNING))
                                .clicked()
                        {
                            self.pick(PickKind::EditSave);
                        }
                        if ui.add(ActionButton::new(Glyph::Undo, tr("Undo"))).clicked() {
                            self.step_edit_history(false);
                        }
                    });
                });
            });
    }
}

#[test]
fn trail_discards_the_forward_branch_and_limits_memory() {
    let mut trail = Trail::default();
    for n in 0..300 {
        trail.record(Path::new(&format!("{n}.png")));
    }
    assert_eq!(trail.entries.len(), 256);
    assert_eq!(trail.entries[0], Path::new("44.png"));
    trail.cursor = trail.index(false).unwrap();
    assert_eq!(trail.index(true), Some(255));
    trail.record(Path::new("different.png"));
    trail.record(Path::new("different.png"));
    assert_eq!(trail.index(true), None);
    assert_eq!(trail.entries.len(), 256);
}
#[test]
fn ambient_color_ignores_hidden_pixels() {
    let mut img = RgbaImage::from_pixel(2, 1, image::Rgba([255, 22, 33, 0]));
    img[(0, 0)] = image::Rgba([12, 90, 140, 180]);
    assert_eq!(tint(&img), Color32::from_rgb(12, 90, 140));
}

#[test]
fn edit_folder_round_trips_alongside_legacy_display_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join(DISPLAY_FILE);
    std::fs::write(&settings, r#"{"ambient":true,"smooth":true}"#).unwrap();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(egui::Context::default()),
        OpenQueue::default(),
    );
    v.extras.appearance = remember::read(&settings).unwrap();
    let default = super::edit_project::default_folder();
    assert_eq!(v.edit_folder(), default);
    let custom = dir.path().join("Voyage – İstanbul");
    v.set_edit_folder(Some(custom.clone()));
    // Tests use a temporary settings file instead of the user's profile.
    remember::write(&settings, &v.extras.appearance).unwrap();
    let mut restored: Appearance = remember::read(&settings).unwrap();
    assert!(restored.ambient && restored.smooth);
    assert_eq!(restored.edit_folder.as_ref(), Some(&custom));
    restored.viewing.details = true;
    remember::write(&settings, &restored).unwrap();
    v.extras.appearance = remember::read(&settings).unwrap();
    assert_eq!(v.edit_folder(), custom);
    v.set_edit_folder(None);
    remember::write(&settings, &v.extras.appearance).unwrap();
    v.extras.appearance = remember::read(&settings).unwrap();
    assert_eq!(v.edit_folder(), default);
    assert!(v.extras.appearance.edit_folder.is_none());
    assert!(v.extras.appearance.viewing.details);
    assert!(
        !custom.exists(),
        "choosing the location must not create a project"
    );
}

#[test]
fn compact_settings_show_and_reset_the_custom_edit_folder_in_both_themes() {
    use crate::crop::command_position;
    use egui::{Event, Pos2, Rect, vec2};
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("Photo projects");
    for mode in [egui::Theme::Dark, egui::Theme::Light] {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        ctx.enable_accesskit();
        ctx.set_theme(mode);
        v.settings_open = true;
        v.set_edit_folder(Some(custom.clone()));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let draw = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| v.settings(ctx),
            )
        };
        draw(&mut v, vec![]);
        draw(&mut v, vec![]);
        let out = draw(&mut v, vec![]);
        assert!(out.shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == custom.to_string_lossy())
        ));
        let choose = command_position(&out, tr("Choose edit folder…")).unwrap();
        let reset = command_position(&out, tr("Use default folder")).unwrap();
        let done = command_position(&out, tr("Done")).unwrap();
        assert!(screen.contains(done) && choose.y < done.y && reset.y < done.y);
        draw(&mut v, vec![Event::PointerMoved(reset)]);
        for pressed in [true, false] {
            draw(
                &mut v,
                vec![Event::PointerButton {
                    pos: reset,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(v.settings_open && v.picker.is_none());
        assert!(v.extras.appearance.edit_folder.is_none());
        assert_eq!(v.edit_folder(), super::edit_project::default_folder());
    }
}
