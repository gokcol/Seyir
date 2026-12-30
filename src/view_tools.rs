//! Secondary viewing tools are independent of the six toolbar layouts.
use super::panel_ui::{ActionButton, Glyph};
use super::{Viewer, bytes_label, culling::Review, path_name, quick_grid::Grid};
use crate::{
    chrome::{self, Icon},
    i18n::tr,
};
use eframe::egui::{self, Key, Rect, Vec2, vec2};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Tools {
    // Preserve the normal panel visibility while the borderless window is in use.
    pub borderless: Option<(bool, bool)>,
    pub magnifier: super::magnifier::Magnifier,
    pub pipette: bool,
    picker_key_at: Option<f64>,
    pub image_menu_id: Option<egui::Id>,
    pub focus: Option<super::focus_check::Peaking>,
    pub recents: bool,
    pub search: Option<super::native_menu::Search>,
    pub grid: Option<Grid>,
    pub grid_return: Option<super::quick_grid::ReturnTo>,
    pub number: Option<String>,
    pub hover_photo: Option<(std::path::PathBuf, Rect)>,
    pub peek: Option<super::preview::Preview>,
    pub thumbnail_target: Option<super::thumbnail_menu::Target>,
    pub board: Option<super::compare_grid::Board>,
    pub sharpness: bool,
    pub inspection: Option<super::thumbnail_menu::Inspection>,
    pub review: Review,
    pub info: bool,
    pub split: Option<f32>,
    top: bool,
    pub original: Option<egui::TextureHandle>,
    pub reset: bool,
    wallpaper: bool,
    zoom: Option<f32>,
    zoom_at: Option<Instant>,
}

#[derive(Clone, Copy)]
pub(super) enum Tool {
    FitWidth,
    FitHeight,
    Borderless,
    Magnifier,
    Picker,
    Grid,
    Review,
    Resume,
    Rejected,
    Overlay,
    Adjustments,
    Focus,
    Split,
    OnTop,
    CopyPath,
    Wallpaper,
    SaveEditable,
    RestoreEditable,
    RevealEditable,
    DeleteEditable,
    SaveLocal,
    RestoreLocal,
    DeleteLocal,
    Organize,
}

impl Tool {
    pub(super) const LOCAL: [Self; 7] = [
        Self::SaveLocal,
        Self::RestoreLocal,
        Self::DeleteLocal,
        Self::SaveEditable,
        Self::RestoreEditable,
        Self::RevealEditable,
        Self::DeleteEditable,
    ];
    pub(super) const VIEW: [Self; 14] = [
        Self::FitWidth,
        Self::FitHeight,
        Self::Borderless,
        Self::Magnifier,
        Self::Picker,
        Self::Grid,
        Self::Review,
        Self::Resume,
        Self::Rejected,
        Self::Overlay,
        Self::Adjustments,
        Self::Focus,
        Self::Split,
        Self::OnTop,
    ];
    const IMAGE_VIEW: [Self; 7] = [
        Self::FitWidth,
        Self::FitHeight,
        Self::Magnifier,
        Self::Picker,
        Self::Overlay,
        Self::Focus,
        Self::Split,
    ];
    pub(super) const FILE: [Self; 2] = [Self::CopyPath, Self::Wallpaper];
    pub(super) fn label(self, v: &Viewer) -> &'static str {
        match self {
            Self::FitWidth => "Fit Width",
            Self::FitHeight => "Fit Height",
            Self::Magnifier if v.tools.magnifier.active() => "Hide Magnifier",
            Self::Magnifier => "Magnifier",
            Self::Picker => "Color Picker",
            Self::Borderless if v.tools.borderless.is_some() => "Exit Borderless",
            Self::Borderless => "Borderless",
            Self::Organize => "Folder tools",
            Self::SaveEditable => "Save Editable Version",
            Self::RestoreEditable if v.resume_local_edit() => "Re-edit Adjustments…",
            Self::RestoreEditable => "Restore Editable Version",
            Self::RevealEditable => "Reveal Editable Version",
            Self::DeleteEditable => "Delete Editable Version",
            Self::SaveLocal => "Save Edited Version",
            Self::RestoreLocal => "Restore Edited Version",
            Self::DeleteLocal => "Delete Saved Version",
            Self::Split if v.tools.split.is_some() => "End Compare",
            Self::Split => "Split comparison",
            Self::Grid => "Quick Grid",
            Self::Review if v.tools.review.active => "End Review",
            Self::Review => "Smart Review",
            Self::Resume => "Resume Review",
            Self::Rejected => "Show Rejected",
            Self::Overlay if v.tools.info => "Hide Info Overlay",
            Self::Overlay => "Info Overlay",
            Self::Adjustments => "Applied adjustments",
            Self::Focus if v.tools.focus.is_some() => "Hide focus check",
            Self::Focus => "Focus check",
            Self::OnTop if v.tools.top => "Normal Window Level",
            Self::OnTop => "Always on Top",
            Self::CopyPath => "Copy File Path",
            Self::Wallpaper => "Set as Desktop Wallpaper…",
        }
    }
    pub(super) fn enabled(self, v: &Viewer) -> bool {
        if v.slideshow.is_some() || v.tools.grid.is_some() {
            return false;
        }
        match self {
            Self::SaveEditable => {
                v.can_save_project()
                    && v.file.is_some()
                    && v.original.is_some()
                    && (!v.local_editable_current() || v.legacy_editable())
            }
            Self::RestoreEditable | Self::RevealEditable | Self::DeleteEditable => {
                v.can_transform_image() && v.local.editable.is_some()
            }
            Self::FitWidth | Self::FitHeight => v.can_transform_image(),
            Self::Magnifier | Self::Picker => {
                v.can_transform_image()
                    && v.reference.is_none()
                    && v.tools.split.is_none()
                    && v.animation.is_none()
            }
            Self::Borderless => true,
            Self::SaveLocal => v.can_save_local(),
            Self::RestoreLocal | Self::DeleteLocal => {
                v.can_transform_image()
                    && v.local.available.is_some()
                    && (matches!(self, Self::DeleteLocal) || !v.local_png_current())
            }
            Self::Split => {
                v.tools.split.is_some()
                    || (v.can_transform_image()
                        && v.tools.original.is_some()
                        && (v.has_pixel_edits() || v.canvas.angle != 0.)
                        && v.reference.is_none()
                        && !v.tools.review.active)
            }
            #[cfg(mac_app_store)]
            Self::Grid if v.store.denied => v.picture.is_some(),
            Self::Grid => v.entries.last().is_some_and(|e| !e.directory),
            Self::Review => {
                v.tools.review.active || (v.picture.is_some() && v.current_index().is_some())
            }
            Self::Resume => {
                !v.browse.private && !v.tools.review.active && v.extras.resume.is_some()
            }
            Self::Rejected => v.tools.review.rejected_count > 0,
            Self::Organize => v
                .folder
                .as_deref()
                .is_some_and(|p| !crate::archive::is_archive(p)),
            Self::OnTop => true,
            Self::CopyPath => v.file.is_some(),
            Self::Focus => {
                v.tools.focus.is_some()
                    || v.picture.is_some() && v.animation.is_none() && v.tools.split.is_none()
            }
            Self::Overlay => v.file.is_some() || v.tools.info,
            Self::Adjustments => v.can_toggle_adjustments(),
            Self::Wallpaper => v.file.is_some() && v.picture.is_some(),
        }
    }
    pub(super) fn run(self, v: &mut Viewer, ctx: &egui::Context) {
        if !self.enabled(v) {
            return;
        }
        match self {
            Self::FitWidth | Self::FitHeight => v.canvas.fit_axis(matches!(self, Self::FitWidth)),
            Self::Magnifier => {
                v.tools.magnifier.toggle();
                v.tools.clear_picker();
            }
            Self::Picker => {
                v.tools.magnifier.close();
                v.tools.pipette = !v.tools.pipette;
            }
            Self::Borderless => {
                if let Some((browser, info)) = v.tools.borderless.take() {
                    v.browser = browser;
                    v.info.visible = info;
                    if info && v.info.loaded.is_none() {
                        v.read_info();
                    }
                } else {
                    v.tools.borderless = Some((v.browser, v.info.visible));
                    v.browser = false;
                    v.info.visible = false;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                    v.tools.borderless.is_none(),
                ));
            }
            Self::SaveLocal | Self::RestoreLocal => {
                v.local_version(ctx, matches!(self, Self::SaveLocal))
            }
            Self::SaveEditable | Self::RestoreEditable => {
                v.editable_version(ctx, matches!(self, Self::SaveEditable))
            }
            Self::RevealEditable => v.reveal_local(true),
            Self::DeleteEditable => v.local.pending_delete = v.local.editable.clone(),
            Self::DeleteLocal => v.local.pending_delete = v.local.available.clone(),
            Self::Organize => v.organizer = Some(Default::default()),
            Self::Split => {
                if v.tools.split.take().is_none() {
                    v.tools.magnifier.close();
                    v.tools.split = Some(0.5);
                }
            }
            Self::Grid => v.toggle_grid(),
            Self::Review => v.toggle_review(),
            Self::Resume => {
                if !v.guard_edits(super::Destination::Resume) {
                    v.resume_review();
                }
            }
            Self::Rejected => v.show_rejected(),
            Self::Focus => {
                if v.tools.focus.take().is_none() {
                    v.tools.focus = Some(super::focus_check::Peaking::new(ctx));
                    v.flash_caption("Focus check");
                }
            }
            Self::Adjustments => v.toggle_adjustments(ctx),
            Self::Overlay => {
                v.tools.info = !v.tools.info;
                if v.tools.info && v.info.loaded.is_none() && v.info.overlay.is_none() {
                    v.read_info()
                }
            }
            Self::OnTop => {
                v.tools.top = !v.tools.top;
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if v.tools.top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }));
            }
            Self::CopyPath => {
                if let Some(path) = v.file.as_ref() {
                    ctx.copy_text(crate::archive::source(path).to_string_lossy().into_owned());
                    v.flash_caption("Copied");
                }
            }
            Self::Wallpaper => v.tools.wallpaper = true,
        }
    }
    pub(super) fn item(self, v: &mut Viewer, ui: &mut egui::Ui) {
        let (icon, key) = match self {
            Self::FitWidth => (Icon::FitWidth, ""),
            Self::FitHeight => (Icon::FitHeight, ""),
            Self::Magnifier => (Icon::Magnifier, "M"),
            Self::Picker => (Icon::ColorPicker, "K"),
            Self::Borderless => (Icon::Fullscreen, "F9"),
            Self::Organize | Self::RevealEditable => (Icon::OpenFolder, ""),
            Self::SaveLocal | Self::SaveEditable => (Icon::Save, ""),
            Self::RestoreEditable if v.resume_local_edit() => (Icon::Area, ""),
            Self::RestoreLocal | Self::RestoreEditable => (Icon::Undo, ""),
            Self::DeleteLocal | Self::DeleteEditable => (Icon::Trash, ""),
            Self::Split => (Icon::FlipHorizontal, "Shift+O"),
            Self::Grid => (Icon::Grid, "G"),
            Self::Review => (Icon::Play, "R"),
            Self::Resume if !self.enabled(v) => return,
            Self::Resume => (Icon::Play, ""),
            Self::Rejected => (Icon::OpenFolder, ""),
            Self::Overlay => (Icon::Info, "I"),
            Self::Adjustments => {
                if chrome::menu_toggle(
                    ui,
                    Icon::LightColor,
                    self.label(v),
                    self.enabled(v),
                    v.adjustments_visible(ui.ctx()),
                ) {
                    self.run(v, ui.ctx());
                }
                return;
            }
            Self::Focus => (Icon::Focus, "H"),
            Self::OnTop => (Icon::Fullscreen, ""),
            Self::CopyPath => (Icon::Copy, ""),
            Self::Wallpaper => (Icon::OpenImage, ""),
        };
        // Capture the anchor before menu_item closes its parent popup. Other
        // commands (including the hamburger menu) must not reuse a stale click.
        let anchor = v.image_menu_anchor.filter(|_| {
            matches!(self, Self::Magnifier)
                && v.tools
                    .image_menu_id
                    .is_some_and(|id| egui::Popup::is_id_open(ui.ctx(), id))
        });
        if chrome::menu_item(
            ui,
            icon,
            self.label(v),
            self.enabled(v),
            v.bindings.label(key),
        ) {
            self.run(v, ui.ctx());
            if let Some(point) = anchor
                && v.tools.magnifier.active()
            {
                v.tools.magnifier.place_at(point);
            }
        }
    }
}

impl Tools {
    fn clear_picker(&mut self) {
        self.pipette = false;
        self.picker_key_at = None;
    }
}

pub(super) fn tapped(ctx: &egui::Context, key: Key) -> bool {
    tapped_with(ctx, key, egui::Modifiers::NONE)
}

fn tapped_with(ctx: &egui::Context, key: Key, required: egui::Modifiers) -> bool {
    ctx.input(|input| {
        input.events.iter().any(|event| {
            matches!(event, egui::Event::Key {
                key: k, pressed: true, repeat: false, modifiers, ..
            } if *k == key && *modifiers == required)
        })
    })
}

impl Viewer {
    // Let the existing shortcut handlers run for the two photo menus only.
    // Folder, thumbnail and control popups keep their own keyboard handling.
    pub(super) fn photo_menu_open(&self, ctx: &egui::Context) -> bool {
        egui::Popup::is_id_open(ctx, chrome::more_menu_id())
            || self
                .tools
                .image_menu_id
                .is_some_and(|id| egui::Popup::is_id_open(ctx, id))
    }

    pub(super) fn dismiss_menu_for_shortcut(&self, ctx: &egui::Context) {
        use egui::{Event, Key::*, Modifiers};
        if !self.photo_menu_open(ctx) {
            return;
        }
        // Leave menu navigation (including arrows, Enter and Esc) to egui.
        let shortcut = ctx.input(|i| {
            i.events.iter().any(|event| match event {
                Event::Copy | Event::Paste(_) => true,
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => {
                    if modifiers.alt {
                        return false;
                    }
                    if modifiers.command {
                        return matches!(key, S | Z | Plus | Equals | Minus | Num0 | Num1)
                            || (!modifiers.shift
                                && matches!(key, C | V | F | K | O | P | Y | Comma));
                    }
                    if *modifiers == Modifiers::SHIFT {
                        return matches!(key, O | Plus | Equals);
                    }
                    modifiers.is_none()
                        && (matches!(
                            key,
                            Num0 | Num1 | Plus | Equals | Minus | Q | M | O | F1 | F9 | F11
                        ) || self.bindings.contains(*key)
                            || (self.tools.review.active && matches!(key, X | Backspace)))
                }
                _ => false,
            })
        });
        if shortcut {
            egui::Popup::close_all(ctx);
        }
    }

    pub(super) fn finish_tool_keys(&mut self, ctx: &egui::Context) {
        // A dialog or a focus change may intercept the key-up event.
        if self.tools.magnifier.temporary()
            && (!ctx.input(|i| i.focused)
                || !Tool::Magnifier.enabled(self)
                || self.image_dialog_open()
                || self.settings_open
                || super::native_menu::text_focused(ctx)
                || egui::Popup::is_any_open(ctx))
        {
            self.tools.magnifier.cancel_hold();
        }
        if let Some(start) = self.tools.picker_key_at
            && ctx.input(|i| !i.focused || !i.key_down(self.bindings.key(Key::K)))
        {
            // A tap arms one sample. Holding K keeps the existing momentary
            // multi-sample mode and releasing it dismisses the picker.
            if ctx.input(|i| !i.focused || i.time - start >= 0.35) {
                self.tools.pipette = false;
            }
            self.tools.picker_key_at = None;
        }
    }

    pub(super) fn view_menu(&mut self, ui: &mut egui::Ui, scope: chrome::MenuScope) {
        chrome::submenu(ui, Icon::View, "View", |ui| {
            ui.set_min_width(204.);
            let has_picture = self.picture.is_some();
            if chrome::menu_item(ui, Icon::ZoomIn, "Zoom In", has_picture, "") {
                self.canvas.step_zoom(1.25);
            }
            if chrome::menu_item(ui, Icon::ZoomOut, "Zoom Out", has_picture, "") {
                self.canvas.step_zoom(0.8);
            }
            if chrome::menu_item(ui, Icon::Fit, "Fit Image", has_picture, "0") {
                self.canvas.fit();
            }
            if chrome::menu_item(ui, Icon::Actual, "Actual Pixels", has_picture, "1") {
                self.canvas.set_zoom(1.);
            }
            let tools: &[Tool] = match scope {
                chrome::MenuScope::Main => &Tool::VIEW,
                chrome::MenuScope::Image => &Tool::IMAGE_VIEW,
            };
            let mut first = true;
            for &tool in tools {
                if scope == chrome::MenuScope::Image && !tool.enabled(self) {
                    continue;
                }
                if first {
                    ui.separator();
                    first = false;
                }
                tool.item(self, ui);
            }
        });
    }
    pub(super) fn extra_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.tools.grid.is_some() {
            if tapped(ctx, Key::Escape)
                && self
                    .tools
                    .grid
                    .as_mut()
                    .is_some_and(|g| g.selection.clear())
            {
                return true;
            }
            if tapped(ctx, self.bindings.key(Key::G)) || tapped(ctx, Key::Escape) {
                self.toggle_grid()
            }
            return true;
        }
        if Tool::Magnifier.enabled(self) {
            if self.tools.magnifier.active() && tapped(ctx, Key::Escape) {
                self.tools.magnifier.close();
                return true;
            }
            if self.tools.magnifier.key_input(ctx, Key::M) {
                self.tools.clear_picker();
                return true;
            }
        }
        if tapped(ctx, self.bindings.key(Key::K)) && Tool::Picker.enabled(self) {
            Tool::Picker.run(self, ctx);
            self.tools.picker_key_at = ctx.input(|i| {
                (self.tools.pipette && i.key_down(self.bindings.key(Key::K))).then_some(i.time)
            });
            return true;
        }
        if self.tools.pipette && tapped(ctx, Key::Escape) {
            self.tools.clear_picker();
            return true;
        }
        if tapped(ctx, Key::F9) || (self.tools.borderless.is_some() && tapped(ctx, Key::Escape)) {
            Tool::Borderless.run(self, ctx);
            return true;
        }
        if self.tools.focus.is_some() && tapped(ctx, Key::Escape) {
            self.tools.focus = None;
            return true;
        }
        if self.tools.split.is_some() && tapped(ctx, Key::Escape) {
            self.tools.split = None;
            return true;
        }
        if tapped_with(ctx, Key::O, egui::Modifiers::SHIFT) {
            Tool::Split.run(self, ctx);
            return true;
        }
        for (key, tool) in [
            (Key::G, Tool::Grid),
            (Key::R, Tool::Review),
            (Key::I, Tool::Overlay),
            (Key::H, Tool::Focus),
        ] {
            if tapped(ctx, self.bindings.key(key)) {
                tool.run(self, ctx);
                return true;
            }
        }
        self.tools.review.active && self.review_keys(ctx)
    }
    pub(super) fn tool_dialog(&self) -> bool {
        self.tools.reset || self.tools.wallpaper
    }
    pub(super) fn show_tool_dialog(&mut self, ctx: &egui::Context) {
        let reset = self.tools.reset;
        if !self.tool_dialog() {
            return;
        }
        let mut accept = false;
        let response = egui::Modal::new("original-preview".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(240., 356.));
                super::panel_ui::dialog_heading(
                    ui,
                    tr(if reset {
                        "Revert to Original"
                    } else {
                        "Set as Desktop Wallpaper…"
                    }),
                );
                ui.add_space(6.);
                if let Some(tex) = &self.tools.original {
                    let bounds = vec2(
                        ui.available_width(),
                        (ctx.content_rect().height() * 0.36).min(230.),
                    );
                    ui.vertical_centered(|ui| {
                        ui.image((
                            tex.id(),
                            tex.size_vec2() * (bounds / tex.size_vec2()).min_elem(),
                        ));
                        ui.weak(tr("Original"));
                        if let Some(file) = &self.file {
                            ui.add(egui::Label::new(path_name(file)).truncate());
                        }
                    });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    accept = ui
                        .add(if reset {
                            ActionButton::new(Glyph::Refresh, "Reset")
                        } else {
                            ActionButton::new(Glyph::Check, "Apply").active(true)
                        })
                        .clicked();
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close()
                    }
                });
            });
        if accept || response.should_close() {
            self.tools.reset = false;
            self.tools.wallpaper = false;
        }
        if accept {
            if reset {
                self.revert_image(ctx)
            } else if let Some(p) = self.file.as_deref() {
                let result = crate::desktop::wallpaper(p)
                    .map(|_| tr("Desktop wallpaper updated").to_owned());
                self.report(result);
            }
        }
    }
    pub(super) fn original_held(&self, ctx: &egui::Context) -> bool {
        self.tools.original.is_some()
            && (self.has_pixel_edits() || self.canvas.angle != 0.)
            && !self.settings_open
            && !self.image_dialog_open()
            && !super::native_menu::text_focused(ctx)
            && !egui::Popup::is_any_open(ctx)
            && ctx.input(|i| i.focused && i.modifiers.is_none() && i.key_down(Key::O))
    }
    pub(super) fn show_original(&self, ui: &mut egui::Ui) {
        if let (Some(original), Some(texture)) = (&self.original, &self.tools.original) {
            let rect = ui.available_rect_before_wrap();
            let mut canvas = super::Canvas::default();
            if self
                .picture
                .as_ref()
                .is_some_and(|(im, _)| im.pixels.dimensions() == original.pixels.dimensions())
            {
                canvas.sync_view(&self.canvas);
            }
            let size = [original.pixels.width(), original.pixels.height()];
            canvas.paint_still(ui, texture.id(), size);
            pill(ui, rect.center_top() + vec2(0., 26.), tr("Original"), 1.);
        }
    }
    pub(super) fn paint_hud(&mut self, ui: &egui::Ui, view: Rect) {
        let ctx = ui.ctx();
        let showing = self.tools.info && self.slideshow.is_none() && view.width() > 120.;
        let t = ctx.animate_bool_with_time(ui.id().with("image-overlay"), showing, 0.16);
        if t > 0.
            && let (Some(path), Some((image, _))) = (&self.file, &self.picture)
        {
            use super::browse::MatchPhoto;
            let mut lines = vec![(path_name(path), None)];
            let mut clicked = None;
            let (w, h) = self.original.as_ref().unwrap_or(image).pixels.dimensions();
            let mut details = format!("{w} × {h}  ·  {}", image.format);
            let resolution = Some(MatchPhoto::Dimensions([w, h]));
            let metadata = self
                .info
                .loaded
                .as_ref()
                .map(|m| (m.byte_len, &m.details))
                .or_else(|| self.info.overlay.as_ref().map(|m| (m.byte_len, &m.details)));
            if let Some((bytes, tags)) = metadata {
                details.push_str(&format!("  ·  {}", bytes_label(bytes)));
                lines.push((details, resolution));
                let get = |label: &str| {
                    tags.iter()
                        .find(|(k, _)| k == label)
                        .map(|(_, s)| s.as_str())
                };
                if let Some((tag, model)) = ["Camera model", "Camera make"]
                    .into_iter()
                    .find_map(|tag| get(tag).map(|v| (tag, v)))
                {
                    lines.push((
                        model.to_owned(),
                        Some(MatchPhoto::Camera(tag.into(), model.to_owned())),
                    ));
                }
                let shot = ["Focal length", "Aperture", "Exposure", "ISO"]
                    .into_iter()
                    .filter_map(get)
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                if !shot.is_empty() {
                    lines.push((shot, None))
                }
                if let Some(date) = get("Date taken") {
                    lines.push((date.replacen(':', "-", 2), MatchPhoto::day(date)))
                }
            } else {
                lines.push((details, resolution))
            }
            let width = (view.width() - 24.).min(315.);
            lines.truncate(((view.height() - 40.).max(0.) / 19.) as usize);
            if !lines.is_empty() {
                let rect = Rect::from_min_size(
                    view.left_top() + vec2(12., 12.),
                    vec2(width, lines.len() as f32 * 19. + 18.),
                );
                let p = ui.painter().with_clip_rect(view);
                p.rect_filled(
                    rect,
                    13,
                    ui.visuals().window_fill().gamma_multiply(0.93 * t),
                );
                p.rect_stroke(
                    rect,
                    13,
                    (1., ui.visuals().window_stroke.color.gamma_multiply(t)),
                    egui::StrokeKind::Inside,
                );
                for (n, (line, criterion)) in lines.iter().enumerate() {
                    let r = Rect::from_min_size(
                        rect.min + vec2(13., 9. + 19. * n as f32),
                        vec2(width - 26., 19.),
                    );
                    let mut ink = ui.visuals().text_color();
                    if let Some(m) = criterion
                        && showing
                        && !self.tools.pipette
                        && !self.tools.magnifier.active()
                        && self.reference.is_none()
                        && self.crop.is_none()
                    {
                        let selected = self.browse.scope.filter.exact.as_ref() == Some(m);
                        let hit = ui
                            .interact(r, ui.id().with(("capture-match", n)), egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{} · {}",
                                tr(if selected { "Reset" } else { "Filter" }),
                                m.label()
                            ));
                        if selected || hit.hovered() {
                            p.rect_filled(
                                r.expand2(vec2(5., 0.)),
                                4.,
                                ui.visuals().selection.bg_fill,
                            );
                            ink = ui.visuals().selection.stroke.color;
                        }
                        if hit.clicked() {
                            clicked = Some(m.clone());
                        }
                    }
                    super::panel_ui::clipped_text(
                        ui,
                        r,
                        line,
                        if n == 0 { 14. } else { 12. },
                        ink.gamma_multiply(t),
                    );
                }
            }
            if let Some(m) = clicked {
                self.match_photo(m);
            }
        }
        if self.tools.zoom != self.canvas.zoom {
            self.tools.zoom = self.canvas.zoom;
            self.tools.zoom_at = Some(Instant::now());
        }
        if let Some(at) = self.tools.zoom_at {
            let left = 0.92 - at.elapsed().as_secs_f32();
            if left > 0. {
                pill(
                    ui,
                    view.center_bottom()
                        - vec2(
                            0.,
                            if self.layout == crate::layout::Layout::FloatingControls
                                && !self.tools.review.active
                            {
                                89.
                            } else {
                                36.
                            },
                        ),
                    &format!("{:.0}%", self.canvas.zoom_ratio() * 100.),
                    (left * 5.).min(1.),
                );
                ctx.request_repaint_after(Duration::from_millis(24));
            } else {
                self.tools.zoom_at = None
            }
        }
    }
    pub(super) fn reset_view_feedback(&mut self) {
        self.tools.original = None;
        self.tools.split = None;
        self.tools.zoom_at = None;
        self.tools.zoom = self.canvas.zoom;
    }
}
pub(crate) fn pill(ui: &egui::Ui, center: egui::Pos2, text: &str, alpha: f32) {
    let p = ui.painter();
    let galley = p.layout_no_wrap(
        text.into(),
        egui::FontId::proportional(13.),
        ui.visuals().text_color().gamma_multiply(alpha),
    );
    let rect = Rect::from_center_size(center, galley.size() + Vec2::new(24., 12.));
    p.rect_filled(rect, 14, ui.visuals().window_fill().gamma_multiply(alpha));
    p.galley(rect.min + vec2(12., 6.), galley, ui.visuals().text_color());
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2};

    fn magnifier_viewer(ctx: &egui::Context) -> Viewer {
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        assert!(!Tool::Magnifier.enabled(&v));
        let photo = std::sync::Arc::new(super::super::Decoded {
            pixels: image::RgbaImage::new(720, 480),
            format: "PNG".into(),
        });
        let texture = super::super::load_texture(ctx, "test", &photo.pixels);
        v.picture = Some((photo, texture));
        v
    }

    #[test]
    fn photo_menu_offers_magnifier_under_view_and_applied_adjustments_directly() {
        let ctx = egui::Context::default();
        let mut v = magnifier_viewer(&ctx);
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 650.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
                },
            )
        };
        let label = |v: &mut Viewer, name: &str| {
            for _ in 0..4 {
                frame(v, vec![]);
            }
            frame(v, vec![])
                .shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Text(text) if text.galley.text() == name => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let click = |v: &mut Viewer, pos, button| {
            frame(v, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    v,
                    vec![Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        };
        frame(&mut v, vec![]);
        let at = pos2(328., 253.);
        let choose = |v: &mut Viewer, name, submenu: bool| {
            click(v, at, PointerButton::Secondary);
            assert_eq!(v.image_menu_anchor, Some(at));
            if submenu {
                let view = label(v, "View");
                frame(v, vec![Event::PointerMoved(view)]);
            }
            let entry = label(v, name);
            click(v, entry, PointerButton::Primary);
            assert!(v.canvas.zoom.is_none());
            assert!(!egui::Popup::is_any_open(&ctx));
        };
        for (name, active) in [("Magnifier", true), ("Hide Magnifier", false)] {
            choose(&mut v, name, true);
            assert_eq!(v.tools.magnifier.active(), active);
            if active {
                assert_eq!(v.tools.magnifier.center, Some(at));
            }
        }
        assert!(Tool::VIEW.iter().any(|t| matches!(t, Tool::Adjustments)));
        assert!(
            !Tool::IMAGE_VIEW
                .iter()
                .any(|t| matches!(t, Tool::Adjustments))
        );
        assert!(!Tool::Adjustments.enabled(&v));
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Blur);
        v.edit_history.editable = Some((
            std::sync::Arc::downgrade(&v.picture.as_ref().unwrap().0),
            Box::new(v.crop.take().unwrap()),
        ));
        v.editing_image = false;
        let before = v.adjustments_visible(&ctx);
        for visible in [!before, before] {
            choose(&mut v, "Applied adjustments", false);
            assert_eq!(v.adjustments_visible(&ctx), visible);
        }
    }

    #[test]
    fn magnifier_shortcut_handles_taps_holds_and_interrupted_gestures() {
        let ctx = egui::Context::default();
        let mut v = magnifier_viewer(&ctx);
        let frame = |v: &mut Viewer, time, key, down: &[bool]| {
            let events = down
                .iter()
                .map(|&pressed| Event::Key {
                    key,
                    physical_key: None,
                    modifiers: Modifiers::NONE,
                    pressed,
                    repeat: false,
                })
                .collect();
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| v.shortcuts(ctx),
            );
        };
        let tap = &[true, false];
        let more = chrome::more_menu_id();
        egui::Popup::open_id(&ctx, more);
        frame(&mut v, 1., Key::M, tap);
        assert!(!v.photo_menu_open(&ctx) && v.tools.magnifier.active());
        frame(&mut v, 1.1, Key::Escape, tap);
        assert!(!v.tools.magnifier.active());
        frame(&mut v, 2., Key::M, &[true]);
        frame(&mut v, 2.5, Key::M, &[]);
        assert!(v.tools.magnifier.active());
        frame(&mut v, 2.6, Key::M, &[false]);
        assert!(!v.tools.magnifier.active());
        frame(&mut v, 3., Key::M, &[true]);
        v.settings_open = true;
        frame(&mut v, 3.1, Key::M, &[false]);
        frame(&mut v, 3.2, Key::M, tap);
        v.settings_open = false;
        assert!(!v.tools.magnifier.active());
        frame(&mut v, 4., Key::K, tap);
        assert!(v.tools.pipette);
        frame(&mut v, 4.1, Key::M, tap);
        assert!(v.tools.magnifier.active() && !v.tools.pipette);
        frame(&mut v, 4.2, Key::K, tap);
        assert!(!v.tools.magnifier.active() && v.tools.pipette);
        frame(&mut v, 4.3, Key::Escape, tap);
        frame(&mut v, 4.4, Key::M, tap);
        assert!(v.tools.magnifier.active());
        frame(&mut v, 4.5, Key::M, &[true]);
        frame(&mut v, 5., Key::M, &[false]);
        assert!(v.tools.magnifier.active() && !v.tools.magnifier.temporary());
        frame(&mut v, 5.1, Key::M, tap);
        assert!(!v.tools.magnifier.active());
        v.tools.split = Some(0.5);
        frame(&mut v, 5.2, Key::M, tap);
        assert!(!v.tools.magnifier.active());
    }

    #[test]
    fn grid_review_and_original_respect_edits_and_do_not_write_files() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let files = ["one.png", "two.png", "three.png"].map(|name| {
            let p = dir.path().join(name);
            image::RgbaImage::new(128, 72).save(&p).unwrap();
            p
        });
        let original = std::fs::read(&files[0]).unwrap();
        let wait = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading {
                v.receive(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(!v.error, "{}", v.status);
        };
        let press = |v: &mut Viewer, key| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 540.))),
                ..Default::default()
            };
            for pressed in [false, true] {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                if ctx.current_pass_index() == 0 {
                    v.shortcuts(ctx)
                }
                v.workspace(ctx);
            });
        };
        v.open_input(&ctx, files.to_vec());
        wait(&mut v);
        let layout = v.layout;
        press(&mut v, Key::G);
        assert!(v.tools.grid.is_some());
        press(&mut v, Key::ArrowRight);
        press(&mut v, Key::Escape);
        assert!(v.tools.grid.is_none() && v.layout == layout);
        assert_eq!(v.file.as_ref(), Some(&files[0]));
        press(&mut v, Key::I);
        assert!(v.tools.info);
        let start = Instant::now();
        while v.info.overlay.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(v.info.loaded.is_none() && v.info.draft.is_none());
        assert_eq!(
            v.info.overlay.as_ref().unwrap().byte_len,
            original.len() as u64
        );
        v.set_info_visible(true);
        while v.info.loaded.is_none() {
            v.receive(&ctx);
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        v.set_info_visible(false);
        press(&mut v, Key::R);
        assert!(v.tools.review.active);
        v.canvas.angle = 90.;
        press(&mut v, Key::O);
        assert!(v.original_held(&ctx));
        press(&mut v, Key::X);
        assert!(v.pending_leave.is_some() && v.tools.review.rejects.is_empty());
        v.cancel_leaving();
        assert_eq!(v.canvas.angle, 90.);
        v.canvas.angle = 0.;
        press(&mut v, Key::P);
        wait(&mut v);
        assert!(v.browse.picks.contains(&files[0]));
        assert_eq!(v.file.as_ref(), Some(&files[1]));
        press(&mut v, Key::X);
        wait(&mut v);
        assert!(v.tools.review.rejects.contains(&files[1]));
        assert_eq!(v.file.as_ref(), Some(&files[2]));
        press(&mut v, Key::Backspace);
        wait(&mut v);
        assert!(v.tools.review.rejects.is_empty());
        assert_eq!(v.file.as_ref(), Some(&files[1]));
        press(&mut v, Key::Escape);
        assert!(!v.tools.review.active);
        press(&mut v, Key::G);
        press(&mut v, Key::End);
        press(&mut v, Key::Enter);
        wait(&mut v);
        assert_eq!(v.file.as_ref(), Some(&files[2]));
        assert_eq!(std::fs::read(&files[0]).unwrap(), original);
    }
}
