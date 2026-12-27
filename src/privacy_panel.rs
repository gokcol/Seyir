//! A single review flow for the inspector, filmstrip, browser and Quick Grid.
use super::{
    ActionButton, Glyph, ImageMetadata, PickKind, TransitionStyle, Viewer, egui, panel_ui,
    path_name, tr,
};
use crate::{
    metadata::{
        fields::Key,
        privacy::{self, Change, Preview},
    },
    theme,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
};

#[path = "metadata_form.rs"]
mod form;
#[cfg(test)]
#[path = "metadata_form_tests.rs"]
mod form_tests;

const TITLE: &str = "Metadata & Privacy";
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Edit,
    Shift,
    Location,
    Personal,
    All,
}
impl Mode {
    const LIST: [Self; 5] = [
        Self::Edit,
        Self::Shift,
        Self::Location,
        Self::Personal,
        Self::All,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Edit => "Edit Metadata",
            Self::Shift => "Shift capture time",
            Self::Location => "Remove Location",
            Self::Personal => "Remove Personal Information",
            Self::All => "Remove All Metadata",
        }
    }
    fn icon(self) -> Glyph {
        match self {
            Self::Edit => Glyph::Rename,
            Self::Shift => Glyph::Swap,
            Self::Location => Glyph::Pin,
            Self::Personal => Glyph::Lock(true),
            Self::All => Glyph::Trash,
        }
    }
    fn help(self) -> &'static str {
        match self {
            Self::Edit => "Select fields to change. Leave a selected field blank to clear it.",
            Self::Shift => {
                "Move each photo’s date and time by the same amount. Photos without a capture time are skipped."
            }
            Self::Location => {
                "Removes GPS and location tags. Places mentioned in captions or shown in the photo remain."
            }
            Self::Personal => {
                "Removes location, author, identifiers, comments, XMP and IPTC. Keeps capture time and basic camera settings."
            }
            Self::All => {
                "Removes embedded metadata, including capture time and tags. Keep orientation and color to preserve appearance."
            }
        }
    }
}
pub(super) fn properties(ui: &mut egui::Ui, info: &ImageMetadata, enabled: bool) -> Option<Mode> {
    ui.strong(tr(TITLE));
    if let Some(note) = &info.edit_note {
        ui.small(tr(note));
    }
    let mut open = None;
    if !matches!(
        info.format.to_lowercase().as_str(),
        "jpeg" | "jpg" | "png" | "webp"
    ) || info.byte_len > crate::metadata::MAX_EDIT_FILE_BYTES
        || info
            .edit_note
            .as_deref()
            .is_some_and(|s| s.starts_with("Read-only archive"))
    {
        return None;
    }
    ui.add_enabled_ui(enabled, |ui| {
        for mode in Mode::LIST {
            if mode == Mode::Edit && !info.can_sync() {
                continue;
            }
            if ui
                .add(ActionButton::row(mode.icon(), tr(mode.name())))
                .on_hover_text(tr(if mode == Mode::Edit {
                    "Leave a field blank to clear it."
                } else {
                    mode.help()
                }))
                .clicked()
            {
                open = Some(mode);
            }
        }
    });
    open
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Page {
    Options,
    Review,
    Confirm,
    Done,
    Discard,
}
struct Item {
    path: PathBuf,
    result: Result<Preview, String>,
    saved: Option<PathBuf>,
}
#[derive(Default)]
struct Shift {
    earlier: bool,
    parts: [u32; 4],
}
impl Shift {
    fn seconds(&self) -> i64 {
        let [days, hours, minutes, seconds] = self.parts.map(i64::from);
        let delta = ((days * 24 + hours) * 60 + minutes) * 60 + seconds;
        if self.earlier { -delta } else { delta }
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.earlier, true, format!("−  {}", tr("Earlier")));
            ui.selectable_value(&mut self.earlier, false, format!("+  {}", tr("Later")));
        });
        ui.add_space(6.);
        ui.columns(4, |cols| {
            for ((ui, value), (unit, max)) in cols.iter_mut().zip(&mut self.parts).zip([
                ("Days", 9999),
                ("Hours", 23),
                ("Minutes", 59),
                ("Seconds", 59),
            ]) {
                let label = ui.add(egui::Label::new(egui::RichText::new(tr(unit)).small()).wrap());
                ui.add_sized(
                    [ui.available_width(), 28.],
                    egui::DragValue::new(value).range(0..=max),
                )
                .labelled_by(label.id);
            }
        });
    }
}
struct Task {
    rx: mpsc::Receiver<Vec<Item>>,
    cancel: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    writing: bool,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
pub(super) struct Dialog {
    paths: Vec<PathBuf>,
    viewed: Option<ImageMetadata>,
    form: form::Form,
    mode: Mode,
    shift: Shift,
    photo: usize,
    changes_only: bool,
    orientation: bool,
    profile: bool,
    page: Page,
    task: Option<Task>,
    rows: Vec<Item>,
    update: bool,
    error: Option<String>,
    cancelled: bool,
    quit_on_discard: bool,
}
impl Dialog {
    fn new(paths: Vec<PathBuf>, viewed: Option<ImageMetadata>, mode: Mode) -> Self {
        let form = form::Form::new(viewed.as_ref());
        Self {
            paths,
            viewed,
            form,
            mode,
            shift: Shift::default(),
            photo: 0,
            changes_only: false,
            orientation: true,
            profile: true,
            page: Page::Options,
            task: None,
            rows: Vec::new(),
            update: false,
            error: None,
            cancelled: false,
            quit_on_discard: false,
        }
    }
    fn change(&self) -> Change {
        match self.mode {
            Mode::Edit => Change::Sync(self.form.edits()),
            Mode::Shift => Change::Shift(self.shift.seconds()),
            Mode::Location => Change::Location,
            Mode::Personal => Change::Personal,
            Mode::All => Change::All {
                orientation: self.orientation,
                profile: self.profile,
            },
        }
    }
    fn start(&mut self, ctx: &egui::Context, writing: bool, folder: Option<PathBuf>) {
        if self.task.is_some() || (writing && self.rows.len() != self.paths.len()) {
            return;
        }
        let change = Arc::new(self.change());
        let rules = self.form.rules;
        let paths = self.paths.clone();
        let viewed = self.viewed.clone();
        let mut rows = std::mem::take(&mut self.rows);
        if !writing {
            rows.clear();
        }
        self.error = None;
        self.cancelled = false;
        let (tx, rx) = mpsc::channel();
        let task = Task {
            rx,
            cancel: Default::default(),
            count: Default::default(),
            writing,
        };
        let (count, cancel, ctx) = (task.count.clone(), task.cancel.clone(), ctx.clone());
        self.task = Some(task);
        std::thread::spawn(move || {
            for (i, path) in paths.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if writing {
                    let row = &mut rows[i];
                    if let Ok(p) = &row.result
                        && p.summary.changed()
                    {
                        match p.save(folder.as_deref()) {
                            Ok(dest) => row.saved = Some(dest),
                            Err(message) => row.result = Err(message),
                        }
                    }
                } else {
                    let result = privacy::preview_with_rules(
                        &path,
                        Arc::clone(&change),
                        viewed.as_ref(),
                        rules,
                    );
                    rows.push(Item {
                        path,
                        result,
                        saved: None,
                    });
                }
                count.store(i + 1, Ordering::Relaxed);
                if i % 16 == 0 {
                    ctx.request_repaint();
                }
            }
            let _ = tx.send(rows);
            ctx.request_repaint();
        });
    }
    pub(super) fn save_copies(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.page == Page::Review && !self.update && self.rows.len() == self.paths.len() {
            self.start(ctx, true, Some(path));
        }
    }
    fn poll(&mut self) -> bool {
        let Some(task) = &self.task else { return false };
        let writing = task.writing;
        match task.rx.try_recv() {
            Ok(rows) => {
                self.cancelled = task.cancel.load(Ordering::Relaxed);
                self.rows = rows;
                self.page = if writing {
                    Page::Done
                } else if self.cancelled {
                    self.rows.clear();
                    Page::Options
                } else {
                    self.photo = self
                        .rows
                        .iter()
                        .position(|r| r.result.as_ref().is_ok_and(|p| p.summary.changed()))
                        .unwrap_or(0);
                    Page::Review
                };
            }
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Could not finish processing the files.".to_owned());
                self.page = if writing { Page::Done } else { Page::Options };
            }
        }
        self.task = None;
        writing
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        let can_edit = self.viewed.as_ref().is_none_or(ImageMetadata::can_sync);
        egui::ComboBox::from_id_salt("privacy-action")
            .width(ui.available_width())
            .selected_text(tr(self.mode.name()))
            .show_ui(ui, |ui| {
                for mode in Mode::LIST {
                    if can_edit || mode != Mode::Edit {
                        ui.selectable_value(&mut self.mode, mode, tr(mode.name()));
                    }
                }
            });
        ui.add_space(5.);
        if self.mode == Mode::Edit {
            self.form.tabs(ui);
            self.form.status(ui);
        }
    }
    fn options(&mut self, ui: &mut egui::Ui) {
        if self.mode != Mode::Edit {
            crate::i18n::paragraph(ui, self.mode.help(), true);
        }
        if self.mode == Mode::All {
            ui.checkbox(&mut self.orientation, tr("Keep orientation"));
            ui.checkbox(&mut self.profile, tr("Keep color profile"));
        }
        if self.mode == Mode::Shift {
            self.shift.controls(ui);
        }
        if self.mode == Mode::Edit {
            ui.add_space(5.);
            self.form.body(ui);
        }
    }
    fn update_label(&self) -> &'static str {
        if self.paths.len() > 1 {
            "Update Originals"
        } else {
            "Update Original"
        }
    }
    fn contents(&mut self, ui: &mut egui::Ui) {
        let page = self.page;
        let update = self.update_label();
        let top = ui.cursor().min.y;
        if self.page == Page::Options {
            self.controls(ui);
        }
        let controls = ui.cursor().min.y - top;
        let max = (ui.ctx().content_rect().height()
            - controls
            - if page == Page::Review { 225. } else { 188. })
        .max(45.);
        egui::ScrollArea::vertical()
            .id_salt(("metadata-options", page as u8,self.mode as u8,self.form.scroll_id()))
            .auto_shrink([false, true])
            .max_height(max)
            .min_scrolled_height(max)
            .show(ui, |ui| {
                match page {
                    Page::Options => {
                        self.options(ui);
                        ui.add_space(6.);
                        crate::i18n::paragraph(
                            ui,
                            "Uses the file on disk. Image pixels are not re-encoded.",
                            true,
                        );

                    }
                    Page::Review | Page::Done => self.summary(ui),
                    Page::Confirm => {
                        ui.strong(format!("{} · {}", tr(update), self.changed().count()));
                        crate::i18n::paragraph(
                            ui,
                            "This overwrites the original files. Metadata changes cannot be undone.",
                            false,
                        );
                    }
                    Page::Discard => { ui.label(tr("Discard changes?")); }
                }
                if let Some(e) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color,tr(e));
                }
            });
    }
    fn changed(&self) -> impl Iterator<Item = &Preview> {
        self.rows
            .iter()
            .filter_map(|r| r.result.as_ref().ok())
            .filter(|p| p.summary.changed())
    }
    fn status(&self, item: &Item) -> &'static str {
        match &item.result {
            Err(_) => "Failed",
            Ok(p) if p.summary.changed() => "Changes",
            Ok(_) if self.mode == Mode::Shift => "No capture time",
            Ok(_) => "No changes",
        }
    }
    fn review(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(self.mode.name()));
            if self.mode == Mode::Edit {
                self.form.rule_summary(ui);
            }
            if self.mode == Mode::All {
                if self.orientation {
                    ui.small(format!("✓ {}", tr("Keep orientation")));
                }
                if self.profile {
                    ui.small(format!("✓ {}", tr("Keep color profile")));
                }
            }
        });
        if self.rows.len() > 1 {
            ui.add_space(4.);
            ui.horizontal(|ui| {
                let prev = ActionButton::new(Glyph::Previous, "Previous image").compact(true);
                let next = ActionButton::new(Glyph::Next, "Next image").compact(true);
                if ui.add_enabled(self.photo > 0, prev).clicked() {
                    self.photo -= 1;
                }
                let width = ui.available_width() - next.width(ui) - ui.spacing().item_spacing.x;
                let row = &self.rows[self.photo];
                let selected = format!(
                    "{} / {}   ·   {}",
                    self.photo + 1,
                    self.rows.len(),
                    path_name(&row.path)
                );
                egui::ComboBox::from_id_salt("privacy-photo")
                    .width(width)
                    .truncate()
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        let height = ui.spacing().interact_size.y;
                        egui::ScrollArea::vertical().max_height(180.).show_rows(
                            ui,
                            height,
                            self.rows.len(),
                            |ui, range| {
                                for i in range {
                                    let row = &self.rows[i];
                                    let name = format!(
                                        "{}   ·   {}",
                                        tr(self.status(row)),
                                        path_name(&row.path)
                                    );
                                    if ui
                                        .add_sized(
                                            [width - 15., height],
                                            egui::Button::selectable(i == self.photo, name)
                                                .truncate(),
                                        )
                                        .on_hover_text(row.path.display().to_string())
                                        .clicked()
                                    {
                                        self.photo = i;
                                        ui.close();
                                    }
                                }
                            },
                        );
                    })
                    .response
                    .on_hover_text(self.rows[self.photo].path.display().to_string());
                if ui
                    .add_enabled(self.photo + 1 < self.rows.len(), next)
                    .clicked()
                {
                    self.photo += 1;
                }
            });
        }
        let Some(row) = self.rows.get(self.photo) else {
            return;
        };
        ui.add_space(4.);
        let p = match &row.result {
            Ok(p) => p,
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, tr(e));
                return;
            }
        };
        let fields = p.fields.as_deref().unwrap_or_default();
        let changed = fields.iter().any(privacy::Field::changed);
        let status = self.status(row);
        ui.horizontal_wrapped(|ui| {
            if !p.summary.changed() {
                ui.weak(tr(status));
            } else {
                ui.small(
                    p.summary
                        .labels()
                        .iter()
                        .map(|s| tr(s))
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
            }
            if changed && fields.iter().any(|f| !f.changed()) {
                ui.checkbox(&mut self.changes_only, tr("Changes only"));
            }
        });
        if p.fields.is_none() {
            ui.weak(tr("Preview unavailable"));
        }
        if fields.is_empty() {
            return;
        }
        ui.add_space(6.);
        ui.columns(2, |cols| {
            for (col, label) in cols.iter_mut().zip(["Before", "After"]) {
                let v = col.visuals();
                let (fill, ink) = if label == "After" {
                    theme::selected_tool_colors(
                        v.panel_fill,
                        v.selection.stroke.color,
                        v.text_color(),
                    )
                } else {
                    (v.faint_bg_color, v.text_color())
                };
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(7)
                    .inner_margin(7)
                    .show(col, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.colored_label(ink, egui::RichText::new(tr(label)).strong());
                    });
            }
        });
        for f in fields {
            if self.changes_only && changed && !f.changed() {
                continue;
            }
            let mut label = tr(&f.label).to_owned();
            if !f.source.is_empty() {
                label += " · ";
                label += f.source;
            }
            ui.add_space(4.);
            ui.label(egui::RichText::new(label).small().weak());
            ui.columns(2, |cols| {
                for (i, value) in [&f.before, &f.after].into_iter().enumerate() {
                    let col = &mut cols[i];
                    let text = match value {
                        Some(privacy::Value::Text(s)) => {
                            let display = [Key::Orientation, Key::Flash, Key::Balance, Key::Rating]
                                .into_iter()
                                .find(|key| key.label() == f.label)
                                .map(|key| form::choice(key, s))
                                .unwrap_or_else(|| {
                                    super::photo_fields::display_value(&f.label, s).into_owned()
                                });
                            egui::RichText::new(display)
                        }
                        Some(privacy::Value::Embedded) => egui::RichText::new(tr("Embedded")),
                        None if i == 1 => egui::RichText::new(tr("Removed")).italics(),
                        None => egui::RichText::new("—").weak(),
                    };
                    let text = if f.changed() && i == 1 {
                        text.strong().color(col.visuals().selection.stroke.color)
                    } else {
                        text
                    };
                    col.add(egui::Label::new(text).wrap().selectable(true));
                }
            });
            ui.separator();
        }
    }
    fn summary(&mut self, ui: &mut egui::Ui) {
        let done = self.page == Page::Done;
        let n = self.rows.iter().filter(|r| r.saved.is_some()).count();
        let errors = self.rows.iter().filter(|r| r.result.is_err()).count();
        let total = self.changed().count();
        let processed = if done { n } else { total };
        ui.horizontal_wrapped(|ui| {
            for (key, n) in [
                (if done { "Saved" } else { "Changes" }, processed),
                ("Skipped", self.rows.len() - processed - errors),
                ("Failed", errors),
            ] {
                if n > 0 || key == "Saved" {
                    ui.strong(format!("{} · {n}", tr(key)));
                }
            }
        });
        if !done {
            self.review(ui);
            return;
        }
        if self.cancelled {
            ui.weak(tr("Cancelled"));
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("privacy-items")
            .max_height(192.)
            .min_scrolled_height(192.)
            .auto_shrink([false, true])
            .show_rows(ui, 43., self.rows.len(), |ui, range| {
                for i in range {
                    let row = &self.rows[i];
                    let p = row.saved.as_ref().unwrap_or(&row.path);
                    ui.add(egui::Label::new(egui::RichText::new(path_name(p)).strong()).truncate())
                        .on_hover_text(p.display().to_string());
                    let (text, ink) = match &row.result {
                        Err(e) => (tr(e).to_string(), ui.visuals().error_fg_color),
                        Ok(_) => (
                            tr(if row.saved.is_some() {
                                "Saved"
                            } else {
                                "Skipped"
                            })
                            .into(),
                            ui.visuals().text_color(),
                        ),
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(&text).small().color(ink)).truncate(),
                    )
                    .on_hover_text(&text);
                    ui.add_space(3.);
                }
            });
    }
}

impl Viewer {
    pub(super) fn open_privacy(
        &mut self,
        ctx: &egui::Context,
        paths: Vec<PathBuf>,
        viewed: Option<ImageMetadata>,
        mode: Mode,
    ) {
        if paths.is_empty() || self.info.saving || self.saving_image || self.privacy.is_some() {
            return;
        }
        self.stop_slideshow(ctx);
        let mut dialog = Dialog::new(paths, viewed, mode);
        dialog.form.private = self.browse.private;
        self.privacy = Some(Box::new(dialog));
    }
    fn after_privacy(&mut self, dialog: &Dialog) {
        let mut reload = false;
        let mut changed = false;
        for item in &dialog.rows {
            if item.saved.is_some() {
                changed = true;
                if dialog.update {
                    self.thumbnails.remove(&item.path);
                    reload |= Some(&item.path) == self.file.as_ref();
                }
            }
        }
        if reload {
            self.rebase_external();
            if ((dialog.mode == Mode::All && (!dialog.orientation || !dialog.profile))
                || (dialog.mode == Mode::Edit
                    && dialog.form.edits().contains_key(&Key::Orientation)))
                && !self.image_changed()
            {
                self.load_file(self.file.clone().unwrap(), TransitionStyle::Instant, true);
            } else {
                self.clear_info();
                self.read_info();
            }
        }
        if changed {
            self.refresh_folder();
        }
    }
    pub(super) fn show_privacy(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.privacy.take() else {
            return;
        };
        if dialog.poll() {
            if dialog.mode == Mode::Edit
                && dialog.rows.iter().any(|row| {
                    row.saved.is_some()
                        && row
                            .result
                            .as_ref()
                            .is_ok_and(|p| p.summary.labels().contains(&Key::Keywords.label()))
                })
            {
                dialog.form.remember_keywords(ctx);
            }
            self.after_privacy(&dialog);
        }
        let waiting = self.picker.is_some();
        // check_close cancelled the OS request while this modal owns the photo.
        // Only finish quitting after a safe exit, including any underlying image edits.
        let quit = !self.closing && ctx.input(|i| i.viewport().close_requested());
        let mut pick = false;
        let mut close = false;
        let mut dismiss = false;
        let modal = egui::Modal::new(egui::Id::new("metadata-privacy"))
            .frame(theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                if waiting {
                    ui.disable();
                }
                let width = if dialog.page == Page::Review {
                    564.
                } else {
                    432.
                };
                ui.set_width((ctx.content_rect().width() - 58.).clamp(235., width));
                let subtitle = if dialog.paths.len() == 1 {
                    path_name(&dialog.paths[0])
                } else {
                    crate::i18n::count_label(dialog.paths.len(), false)
                };
                panel_ui::dialog_title(ui, dialog.mode.icon(), TITLE, Some(&subtitle));
                ui.separator();
                if let Some(task) = &dialog.task {
                    let n = task.count.load(Ordering::Relaxed);
                    ui.label(tr(if task.writing {
                        "Saving metadata…"
                    } else {
                        "Preview changes"
                    }));
                    ui.add(
                        egui::ProgressBar::new(n as f32 / dialog.paths.len() as f32)
                            .text(format!("{n} / {}", dialog.paths.len())),
                    );
                    if ui
                        .add_enabled(
                            !task.cancel.load(Ordering::Relaxed),
                            ActionButton::new(Glyph::Close, "Cancel"),
                        )
                        .clicked()
                    {
                        task.cancel.store(true, Ordering::Relaxed);
                    }
                    return;
                }
                dialog.contents(ui);
                let page = dialog.page;
                let update = dialog.update_label();
                ui.separator();
                ui.horizontal_wrapped(|ui| match page {
                    Page::Options => {
                        let valid = if dialog.mode == Mode::Edit {
                            dialog.form.ready()
                        } else {
                            dialog.change().validate().is_ok()
                        };
                        if ui
                            .add_enabled(
                                valid,
                                ActionButton::new(Glyph::Eye, "Preview changes").active(true),
                            )
                            .clicked()
                        {
                            dialog.start(ctx, false, None);
                        }
                        dismiss = ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked();
                    }
                    Page::Review => {
                        let any = dialog.changed().next().is_some();
                        let clean = !self.image_changed() && !self.metadata_changed();
                        let writable = any
                            && dialog.changed().all(|p| {
                                p.writable && (self.file.as_ref() != Some(&p.path) || clean)
                            });
                        if ui
                            .add_enabled(
                                any,
                                ActionButton::new(Glyph::Copy, "Save as Copy").active(true),
                            )
                            .clicked()
                        {
                            dialog.update = false;
                            pick = true;
                        }
                        if ui
                            .add_enabled(writable, ActionButton::new(Glyph::Save, update))
                            .on_disabled_hover_text(tr(
                                "Save pending edits first. Read-only files require a copy.",
                            ))
                            .clicked()
                        {
                            dialog.page = Page::Confirm;
                        }
                        if ui.add(ActionButton::new(Glyph::Previous, "Back")).clicked() {
                            dialog.page = Page::Options;
                        }
                    }
                    Page::Confirm => {
                        if ui
                            .add(ActionButton::new(Glyph::Save, update).active(true))
                            .clicked()
                        {
                            dialog.update = true;
                            dialog.start(ctx, true, None);
                        }
                        if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                            dialog.page = Page::Review;
                        }
                    }
                    Page::Done => {
                        close = ui
                            .add(ActionButton::new(Glyph::Check, "Done").active(true))
                            .clicked();
                    }
                    Page::Discard => {
                        if ui
                            .add(ActionButton::new(Glyph::Previous, "Keep editing"))
                            .clicked()
                        {
                            dialog.page = Page::Options;
                        }
                        close = ui
                            .add(ActionButton::new(Glyph::Reject, "Discard"))
                            .clicked();
                    }
                });
            });
        if !waiting && !pick && !close && (modal.should_close() || dismiss || quit) {
            if let Some(task) = &dialog.task {
                // Stop between files. Keep the dialog until the worker reports
                // its outcome, including any files already saved.
                if quit || !modal.backdrop_response.clicked() {
                    task.cancel.store(true, Ordering::Relaxed);
                }
            } else {
                match dialog.page {
                    Page::Discard => dialog.page = Page::Options,
                    Page::Confirm => dialog.page = Page::Review,
                    Page::Options | Page::Review
                        if !dialog.form.edits().is_empty() || dialog.shift.seconds() != 0 =>
                    {
                        dialog.quit_on_discard = quit;
                        dialog.page = Page::Discard;
                    }
                    _ => close = true,
                }
            }
        }
        if !close {
            if dialog.page != Page::Discard {
                dialog.quit_on_discard = false;
            }
            self.privacy = Some(dialog);
        } else if (quit || dialog.quit_on_discard) && !self.guard_edits(super::Destination::Close) {
            self.closing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if pick {
            self.pick(PickKind::PrivacyCopies);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{self, EditableMetadata};
    use std::{
        fs,
        time::{Duration, Instant},
    };

    fn finish(d: &mut Dialog, expected: Page) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while d.task.is_some() {
            assert!(Instant::now() < deadline);
            d.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(d.page == expected, "{:?}", d.error);
    }

    #[test]
    fn long_text_in_review_wraps_in_separate_columns_and_keeps_actions_visible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.jpg");
        image::RgbImage::new(20, 13).save(&path).unwrap();
        let info = metadata::read(&path).unwrap();
        let before = "Tree & sky, 夏 ".repeat(100);
        let after = "Unbroken".repeat(150);
        let info = metadata::write(
            &path,
            &info,
            &EditableMetadata {
                description: before.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.open_privacy(&ctx, vec![path], Some(info), Mode::Edit);
        let d = viewer.privacy.as_mut().unwrap();
        d.form.draft.insert(Key::Description, after.clone());
        d.start(&ctx, false, None);
        finish(d, Page::Review);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(520., 500.));
        let mut frame = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| viewer.show_privacy(ctx),
            )
        };
        for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
            ctx.set_visuals(visuals);
            for _ in 0..3 {
                frame();
            }
            let out = frame();
            let bounds = |label: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            assert!(bounds(&before).right() <= bounds(&after).left());
            assert!(bounds(&after).right() < screen.right());
            for label in ["Save as Copy", "Update Original", "Back"] {
                assert!(screen.contains_rect(bounds(label)));
            }
        }
    }

    #[test]
    fn mixed_shift_batch_compares_each_photo_and_skips_missing_dates() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let paths = ["snap.jpg", "one.png", "two.png"].map(|name| dir.path().join(name));
        for (path, date) in paths
            .iter()
            .zip(["", "2024-03-01 00:01:00", "2025-01-01 00:00:01"])
        {
            image::RgbImage::new(20, 13).save(path).unwrap();
            if !date.is_empty() {
                let info = metadata::read(path).unwrap();
                metadata::write(
                    path,
                    &info,
                    &EditableMetadata {
                        taken: date.into(),
                        title: "Holiday".into(),
                        ..Default::default()
                    },
                )
                .unwrap();
            }
        }
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.open_privacy(&ctx, paths.to_vec(), None, Mode::Shift);
        let click = |v: &mut Viewer, label| {
            crate::viewer::image_edit::click_dialog(v, &ctx, Viewer::show_privacy, label);
        };
        click(&mut v, "Preview changes");
        let d = v.privacy.as_mut().unwrap();
        assert!(d.task.is_none());
        d.shift.parts = [0, 0, 1, 1];
        d.shift.earlier = true;
        assert_eq!(d.shift.seconds(), -61);
        click(&mut v, "Preview changes");
        let d = v.privacy.as_mut().unwrap();
        finish(d, Page::Review);
        assert_eq!(d.photo, 1);
        assert_eq!(d.changed().count(), 2);
        assert_eq!(d.status(&d.rows[0]), "No capture time");
        let expected = ["2024-02-29 23:59:59", "2024-12-31 23:59:00"];
        for (photo, after) in expected.iter().enumerate() {
            let frame = |v: &mut Viewer| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(810., 650.),
                        )),
                        ..Default::default()
                    },
                    |ctx| v.show_privacy(ctx),
                )
            };
            for _ in 0..3 {
                frame(&mut v);
            }
            let out = frame(&mut v);
            for key in ["Before", "After", after, "Holiday"] {
                assert!(
                    out.shapes.iter().any(
                        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == key)
                    ),
                    "{key}"
                );
            }
            if photo == 0 {
                click(&mut v, "Next image");
            }
        }
        let d = v.privacy.as_mut().unwrap();
        d.save_copies(&ctx, dir.path().into());
        finish(d, Page::Done);
        assert!(d.rows[0].saved.is_none());
        for (row, after) in d.rows[1..].iter().zip(expected) {
            assert_eq!(
                metadata::read(row.saved.as_ref().unwrap())
                    .unwrap()
                    .editable
                    .unwrap()
                    .taken,
                after
            );
            assert_ne!(
                metadata::read(&row.path).unwrap().editable.unwrap().taken,
                after
            );
        }
    }

    #[test]
    fn mixed_batch_preview_back_copy_and_partial_update() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let photos = (0..12)
            .map(|n| {
                let file = dir.path().join(format!("photo{n}.png"));
                image::RgbImage::new(20, 13).save(&file).unwrap();
                let info = metadata::read(&file).unwrap();
                metadata::write(
                    &file,
                    &info,
                    &EditableMetadata {
                        title: format!("Photo {n}"),
                        author: "Jo".into(),
                        ..Default::default()
                    },
                )
                .unwrap();
                file
            })
            .collect::<Vec<_>>();
        let bad = dir.path().join("broken.png");
        fs::write(&bad, b"bad").unwrap();
        let mut paths = photos.clone();
        paths.push(bad.clone());
        let mut d = Dialog::new(paths.clone(), None, Mode::Location);
        d.start(&ctx, false, None);
        finish(&mut d, Page::Review);
        assert!(
            d.rows
                .iter()
                .take(12)
                .all(|r| !r.result.as_ref().unwrap().summary.changed())
        );
        assert!(d.rows[12].result.is_err());
        d.page = Page::Options;
        d.mode = Mode::Edit;
        d.form.selected.insert(Key::Author);
        d.form.draft.insert(Key::Title, "must not change".into());
        d.start(&ctx, false, None);
        finish(&mut d, Page::Review);
        assert_eq!(d.rows.len(), paths.len());
        d.save_copies(&ctx, dir.path().into());
        finish(&mut d, Page::Done);
        for (i, item) in d.rows.iter().take(12).enumerate() {
            let fields = metadata::read(item.saved.as_ref().unwrap())
                .unwrap()
                .editable
                .unwrap();
            assert_eq!(fields.title, format!("Photo {i}"));
            assert!(fields.author.is_empty());
            assert_eq!(
                metadata::read(&photos[i]).unwrap().editable.unwrap().author,
                "Jo"
            );
        }
        let mut d = Dialog::new(paths, None, Mode::Personal);
        d.start(&ctx, false, None);
        finish(&mut d, Page::Review);
        fs::write(&photos[1], b"external change").unwrap();
        d.update = true;
        d.start(&ctx, true, None);
        finish(&mut d, Page::Done);
        assert_eq!(d.rows.iter().filter(|r| r.saved.is_some()).count(), 11);
        assert_eq!(fs::read(&photos[1]).unwrap(), b"external change");
        assert_eq!(fs::read(bad).unwrap(), b"bad");
        assert_eq!(
            metadata::read(&photos[2]).unwrap().editable,
            Some(EditableMetadata::default())
        );
    }

    #[test]
    fn closing_or_escaping_a_metadata_draft_never_writes_or_loses_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.jpg");
        image::RgbImage::new(20, 13).save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let info = metadata::read(&path).unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.open_privacy(&ctx, vec![path.clone()], Some(info), Mode::Edit);
        v.privacy
            .as_mut()
            .unwrap()
            .form
            .draft
            .insert(Key::Title, "Keep this".into());
        let frame = |v: &mut Viewer, input| {
            ctx.run(input, |ctx| {
                v.check_close(ctx);
                v.show_privacy(ctx);
            })
        };
        frame(&mut v, Default::default());
        let mut close = egui::RawInput::default();
        close
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let response = frame(&mut v, close);
        assert!(
            response.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        let d = v.privacy.as_ref().unwrap();
        assert_eq!(d.form.draft[&Key::Title], "Keep this");
        assert!(!v.closing && d.task.is_none());
        assert!(d.page == Page::Discard && d.quit_on_discard);
        // Esc at the confirmation is Keep editing, never Discard.
        frame(
            &mut v,
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        assert!(v.privacy.as_ref().unwrap().page == Page::Options);
        assert!(!v.privacy.as_ref().unwrap().quit_on_discard);
        crate::viewer::image_edit::click_dialog(&mut v, &ctx, Viewer::show_privacy, "Close");
        assert!(v.privacy.as_ref().unwrap().page == Page::Discard);
        crate::viewer::image_edit::click_dialog(&mut v, &ctx, Viewer::show_privacy, "Keep editing");
        assert_eq!(
            v.privacy.as_ref().unwrap().form.draft[&Key::Title],
            "Keep this"
        );
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn metadata_edit_requires_changes_and_confirmation_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        image::RgbImage::new(20, 13).save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let info = metadata::read(&path).unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.open_privacy(&ctx, vec![path.clone()], Some(info), Mode::Edit);
        let click = |v: &mut Viewer, label| {
            crate::viewer::image_edit::click_dialog(v, &ctx, Viewer::show_privacy, label);
        };
        click(&mut v, "Preview changes");
        let d = v.privacy.as_mut().unwrap();
        assert!(d.task.is_none() && d.page == Page::Options);
        d.form.draft.insert(Key::Title, "Beach".into());
        click(&mut v, "Preview changes");
        finish(v.privacy.as_mut().unwrap(), Page::Review);
        click(&mut v, "Update Original");
        assert!(v.privacy.as_ref().unwrap().page == Page::Confirm);
        click(&mut v, "Cancel");
        assert!(v.privacy.as_ref().unwrap().page == Page::Review);
        click(&mut v, "Back");
        click(&mut v, "Cancel");
        assert!(v.privacy.as_ref().unwrap().page == Page::Discard);
        click(&mut v, "Keep editing");
        assert_eq!(v.privacy.as_ref().unwrap().form.draft[&Key::Title], "Beach");
        assert_eq!(fs::read(&path).unwrap(), original);
        click(&mut v, "Preview changes");
        finish(v.privacy.as_mut().unwrap(), Page::Review);
        click(&mut v, "Update Original");
        assert_eq!(fs::read(&path).unwrap(), original);
        click(&mut v, "Update Original");
        finish(v.privacy.as_mut().unwrap(), Page::Done);
        click(&mut v, "Done");
        assert!(v.privacy.is_none());
        assert_eq!(
            metadata::read(&path).unwrap().editable.unwrap().title,
            "Beach"
        );
    }

    #[test]
    fn single_file_form_prefills_and_tracks_only_edited_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        image::RgbImage::new(20, 13).save(&path).unwrap();
        let info = metadata::read(&path).unwrap();
        let info = metadata::write(
            &path,
            &info,
            &EditableMetadata {
                author: "Jo".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let mut d = Dialog::new(vec![path], Some(info), Mode::Edit);
        assert_eq!(d.form.draft[&Key::Author], "Jo");
        assert!(d.form.edits().is_empty());
        d.form
            .draft
            .insert(Key::Taken, "2025-12-01 12:20:11".into());
        assert_eq!(d.form.edits().len(), 1);
        d.form.draft.insert(Key::Author, String::new());
        assert_eq!(
            d.form.edits().get(&Key::Author).map(String::as_str),
            Some("")
        );
    }
}

#[cfg(test)]
#[test]
fn small_window_keeps_actions_visible_in_each_theme_and_language() {
    use crate::i18n::Language;
    let ctx = egui::Context::default();
    let mut viewer = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480., 360.));
    for &language in Language::ALL {
        language.activate();
        crate::theme::install_ui_font(&ctx, false);
        for dark in [false, true] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut dialog =
                Dialog::new(vec!["one.jpg".into(), "two.jpg".into()], None, Mode::Edit);
            dialog.form.selected.extend(Key::ALL);
            viewer.privacy = Some(Box::new(dialog));
            for (page, labels) in [
                (Page::Options, &["Preview changes", "Cancel"][..]),
                (
                    Page::Review,
                    &["Save as Copy", "Update Originals", "Back"][..],
                ),
                (Page::Confirm, &["Update Originals", "Cancel"][..]),
                (Page::Discard, &["Keep editing", "Discard"][..]),
                (Page::Done, &["Done"][..]),
            ] {
                viewer.privacy.as_mut().unwrap().page = page;
                let mut frame = || {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| viewer.show_privacy(ctx),
                    )
                };
                for _ in 0..3 {
                    frame();
                }
                let out = frame();
                for label in labels {
                    let bounds = out
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) if t.galley.text() == tr(label) => {
                                Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{language:?} missing {label}"));
                    assert!(
                        screen.contains_rect(bounds),
                        "{language:?} clipped {label} {bounds:?}"
                    );
                }
            }
        }
    }
    Language::English.activate();
}
