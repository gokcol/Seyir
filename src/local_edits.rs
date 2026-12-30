//! A manually saved working version. Opening the source always starts on the original.
use super::image_edit::{Operation, steps::Chain};
use super::panel_ui::{ActionButton, Glyph};
use super::{
    Decoded, ExportImage, Loaded, Reply, Viewer, bytes_label, panel_ui, path_name, post, reveal,
    reveal_label, view_tools::Tool, work::Latest,
};
use crate::{canvas, crop::editable, decode, i18n::tr, metadata::Revision, path_list};
use eframe::egui;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

const DIRECTORY: &str = "local-edits";

fn saved_label(editable: bool) -> &'static str {
    tr(if editable {
        "Editable version saved"
    } else {
        "Edited version saved"
    })
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Version {
    path: PathBuf,
    size: u64,
    revision: Revision,
}

impl Version {
    fn editable(base: &Path) -> std::io::Result<Self> {
        let project = base.with_extension("seyir");
        // A bad or unavailable project must never silently revert to an
        // older edit. Only look for the old name when the new one is absent.
        match project.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self::read(base.with_extension("areas"))
            }
            meta => Self::from_metadata(project, meta?),
        }
    }

    fn legacy(&self) -> bool {
        self.path.extension().is_some_and(|ext| ext == "areas")
    }

    fn read(path: PathBuf) -> std::io::Result<Self> {
        let meta = path.symlink_metadata()?;
        Self::from_metadata(path, meta)
    }

    fn from_metadata(path: PathBuf, meta: fs::Metadata) -> std::io::Result<Self> {
        if !meta.is_file() {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        }
        Ok(Self {
            path,
            size: meta.len(),
            revision: Revision::from(&meta),
        })
    }
}

pub(super) struct Update {
    version: Version,
    editor: Option<Box<super::image_edit::CropSession>>,
    restored: Option<Loaded>,
    sequence: Option<(Chain, Arc<Vec<Operation>>)>,
}

struct Probe {
    recovery: Option<PathBuf>,
    id: u64,
    root: PathBuf,
    path: PathBuf,
    source: Arc<Decoded>,
}

pub(super) struct LocalEdits {
    worker: Latest<Probe>,
    pub editable: Option<Version>,
    pub available: Option<Version>,
    pub request: u64,
    saved: Option<(Weak<Decoded>, f32)>,
    editable_saved: Option<(Weak<Decoded>, f32)>,
    editable_base: Weak<Decoded>,
    pub pending_delete: Option<Version>,
    pub(super) root: Option<PathBuf>,
}

impl LocalEdits {
    pub(super) fn new(send: impl Fn(Reply) + Send + 'static) -> Self {
        let mut cleaned = false;
        let worker = Latest::start(move |job: Probe| {
            if !cleaned && let Some(root) = &job.recovery {
                super::recovery::cleanup(root);
                cleaned = true;
            }
            // Avoid hashing a photo until local versions have been used.
            let path = job
                .root
                .is_dir()
                .then(|| location(&job.root, &job.path, &job.source));
            if let Some(root) = job.recovery
                && let Some(draft) =
                    super::recovery::find(&root, &job.path, &job.source, path.as_deref())
            {
                send(Reply::Interrupted(job.id, draft));
            }
            let editable = path.as_deref().and_then(|p| Version::editable(p).ok());
            send(Reply::EditableAvailable(job.id, editable));
            let version = path.and_then(|path| Version::read(path).ok());
            send(Reply::LocalAvailable(job.id, version));
        });
        Self {
            worker,
            root: path_list::config_path(DIRECTORY),
            editable: None,
            available: None,
            request: 0,
            saved: None,
            editable_saved: None,
            editable_base: Weak::new(),
            pending_delete: None,
        }
    }
    fn version(&self, editable: bool) -> Option<&Version> {
        if editable {
            self.editable.as_ref()
        } else {
            self.available.as_ref()
        }
    }
    pub(super) fn update(&mut self, version: Option<Version>) {
        if self.available != version {
            self.saved = None;
            self.pending_delete = None;
            self.available = version;
        }
    }
    pub(super) fn update_editable(&mut self, version: Option<Version>) {
        if self.editable != version {
            self.editable_saved = None;
            self.editable_base = Weak::new();
            self.pending_delete = None;
            self.editable = version;
        }
    }
    pub(super) fn reset(&mut self) {
        self.update_editable(None);
        self.update(None);
        self.request = self.request.wrapping_add(1);
    }
}

pub(super) fn fingerprint(file: &Path) -> u64 {
    #[cfg(target_os = "macos")]
    let normalized = file.to_str().filter(|s| !s.is_ascii()).map(|s| {
        use unicode_normalization::UnicodeNormalization;
        s.nfd().collect::<String>()
    });
    #[cfg(target_os = "macos")]
    let file = normalized.as_deref().map(Path::new).unwrap_or(file);
    byte_key(file)
}
fn byte_key(file: &Path) -> u64 {
    file.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        })
}
// Files written by 4.4 may use the original, precomposed spelling. Keep
// that family's existing key on reads and saves until the photo moves.
fn alternate_key(path: &Path, current: u64) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        use unicode_normalization::UnicodeNormalization;
        let text = path.to_str()?;
        if text.is_ascii() {
            return None;
        }
        let composed = text.nfc().collect::<String>();
        let legacy = byte_key(Path::new(&composed));
        (legacy != current).then_some(legacy)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, current);
        None
    }
}
// Index the small local directory once per folder scan, not once per thumbnail.
// A path match is only a candidate. Restore still verifies the original pixels.
pub(super) fn annotate(entries: &mut [super::Entry], root: &Path, cancelled: &impl Fn() -> bool) {
    let Ok(dir) = fs::read_dir(root) else { return };
    let mut ids = std::collections::HashSet::new();
    for entry in dir.flatten() {
        if cancelled() {
            return;
        }
        let name = entry.file_name();
        if let Some(s) = name.to_str()
            && let Some(stem) = s
                .strip_suffix(".png")
                .or_else(|| s.strip_suffix(".seyir"))
                .or_else(|| s.strip_suffix(".areas"))
            && let Some((key, rest)) = stem.split_once('-')
            && let Some((dims, crc)) = rest.split_once('-')
            && crc.len() == 8
            && u32::from_str_radix(crc, 16).is_ok()
            && let Some((w, h)) = dims.split_once('x')
            && [w, h].iter().all(|n| n.parse::<u32>().is_ok_and(|v| v > 0))
            && key.len() == 16
            && let Ok(id) = u64::from_str_radix(key, 16)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            ids.insert(id);
        }
    }
    if ids.is_empty() {
        return;
    }
    for e in entries {
        if cancelled() {
            return;
        }
        e.edited = !e.directory && {
            let key = fingerprint(&e.path);
            ids.contains(&key) || alternate_key(&e.path, key).is_some_and(|k| ids.contains(&k))
        };
    }
}
pub(super) fn location(root: &Path, file: &Path, original: &Decoded) -> PathBuf {
    let path = fingerprint(file);
    let original = &original.pixels;
    let (w, h) = original.dimensions();
    let content = crc32fast::hash(original.as_raw());
    let version = |key: u64| root.join(format!("{key:016x}-{w}x{h}-{content:08x}.png"));
    let current = version(path);
    if let Some(legacy) = alternate_key(file, path).map(version) {
        let exists = |path: &Path| {
            ["png", "seyir", "areas"]
                .iter()
                .any(|ext| path.with_extension(ext).symlink_metadata().is_ok())
        };
        if !exists(&current) && exists(&legacy) {
            return legacy;
        }
    }
    current
}
fn store(root: &Path, image: &ExportImage) -> Result<Version, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    let rendered;
    let pixels = if image.angle == 0. {
        &image.source.pixels
    } else {
        rendered = canvas::oriented_pixels(&image.source.pixels, image.angle)?;
        &rendered
    };
    pixels
        .write_to(&mut temp, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    // Do not replace a known good version with a file our decoder cannot reopen.
    decode::decode(temp.path())?;
    let path = location(root, &image.path, &image.original);
    temp.persist(&path).map_err(|e| e.to_string())?;
    Version::read(path).map_err(|e| e.to_string())
}

fn store_editable(
    ctx: &egui::Context,
    base: &Path,
    previous: Option<&Version>,
    session: Option<&super::image_edit::CropSession>,
    chain: Option<&Chain>,
) -> Result<Version, Box<dyn std::error::Error>> {
    let changed = tr("The saved edit changed. Try again.");
    match Version::editable(base) {
        Ok(current) if Some(&current) != previous => return Err(changed.into()),
        Err(e) if previous.is_some() || e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e.into());
        }
        _ => {}
    }
    // Migration is intentional only on Save. Leave legacy data intact on
    // discovery, restore, failed writes, and collisions with other files.
    let legacy = previous.filter(|v| v.legacy());
    if let Some(old) = legacy {
        editable::read(fs::File::open(&old.path)?, ctx)?;
    }
    let path = if let Some(chain) = chain {
        editable::save_sequence(
            base.with_extension("seyir"),
            &chain.source.pixels,
            &chain.steps,
            previous.is_some_and(|v| !v.legacy()),
        )?
    } else {
        let session = session.ok_or("No editable version")?;
        editable::save_project(
            base.with_extension("seyir"),
            &session.preview.pixels,
            &session.selection,
            previous.is_some_and(|v| !v.legacy()),
        )?
    };
    let saved = Version::read(path)?;
    if let Some(old) = legacy {
        // Do not leave a fallback that would reappear after deleting the
        // new project. Never remove a replacement written during the save.
        if Version::read(old.path.clone())? != *old {
            return Err(changed.into());
        }
        fs::remove_file(&old.path)?;
    }
    Ok(saved)
}

impl Viewer {
    pub(super) fn discover_local(&mut self) {
        let (Some(root), Some(path), Some(source)) = (
            self.local.root.clone(),
            self.file.clone(),
            self.original.clone(),
        ) else {
            return;
        };
        self.local.request = self.local.request.wrapping_add(1);
        self.local.worker.submit(Probe {
            recovery: self
                .recovery
                .root
                .clone()
                .filter(|_| !self.browse.private && crate::archive::parent(&path).is_none()),
            id: self.local.request,
            root,
            path,
            source,
        });
    }

    pub(super) fn can_save_local(&self) -> bool {
        self.local.root.is_some()
            && self.file.is_some()
            && self.original.is_some()
            && self.can_transform_image()
            && !self.local_png_current()
            && (self.has_pixel_edits() || self.canvas.angle != 0.)
    }

    pub(super) fn saved_edit_actions(&self) -> [Option<Tool>; Tool::LOCAL.len()] {
        Tool::LOCAL.map(|tool| tool.enabled(self).then_some(tool))
    }

    pub(super) fn reveal_local(&mut self, editable: bool) {
        if let Some(version) = self.local.version(editable)
            && let Err(error) = reveal(&version.path)
        {
            self.report(Err(error));
        }
    }

    pub(super) fn local_info(&mut self, ui: &mut egui::Ui) {
        let png = self.local.available.is_some() || Tool::SaveLocal.enabled(self);
        let editable = self.local.editable.is_some() || Tool::SaveEditable.enabled(self);
        if !png && !editable {
            return;
        }
        ui.add_space(7.);
        egui::Frame::new()
            .inner_margin(8)
            .corner_radius(9)
            .fill(ui.visuals().selection.bg_fill.gamma_multiply(0.32))
            .show(ui, |ui| {
                ui.strong(tr("Saved Edit"));
                if let Some(root) = &self.local.root {
                    ui.add(
                        egui::Label::new(egui::RichText::new(root.display().to_string()).small())
                            .wrap()
                            .selectable(true),
                    );
                }
                if editable {
                    self.local_file_row(ui, true);
                }
                if png {
                    self.local_file_row(ui, false);
                }
            });
    }

    fn local_file_row(&mut self, ui: &mut egui::Ui, editable: bool) {
        let (label, format, current, actions) = if editable {
            (
                "Editable Version",
                ".seyir",
                self.local_editable_current(),
                [
                    Tool::SaveEditable,
                    Tool::RestoreEditable,
                    Tool::DeleteEditable,
                ],
            )
        } else {
            (
                "Edited Version",
                "PNG",
                self.local_png_current(),
                [Tool::SaveLocal, Tool::RestoreLocal, Tool::DeleteLocal],
            )
        };
        ui.separator();
        if let Some(version) = self.local.version(editable) {
            ui.label(if current {
                saved_label(editable)
            } else {
                tr(label)
            });
            let clicked = ui
                .horizontal_wrapped(|ui| {
                    ui.strong(if version.legacy() { ".areas" } else { format })
                        .on_hover_text(version.path.display().to_string());
                    ui.small(bytes_label(version.size));
                    panel_ui::action(ui, Glyph::Reveal, reveal_label(), Some("Reveal"), false)
                        .clicked()
                })
                .inner;
            if clicked {
                self.reveal_local(editable);
            }
        }
        let restore = if editable && self.resume_local_edit() {
            Glyph::Filter
        } else {
            Glyph::Undo
        };
        for (action, glyph) in actions
            .into_iter()
            .zip([Glyph::Save, restore, Glyph::Trash])
        {
            if action.enabled(self)
                && ui
                    .add(ActionButton::new(glyph, action.label(self)))
                    .clicked()
            {
                action.run(self, ui.ctx());
            }
        }
    }

    pub(super) fn verify_edit_badge(&mut self) {
        if let Some(i) = self.current_index() {
            self.entries[i].edited =
                self.local.editable.is_some() || self.local.available.is_some();
        }
    }
    fn update_badge(&mut self) {
        self.verify_edit_badge();
        if self.local.editable.is_none()
            && self.local.available.is_none()
            && self.browse.scope.filter.edited
        {
            self.refresh_folder();
        }
    }
    #[cfg(test)]
    pub(super) fn prepare_delete_dialog(&mut self) {
        self.local.pending_delete = Some(Version::read(self.file.clone().unwrap()).unwrap());
    }

    pub(super) fn show_delete_saved_edit(&mut self, ctx: &egui::Context) {
        if self.local.pending_delete.is_none() {
            return;
        }
        let title = if self.local.pending_delete == self.local.editable {
            "Delete Editable Version"
        } else {
            "Delete Saved Version"
        };
        let response = egui::Modal::new("delete-saved-edit".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(260., 380.));
                panel_ui::dialog_title(
                    ui, Glyph::Trash, title,
                    self.file.as_deref().map(path_name).as_deref(),
                );
                ui.add_space(10.);
                crate::i18n::paragraph(ui,
                    "This permanently deletes the saved edit. The original file and the image on screen stay unchanged.",
                    false,
                );
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                    ui.add(ActionButton::new(Glyph::Trash, title)).clicked()
                }).inner
            });
        if response.inner {
            self.delete_saved_edit();
        } else if response.should_close() {
            self.local.pending_delete = None;
        }
    }

    fn delete_saved_edit(&mut self) {
        let Some(version) = self.local.pending_delete.take() else {
            return;
        };
        let editable = self.local.editable.as_ref() == Some(&version);
        if !self.can_transform_image()
            || (!editable && self.local.available.as_ref() != Some(&version))
            || version.path.parent() != self.local.root.as_deref()
            || self.file.as_ref() == Some(&version.path)
        {
            return;
        }
        // A saved PNG can also be reached through Reveal. Never delete a replacement.
        match Version::read(version.path.clone()) {
            Ok(current) if current != version => {
                if editable {
                    self.local.update_editable(Some(current));
                } else {
                    self.local.update(Some(current));
                }
                self.report(Err(tr("The saved edit changed. Try again.").into()));
            }
            Ok(_) => match fs::remove_file(&version.path) {
                Ok(()) => {
                    if editable {
                        self.local.update_editable(None);
                    } else {
                        self.local.update(None);
                    }
                    self.local.request = self.local.request.wrapping_add(1);
                    self.update_badge();
                    self.report(Ok(tr("Saved edit deleted").into()));
                }
                Err(error) => self.delete_saved_edit_error(error, editable),
            },
            Err(error) => self.delete_saved_edit_error(error, editable),
        }
    }

    fn delete_saved_edit_error(&mut self, error: std::io::Error, editable: bool) {
        if error.kind() == std::io::ErrorKind::NotFound {
            if editable {
                self.local.update_editable(None);
            } else {
                self.local.update(None);
            }
            self.report(Err(tr("No saved edit").into()));
        } else {
            self.report(Err(format!(
                "{}: {error}",
                tr("Could not delete saved edit")
            )));
        }
    }

    pub(super) fn local_is_current(&self) -> bool {
        self.local_png_current() || self.local_editable_current()
    }
    pub(super) fn local_png_current(&self) -> bool {
        self.matches_saved(&self.local.saved)
    }
    pub(super) fn local_editable_current(&self) -> bool {
        self.matches_saved(&self.local.editable_saved)
    }
    pub(super) fn legacy_editable(&self) -> bool {
        self.local.editable.as_ref().is_some_and(Version::legacy)
    }
    pub(super) fn resume_local_edit(&self) -> bool {
        // The result changes on every Apply. The base stays shared until
        // a different group is opened or the changes are flattened.
        self.can_reedit()
            && self
                .edit_history
                .editable
                .as_ref()
                .is_some_and(|(_, session)| {
                    std::ptr::eq(
                        self.local.editable_base.as_ptr(),
                        Arc::as_ptr(&session.preview),
                    )
                })
    }
    fn matches_saved(&self, saved: &Option<(Weak<Decoded>, f32)>) -> bool {
        saved.as_ref().is_some_and(|(source, angle)| {
            *angle == self.canvas.angle
                && self
                    .picture
                    .as_ref()
                    .is_some_and(|(current, _)| std::ptr::eq(source.as_ptr(), Arc::as_ptr(current)))
        })
    }
    fn mark_local(&mut self, editable: bool) {
        let slot = if editable {
            self.local.editable_base = self
                .edit_history
                .editable
                .as_ref()
                .map(|(_, session)| Arc::downgrade(&session.preview))
                .unwrap_or_default();
            &mut self.local.editable_saved
        } else {
            &mut self.local.saved
        };
        *slot = self
            .picture
            .as_ref()
            .map(|(p, _)| (Arc::downgrade(p), self.canvas.angle))
    }
    pub(super) fn editable_version(&mut self, ctx: &egui::Context, save: bool) {
        if !save && self.resume_local_edit() {
            self.reedit(ctx);
            return;
        }
        let (Some(root), Some(image)) = (self.local.root.clone(), self.output_image()) else {
            return;
        };
        if save && !self.can_save_project() {
            return;
        }
        let chain = if save && (self.canvas.angle != 0. || self.edit_history.project.is_some()) {
            self.project_sequence()
        } else {
            None
        };
        let session = if save && chain.is_none() {
            self.edit_history
                .editable
                .as_ref()
                .map(|(_, editor)| editor.snapshot())
        } else {
            None
        };
        let token = self.image_request;
        let max_side = self.max_texture_side;
        self.saving_image = save;
        self.editing_image = !save;
        let ctx = ctx.clone();
        let send = post(self.sender.clone(), ctx.clone());
        let previous = self.local.editable.clone();
        let language = crate::i18n::current();
        std::thread::spawn(move || {
            language.activate();
            let process = || -> Result<Update, Box<dyn std::error::Error>> {
                let path = location(&root, &image.path, &image.original);
                if save {
                    fs::create_dir_all(&root)?;
                    Ok(Update {
                        sequence: None,
                        version: store_editable(
                            &ctx,
                            &path,
                            previous.as_ref(),
                            session.as_ref(),
                            chain.as_ref(),
                        )?,
                        restored: None,
                        editor: None,
                    })
                } else {
                    let version = Version::editable(&path)?;
                    if !version.legacy()
                        && let Some((pixels, steps)) = editable::read_sequence(&version.path)?
                    {
                        let chain = Chain {
                            source: Arc::new(Decoded {
                                pixels,
                                format: image.original.format.clone(),
                            }),
                            steps: Arc::new(steps),
                        };
                        let r = chain.render(&ctx, max_side, None)?;
                        if Version::editable(&path)? != version {
                            return Err(tr("The saved edit changed. Try again.").into());
                        }
                        return Ok(Update {
                            version,
                            sequence: Some((r.chain, r.recipe)),
                            editor: r.editor,
                            restored: Some(Loaded::new(r.image, max_side)),
                        });
                    }
                    let (pixels, selection) = if version.legacy() {
                        editable::read(fs::File::open(&version.path)?, &ctx)?
                    } else {
                        editable::open_project(&version.path, &ctx)?
                    };
                    if Version::editable(&path)? != version {
                        return Err(tr("The saved edit changed. Try again.").into());
                    }
                    let rendered =
                        selection.apply_areas(canvas::oriented_pixels(&pixels, selection.angle())?);
                    let loaded = |pixels| {
                        Loaded::new(
                            Arc::new(Decoded {
                                pixels,
                                format: image.original.format.clone(),
                            }),
                            max_side,
                        )
                    };
                    let base = loaded(pixels);
                    let texture = super::load_texture(
                        &ctx,
                        "editable base",
                        base.preview.as_ref().unwrap_or(&base.image.pixels),
                    );
                    let editor =
                        super::image_edit::CropSession::restored(base.image, texture, selection);
                    Ok(Update {
                        sequence: None,
                        version,
                        editor: Some(Box::new(editor)),
                        restored: Some(loaded(rendered)),
                    })
                }
            };
            send(Reply::Local(token, process().map_err(|e| e.to_string())))
        });
    }
    pub(super) fn local_version(&mut self, ctx: &egui::Context, save: bool) {
        if !self.can_transform_image() {
            return;
        }
        let Some(image) = self.output_image() else {
            return;
        };
        let root = self.local.root.clone();
        let Some(root) = root else {
            self.report(Err("Local storage unavailable".into()));
            return;
        };
        let token = self.image_request;
        let max_side = self.max_texture_side;
        self.saving_image = save;
        self.editing_image = !save;
        let send = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = if save {
                store(&root, &image).map(|version| Update {
                    sequence: None,
                    version,
                    editor: None,
                    restored: None,
                })
            } else {
                let path = location(&root, &image.path, &image.original);
                Version::read(path)
                    .map_err(|_| "No saved edit".to_owned())
                    .and_then(|version| {
                        let mut data = decode::decode(&version.path)?;
                        data.format = image.original.format.clone();
                        Ok(Update {
                            sequence: None,
                            version,
                            editor: None,
                            restored: Some(Loaded::new(Arc::new(data), max_side)),
                        })
                    })
            };
            send(Reply::Local(token, result))
        });
    }
    pub(super) fn finish_local(
        &mut self,
        ctx: &egui::Context,
        token: u64,
        result: Result<Update, String>,
    ) {
        self.saving_image = false;
        if self.image_request != token {
            return;
        }
        self.editing_image = false;
        match result {
            Ok(update) => {
                // An older background probe must not hide the just-written copy.
                self.local.request = self.local.request.wrapping_add(1);
                let editable =
                    editable::project_extension(&update.version.path) || update.version.legacy();
                if editable {
                    self.local.update_editable(Some(update.version));
                } else {
                    self.local.update(Some(update.version));
                }
                self.update_badge();
                if let Some(loaded) = update.restored {
                    self.receive_image_edit(ctx, Ok(loaded), false);
                    if let Some((chain, recipe)) = update.sequence {
                        self.edit_history.project = Some(chain);
                        self.edit_history.recipe = recipe;
                        if update.editor.is_none() {
                            self.open_project_steps(ctx)
                        }
                    }
                    if let Some(session) = update.editor
                        && let Some((pic, _)) = &self.picture
                    {
                        self.edit_history.editable = Some((Arc::downgrade(pic), session));
                        self.reedit(ctx);
                    }
                    self.mark_local(editable);
                } else {
                    self.mark_local(editable);
                    if editable && let Some((_, session)) = &mut self.edit_history.editable {
                        editable::lock_project_areas(&mut session.selection);
                    }
                    let suffix = if editable { ".seyir" } else { ".png" };
                    self.report(Ok(format!(
                        "{} ({suffix}) · {DIRECTORY}",
                        saved_label(editable)
                    )));
                    if self.pending_leave.is_some() {
                        self.continue_leaving(ctx)
                    }
                }
            }
            Err(e) => {
                self.discover_local();
                self.report(Err(tr(&e).to_owned()));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn actions(v: &Viewer) -> Vec<&'static str> {
        v.saved_edit_actions()
            .into_iter()
            .flatten()
            .map(|tool| tool.label(v))
            .collect()
    }

    fn wait(v: &mut Viewer, ctx: &egui::Context) {
        let start = std::time::Instant::now();
        while v.loading || v.editing_image || v.saving_image {
            v.receive(ctx);
            assert!(start.elapsed().as_secs() < 6);
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
    }

    fn open(ctx: &egui::Context, path: &Path) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.local.root = Some(path.parent().unwrap().join(DIRECTORY));
        v.open_input(ctx, vec![path.to_owned()]);
        wait(&mut v, ctx);
        v
    }

    fn saved_bytes(v: &Viewer) -> Vec<u8> {
        let (_, session) = v.edit_history.editable.as_ref().unwrap();
        let mut bytes = Vec::new();
        editable::write(&mut bytes, &session.preview.pixels, &session.selection).unwrap();
        bytes
    }

    fn assert_saved_files(ctx: &egui::Context, v: &mut Viewer, editable: bool, png: bool) {
        ctx.enable_accesskit();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(204., 750.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        v.local_info(ui);
                        assert!(ui.min_rect().width() <= 205.);
                    });
            },
        );
        let text: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        let root = v.local.root.as_deref().unwrap();
        if editable || png {
            assert!(text.contains(&root.to_string_lossy().as_ref()), "{text:?}");
        }
        // Check the targets without invoking Finder or Explorer.
        let base = location(root, v.file.as_ref().unwrap(), v.original.as_ref().unwrap());
        for (area, present, label, path) in [
            (true, editable, ".seyir", base.with_extension("seyir")),
            (false, png, "PNG", base),
        ] {
            let version = v.local.version(area);
            assert_eq!(version.map(|v| &v.path), present.then_some(&path));
            assert_eq!(text.contains(&label), present, "{text:?}");
            if present {
                let size = bytes_label(fs::metadata(path).unwrap().len());
                assert!(text.contains(&size.as_str()), "{text:?}");
            }
        }
        let buttons = out
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .filter(|(_, node)| node.label() == Some(tr(reveal_label())))
            .count();
        assert_eq!(buttons, usize::from(editable) + usize::from(png));
        // The native and custom menus both derive their rows from this list.
        assert_eq!(actions(v).contains(&"Reveal Editable Version"), editable);
    }

    #[test]
    fn editable_area_version_roundtrips_and_reopens_without_modifying_source() {
        use super::super::{
            image_edit::CropSession,
            region_effect::{Mode, RegionEffect},
        };
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let path = root.path().join("o.png");
        let image = image::RgbaImage::from_pixel(64, 60, image::Rgba([200, 80, 160, 255]));
        image.save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let mut v = open(&ctx, &path);
        let (base, tex) = v.picture.clone().unwrap();
        let mut selection = crate::crop::CropSelection::new(0.);
        selection.set_effect(RegionEffect::new(&ctx, &image, 0., Mode::Paste).unwrap());
        selection.paste(
            &ctx,
            Ok(image::RgbaImage::from_pixel(
                20,
                20,
                image::Rgba([0, 0, 255, 155]),
            )),
        );
        let first = selection.apply_areas(image.clone());
        assert_ne!(first, image);
        let edited = Arc::new(Decoded {
            pixels: first.clone(),
            format: "PNG".into(),
        });
        v.picture = Some((
            edited.clone(),
            super::super::load_texture(&ctx, "edit", &first),
        ));
        v.edit_history.editable = Some((
            Arc::downgrade(&edited),
            Box::new(CropSession::restored(base, tex, selection)),
        ));
        assert!(Tool::SaveEditable.enabled(&v));
        assert_saved_files(&ctx, &mut v, false, false);
        let unlocked = saved_bytes(&v);
        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.local.editable.is_some(), "{}", v.status);
        let project = &v.local.editable.as_ref().unwrap().path;
        assert!(editable::is_edit_project(project));
        let locked = fs::read(project).unwrap();
        assert_ne!(locked, unlocked);
        assert_eq!(locked, saved_bytes(&v));
        let (source, selection) = editable::open_project(project, &ctx).unwrap();
        assert_eq!(selection.apply_areas(source), first);
        assert!(v.local_editable_current());
        assert!(v.resume_local_edit() && !v.legacy_editable());
        assert!(v.can_save_local());
        assert!(!Tool::SaveEditable.enabled(&v));
        assert_eq!(v.status, "Editable version saved (.seyir) · local-edits");
        assert!(v.status_until.is_some());
        assert_saved_files(&ctx, &mut v, true, false);
        Tool::SaveLocal.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.local_png_current() && v.local_editable_current());
        assert_eq!(v.status, "Edited version saved (.png) · local-edits");
        assert!(v.status_until.is_some());
        assert_saved_files(&ctx, &mut v, true, true);
        Tool::DeleteEditable.run(&mut v, &ctx);
        v.delete_saved_edit();
        assert!(v.local_png_current() && !v.local_editable_current());
        assert!(!v.resume_local_edit());
        assert_saved_files(&ctx, &mut v, false, true);
        Tool::DeleteLocal.run(&mut v, &ctx);
        v.delete_saved_edit();
        assert!(!v.local_is_current());
        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        drop(v);
        let mut v = open(&ctx, &path);
        let start = std::time::Instant::now();
        while v.local.editable.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        assert_saved_files(&ctx, &mut v, true, false);
        Tool::RestoreEditable.run(&mut v, &ctx);
        while v.crop.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 6, "{}", v.status);
            std::thread::yield_now();
        }
        let editor = v.crop.as_ref().unwrap();
        assert_eq!(editor.preview.pixels, image);
        assert_eq!(editor.selection.apply_areas(image.clone()), first);
        assert_eq!(saved_bytes(&v), locked);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels, first);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn resume_uses_the_latest_applied_changes_without_overwriting_the_saved_project() {
        use super::super::image_edit::click_dialog;
        let tmp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let path = tmp.path().join("photo.png");
        image::RgbaImage::from_pixel(80, 50, image::Rgba([171, 101, 33, 255]))
            .save(&path)
            .unwrap();
        let mut v = open(&ctx, &path);
        let apply = |v: &mut Viewer, preset| {
            click_dialog(v, &ctx, Viewer::show_crop, preset);
            click_dialog(v, &ctx, Viewer::show_crop, "Apply all changes");
            wait(v, &ctx);
        };
        v.start_adjust(&ctx, true);
        apply(&mut v, "Warm");
        assert!(!v.resume_local_edit());
        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        let project = v.local.editable.as_ref().unwrap().path.clone();
        let saved = fs::read(&project).unwrap();
        assert!(v.resume_local_edit());
        assert_eq!(Tool::RestoreEditable.label(&v), "Re-edit Adjustments…");
        Tool::RestoreEditable.run(&mut v, &ctx);
        assert!(v.region_editor_open());
        apply(&mut v, "Cool");
        assert!(v.resume_local_edit() && !v.local_editable_current());
        let changed = v.picture.as_ref().unwrap().0.clone();
        assert_ne!(saved_bytes(&v), saved);
        Tool::RestoreEditable.run(&mut v, &ctx);
        let crop = v.crop.as_ref().unwrap();
        assert_eq!(
            crop.selection.apply_areas(crop.preview.pixels.clone()),
            changed.pixels
        );
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Cancel");
        assert!(Arc::ptr_eq(&changed, &v.picture.as_ref().unwrap().0));
        assert_eq!(fs::read(&project).unwrap(), saved);
        v.step_edit_history(false);
        assert!(v.resume_local_edit() && v.local_editable_current());
        v.step_edit_history(true);
        assert!(v.resume_local_edit() && !v.local_editable_current());
        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert_eq!(fs::read(&project).unwrap(), saved_bytes(&v));
        assert!(v.local_editable_current());
        v.flip_image(&ctx, true);
        wait(&mut v, &ctx);
        assert!(!v.resume_local_edit());
        assert_eq!(Tool::RestoreEditable.label(&v), "Restore Editable Version");
        v.step_edit_history(false);
        assert!(v.resume_local_edit());
    }

    #[test]
    fn legacy_edit_restores_without_migration_and_upgrades_only_on_explicit_save() {
        use super::super::{image_edit::click_dialog, region_effect::Mode};
        let tmp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let path = tmp.path().join("photo.png");
        image::RgbaImage::from_pixel(40, 32, image::Rgba([125, 91, 30, 255]))
            .save(&path)
            .unwrap();
        let mut v = open(&ctx, &path);
        v.start_region_effect(&ctx, Mode::Mono);
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Apply all changes");
        wait(&mut v, &ctx);
        let root = v.local.root.as_ref().unwrap();
        fs::create_dir_all(root).unwrap();
        let base = location(root, &path, v.original.as_ref().unwrap());
        let legacy = base.with_extension("areas");
        let project = base.with_extension("seyir");
        let data = saved_bytes(&v);
        fs::write(&legacy, &data).unwrap();
        drop(v);
        let mut v = open(&ctx, &path);
        let start = std::time::Instant::now();
        while v.local.editable.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 6);
        }
        assert_eq!(v.local.editable.as_ref().unwrap().path, legacy);
        Tool::RestoreEditable.run(&mut v, &ctx);
        while !v.region_editor_open() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 6, "{}", v.status);
        }
        assert_eq!(saved_bytes(&v), data);
        click_dialog(&mut v, &ctx, Viewer::show_crop, "Cancel");
        assert!(v.resume_local_edit() && v.legacy_editable());
        assert!(v.local_is_current() && Tool::SaveEditable.enabled(&v));
        assert!(legacy.is_file() && !project.exists());

        // A concurrent file at the new name wins discovery and is protected.
        fs::write(&project, b"not my edit").unwrap();
        assert_eq!(Version::editable(&base).unwrap().path, project);
        let session = &v.edit_history.editable.as_ref().unwrap().1;
        assert!(
            store_editable(&ctx, &base, v.local.editable.as_ref(), Some(session), None).is_err()
        );
        assert_eq!(fs::read(&project).unwrap(), b"not my edit");
        assert_eq!(fs::read(&legacy).unwrap(), data);
        fs::remove_file(&project).unwrap();

        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(!legacy.exists() && editable::is_edit_project(&project));
        assert!(v.local_editable_current());
        assert_eq!(fs::read(&project).unwrap(), saved_bytes(&v));
        Tool::DeleteEditable.run(&mut v, &ctx);
        v.delete_saved_edit();
        assert!(!project.exists() && Version::editable(&base).is_err());
        assert!(path.is_file());
    }

    #[test]
    fn saved_transform_sequence_reopens_from_the_photo_without_touching_its_pixels() {
        let root = tempfile::tempdir().unwrap();
        let photo = root.path().join("Frame.png");
        image::RgbaImage::from_fn(13, 7, |x, y| image::Rgba([x as u8, y as u8, 80, 255]))
            .save(&photo)
            .unwrap();
        let original = fs::read(&photo).unwrap();
        let ctx = egui::Context::default();
        let mut v = open(&ctx, &photo);
        v.canvas.angle = 90.;
        v.flip_image(&ctx, false);
        wait(&mut v, &ctx);
        let expected = v.picture.as_ref().unwrap().0.clone();
        Tool::SaveEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.local_editable_current(), "{}", v.status);
        drop(v);
        let mut v = open(&ctx, &photo);
        let start = std::time::Instant::now();
        while v.local.editable.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Tool::RestoreEditable.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.history_open() && v.local_editable_current());
        assert_eq!(v.project_sequence().unwrap().steps.len(), 2);
        assert_eq!(v.picture.unwrap().0.pixels, expected.pixels);
        assert_eq!(fs::read(photo).unwrap(), original);
    }

    #[test]
    fn local_edits_survive_reopen_are_undoable_and_never_replace_originals() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("photo.png");
        image::RgbaImage::from_pixel(13, 7, image::Rgba([57, 100, 120, 200]))
            .save(&path)
            .unwrap();
        let bytes = fs::read(&path).unwrap();
        let ctx = egui::Context::default();
        let restore = Tool::RestoreLocal;
        let mut v = open(&ctx, &path);
        assert!(actions(&v).is_empty());
        v.canvas.angle = 90.;
        assert_eq!(
            actions(&v),
            ["Save Edited Version", "Save Editable Version"]
        );
        Tool::SaveLocal.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.local_is_current(), "{}", v.status);
        assert_eq!(
            actions(&v),
            ["Delete Saved Version", "Save Editable Version"]
        );
        assert!(!v.guard_edits(super::super::Destination::Close));
        drop(v);
        let mut v = open(&ctx, &path);
        let start = std::time::Instant::now();
        while v.local.available.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(
            actions(&v),
            ["Restore Edited Version", "Delete Saved Version"]
        );
        assert!(v.local.available.as_ref().unwrap().size > 0);
        restore.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        assert!(v.local_is_current(), "{}", v.status);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (7, 13));
        assert_eq!(actions(&v), ["Delete Saved Version"]);
        v.step_edit_history(false);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (13, 7));
        assert!(!v.local_is_current());
        assert!(restore.enabled(&v));
        v.step_edit_history(true);
        assert!(v.local_is_current());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let stale_id = v.local.request;
        let stale = v.local.available.clone();
        let saved_path = stale.as_ref().unwrap().path.clone();
        Tool::DeleteLocal.run(&mut v, &ctx);
        assert!(v.image_dialog_open() && saved_path.exists());
        v.delete_saved_edit();
        assert!(!saved_path.exists() && !v.image_dialog_open());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(v.picture.as_ref().unwrap().0.pixels.dimensions(), (7, 13));
        assert_eq!(actions(&v), ["Save Edited Version"]);
        v.step_edit_history(false);
        assert!(actions(&v).is_empty());
        v.step_edit_history(true);
        assert!(v.guard_edits(super::super::Destination::Close));
        v.sender
            .send(Reply::LocalAvailable(stale_id, stale))
            .unwrap();
        v.receive(&ctx);
        assert!(v.local.available.is_none());
        image::RgbaImage::new(13, 7).save(&path).unwrap();
        let mut v = open(&ctx, &path);
        v.local_version(&ctx, false);
        wait(&mut v, &ctx);
        assert!(v.error && !v.has_pixel_edits());
    }

    #[test]
    fn saved_edit_deletion_can_be_cancelled_and_rejects_changed_or_missing_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("photo.png");
        image::RgbaImage::new(13, 7).save(&path).unwrap();
        let ctx = egui::Context::default();
        let mut v = open(&ctx, &path);
        v.canvas.angle = 90.;
        Tool::SaveLocal.run(&mut v, &ctx);
        wait(&mut v, &ctx);
        let saved = v.local.available.as_ref().unwrap().path.clone();
        v.canvas.angle = 180.;
        assert_eq!(
            actions(&v),
            [
                "Save Edited Version",
                "Restore Edited Version",
                "Delete Saved Version",
                "Save Editable Version"
            ]
        );
        Tool::DeleteLocal.run(&mut v, &ctx);
        let _ = ctx.run(Default::default(), |ctx| v.show_delete_saved_edit(ctx));
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| v.show_delete_saved_edit(ctx));
        assert!(v.local.pending_delete.is_none() && saved.exists());
        Tool::DeleteLocal.run(&mut v, &ctx);
        fs::write(&saved, b"replacement").unwrap();
        v.delete_saved_edit();
        assert!(v.error);
        assert_eq!(fs::read(&saved).unwrap(), b"replacement");
        Tool::DeleteLocal.run(&mut v, &ctx);
        fs::remove_file(&saved).unwrap();
        v.delete_saved_edit();
        assert!(v.error);
        assert_eq!(
            actions(&v),
            ["Save Edited Version", "Save Editable Version"]
        );
        assert_eq!(v.canvas.angle, 180.);
        assert!(path.exists());
    }
}

#[test]
fn thumbnail_badges_recognize_new_and_legacy_versions_only_for_the_same_source_path() {
    let tmp = tempfile::tempdir().unwrap();
    let mut entries = ["a/one.jpg", "a/two.jpg", "a/three.jpg", "b/one.jpg"]
        .map(|s| super::Entry::selected(s.into()));
    for (i, suffix) in ["png", "seyir", "areas"].iter().enumerate() {
        let key = fingerprint(&entries[i].path);
        fs::write(
            tmp.path()
                .join(format!("{key:016x}-10x10-cccccccc.{suffix}")),
            [],
        )
        .unwrap();
    }
    let bad = fingerprint(&entries[3].path);
    fs::write(tmp.path().join(format!("{bad:016x}-temporary.png")), []).unwrap();
    annotate(&mut entries, tmp.path(), &|| false);
    assert_eq!(entries.map(|e| e.edited), [true, true, true, false]);
}

/// Relocate only Seyir-managed versions. The dimensions and pixel checksum
/// stay in the key, so a replacement photo never inherits unrelated edits.
pub(super) fn relocate(
    root: Option<&Path>,
    changes: &std::collections::HashMap<PathBuf, Option<PathBuf>>,
) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let Some(root) = root else { return Ok(()) };
    let mut ids = std::collections::HashMap::new();
    for (old, path) in changes {
        if let Some(path) = path {
            let new = fingerprint(path);
            let current = fingerprint(old);
            for prior in std::iter::once(current).chain(alternate_key(old, current)) {
                if prior != new {
                    ids.insert(prior, new);
                }
            }
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    let dir = match fs::read_dir(root) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        r => r?,
    };
    let mut work = vec![];
    for entry in dir {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_file()
            || !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("png" | "seyir" | "areas")
            )
        {
            continue;
        }
        let Some((key, rest)) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split_once('-'))
        else {
            continue;
        };
        let Some(new) = u64::from_str_radix(key, 16)
            .ok()
            .filter(|_| key.len() == 16)
            .and_then(|k| ids.get(&k))
        else {
            continue;
        };
        let target = root.join(format!("{new:016x}-{rest}"));
        if target.try_exists()? {
            return Err(ErrorKind::AlreadyExists.into());
        }
        work.push((path, target));
    }
    // The local version directory is on one volume. Link first so a competing
    // save never loses data and a failed publish leaves the source intact.
    for (i, (from, to)) in work.iter().enumerate() {
        if let Err(error) = fs::hard_link(from, to) {
            // Leave the source family intact even on a concurrent save.
            for (source, target) in &work[..i] {
                if let (Ok(a), Ok(b)) = (source.symlink_metadata(), target.symlink_metadata())
                    && crate::metadata::Revision::from(&a) == crate::metadata::Revision::from(&b)
                {
                    let _ = fs::remove_file(target);
                }
            }
            return Err(error);
        }
    }
    for (from, to) in work {
        if crate::metadata::Revision::from(&from.symlink_metadata()?)
            != crate::metadata::Revision::from(&to.symlink_metadata()?)
        {
            return Err(ErrorKind::AlreadyExists.into());
        }
        fs::remove_file(from)?;
    }
    Ok(())
}

#[test]
fn saved_versions_follow_moves_without_overwriting_existing_edits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = PathBuf::from("before.jpg");
    let b = PathBuf::from("other/after.jpg");
    let key =
        |p: &Path, ext: &str| root.join(format!("{:016x}-20x20-ffffffff.{ext}", fingerprint(p)));
    let changes = std::collections::HashMap::from([(a.clone(), Some(b.clone()))]);
    for ext in ["png", "seyir", "areas"] {
        fs::write(key(&a, ext), ext).unwrap();
    }
    fs::write(key(&b, "png"), "other").unwrap();
    assert!(relocate(Some(root), &changes).is_err());
    assert_eq!(fs::read(key(&b, "png")).unwrap(), b"other");
    fs::remove_file(key(&b, "png")).unwrap();
    relocate(Some(root), &changes).unwrap();
    for ext in ["png", "seyir", "areas"] {
        assert!(!key(&a, ext).exists());
        assert_eq!(fs::read_to_string(key(&b, ext)).unwrap(), ext);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn precomposed_versions_from_older_releases_stay_reachable() {
    use unicode_normalization::UnicodeNormalization;
    let folder = tempfile::tempdir().unwrap();
    let old = Path::new("Gökyüzü.png");
    let key = byte_key(old);
    let source = Decoded {
        pixels: image::RgbaImage::new(4, 4),
        format: "PNG".into(),
    };
    let f = folder.path().join(format!(
        "{key:016x}-4x4-{:08x}.png",
        crc32fast::hash(source.pixels.as_raw())
    ));
    fs::write(&f, b"older version").unwrap();
    let current = PathBuf::from(old.to_str().unwrap().nfd().collect::<String>());
    assert_eq!(location(folder.path(), &current, &source), f);
    let new = PathBuf::from("sky.png");
    relocate(
        Some(folder.path()),
        &std::collections::HashMap::from([(current, Some(new.clone()))]),
    )
    .unwrap();
    assert_eq!(
        fs::read(location(folder.path(), &new, &source)).unwrap(),
        b"older version"
    );
}
