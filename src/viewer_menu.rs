//! Native menus for the main viewer window.
use super::{ExportKind, OpenTarget, Reply, Viewer, files::FileAction, path_name, post};
use crate::chrome::EditAction;
use eframe::egui;
use muda::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem as SystemItem, Submenu,
    accelerator::{Accelerator, CMD_OR_CTRL, Code, Modifiers},
};
use std::{path::PathBuf, sync::Arc};

#[path = "command_search.rs"]
mod command_search;
pub(super) use command_search::Search;

pub(super) const FEATURE_GUIDE_URL: &str = "https://seyir.gokcol.online/features.html";

#[derive(Clone, Copy)]
enum Command {
    Tool(super::view_tools::Tool),
    Open(OpenTarget),
    Recover,
    PasteImage,
    Pick,
    PicksOnly,
    AllPicks,
    CopyPicks,
    CreateCollage,
    OpenCollageProject,
    Batch,
    Filter,
    ShowAll,
    ClearRecent,
    Back,
    Forward,
    QuickExport,
    Private,
    Save,
    SaveAs,
    SaveProject,
    Print,
    Manage(FileAction),
    Undo,
    Redo,
    Copy,
    CopySharing,
    Metadata,
    CopyResized,
    Crop,
    Perspective,
    History,
    Reedit,
    CopyEdits,
    PasteEdits,
    EditArea,
    Resize,
    LightColor,
    Rotate(f32),
    Flip(bool),
    Revert,
    Fit,
    Actual,
    Zoom(f32),
    ZoomLock,
    Compare,
    Animation,
    Search,
    Recents,
    Area(super::region_effect::Mode, &'static str),
    Shortcuts,
    FeatureGuide,
    News,
    Updates,
    About,
    #[cfg(target_os = "macos")]
    Quit,
    Filmstrip,
    FolderBrowser,
    Properties,
    Fullscreen,
    Start,
    Pause,
    Stop,
    Playback,
    Settings,
    #[cfg(windows)]
    HideMenu,
}

const ADJUSTMENTS: Command = Command::Tool(super::view_tools::Tool::Adjustments);

impl Command {
    fn available(self, v: &Viewer) -> bool {
        // The guide opens externally, so it can be consulted mid-edit.
        if matches!(self, Self::FeatureGuide) {
            return v.picker.is_none();
        }
        #[cfg(target_os = "macos")]
        if matches!(self, Self::Quit) && v.has_preview_editor() && v.picker.is_none() {
            return true;
        }
        v.native_commands_available()
            || (matches!(
                self,
                Self::Shortcuts | Self::News | Self::About | Self::Updates
            ) && (v.about.is_some() || v.shortcuts_open)
                && v.pending_leave.is_none()
                && !v.external.confirming()
                && v.picker.is_none())
            || (matches!(self, Self::Tool(super::view_tools::Tool::Adjustments))
                && v.region_editor_open()
                && v.preview_exit.is_none()
                && v.picker.is_none())
            || (matches!(self, Self::PasteImage) && v.can_paste_into_area())
            || (matches!(self, Self::Copy) && v.region_editor_open() && v.preview_exit.is_none())
            || (matches!(self, Self::Undo | Self::Redo) && v.region_editor_open())
    }

    fn label(self, viewer: &Viewer, ctx: &egui::Context) -> &'static str {
        match crate::i18n::native(self.source_label(viewer, ctx)) {
            // Escape the mnemonic marker only for the native menus.
            "Help & tutorials" => "Help && tutorials",
            label => label,
        }
    }

    fn source_label(self, viewer: &Viewer, ctx: &egui::Context) -> &'static str {
        match self {
            Self::Metadata => "Metadata & Privacy",
            Self::Tool(tool) => tool.label(viewer),
            Self::Pick => {
                if viewer.picked() {
                    "Unpick"
                } else {
                    "Pick"
                }
            }
            Self::AllPicks => "Open Picks",
            Self::PicksOnly => {
                if viewer.browse.scope.filter.picks || viewer.browse.scope.all_picks {
                    "Show All"
                } else {
                    "Show Picks Only"
                }
            }
            Self::CopyPicks => "Copy Picks to…",
            Self::CreateCollage => super::collage::CREATE,
            Self::OpenCollageProject => super::collage::OPEN_PROJECT,
            Self::Batch => "Batch export…",
            Self::Filter => "Filter",
            Self::ShowAll => "Show All",
            Self::Back => "Back",
            Self::Forward => "Forward",
            Self::QuickExport => "Quick export…",
            Self::ClearRecent => "Clear Recent Images",
            Self::Private => {
                if viewer.browse.private {
                    "End private browsing"
                } else {
                    "Private browsing"
                }
            }
            Self::Open(target) => target.label(),
            Self::Recover => "Recover collage",
            Self::PasteImage if viewer.region_editor_open() => "Paste Image",
            Self::PasteImage => "From Clipboard",
            Self::Save => "Save Image",
            Self::SaveAs => "Save As…",
            Self::SaveProject => super::edit_project::SAVE,
            Self::Print => "Print…",
            Self::Manage(action) => action.label(),
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Copy if viewer.region_editor_open() => "Copy Selection",
            Self::Copy => "Copy Image",
            Self::CopySharing => "Copy for Sharing",
            Self::CopyResized => "Copy Resized…",
            Self::Reedit => "Re-edit Adjustments…",
            Self::CopyEdits => "Copy edits",
            Self::PasteEdits => "Paste edits",
            Self::EditArea => "Adjust Image…",
            Self::Crop => "Crop…",
            Self::Perspective => "Perspective…",
            Self::History => "Edit History",
            Self::Resize => "Resize Image…",
            Self::LightColor => "Light && Color…",
            Self::Rotate(angle) if angle < 0. => "Rotate Left 90°",
            Self::Rotate(_) => "Rotate Right 90°",
            Self::Flip(true) => "Flip Horizontal",
            Self::Revert => "Revert to Original",
            Self::Flip(false) => "Flip Vertical",
            Self::Compare if viewer.reference.is_some() => "End Compare",
            Self::Compare => "Compare Side by Side",
            Self::Animation if viewer.animation.as_ref().is_some_and(|a| !a.paused) => {
                "Pause Animation"
            }
            Self::Animation => "Play Animation",
            Self::ZoomLock if viewer.lock_zoom => "Unlock Zoom While Browsing",
            Self::ZoomLock => "Lock Zoom While Browsing",
            #[cfg(target_os = "macos")]
            Self::Quit => "Quit Seyir",
            Self::Search => "Find a command…",
            Self::Recents => "Recently viewed",
            Self::Area(_, label) => label,
            Self::Shortcuts => "Help & tutorials",
            Self::FeatureGuide => "Feature Guide",
            Self::News => "What’s New",
            Self::Updates => viewer.updates.edition.check_label(),
            Self::About => "About Seyir",
            Self::Fit => "Fit Image",
            Self::Actual => "Actual Pixels",
            Self::Zoom(factor) if factor > 1. => "Zoom In",
            Self::Zoom(_) => "Zoom Out",
            Self::Filmstrip if viewer.strip_visible() => "Hide Filmstrip",
            Self::Filmstrip => "Show Filmstrip",
            Self::FolderBrowser if viewer.browser => "Hide Folder Browser",
            Self::FolderBrowser => "Show Folder Browser",
            Self::Properties if viewer.info.visible => "Hide Image Properties",
            Self::Properties => "Show Image Properties",
            Self::Fullscreen if ctx.input(|i| i.viewport().fullscreen == Some(true)) => {
                "Exit Full Screen"
            }
            Self::Fullscreen => "Full Screen",
            Self::Start => "Start Slideshow",
            Self::Pause if viewer.slideshow.as_ref().is_some_and(|s| s.paused) => {
                "Resume Slideshow"
            }
            Self::Pause => "Pause Slideshow",
            Self::Stop => "End Slideshow",
            Self::Playback => "Playback Settings…",
            Self::Settings => "Settings…",
            #[cfg(windows)]
            Self::HideMenu => "Hide Menu Bar",
        }
    }

    fn shortcut(self) -> Option<Accelerator> {
        let (modifiers, key) = match self {
            Self::Open(OpenTarget::Image) => (CMD_OR_CTRL, Code::KeyO),
            Self::Save => (CMD_OR_CTRL, Code::KeyS),
            Self::SaveAs => (CMD_OR_CTRL | Modifiers::SHIFT, Code::KeyS),
            Self::Print => (CMD_OR_CTRL, Code::KeyP),
            Self::Undo => (CMD_OR_CTRL, Code::KeyZ),
            Self::Redo if cfg!(target_os = "macos") => (CMD_OR_CTRL | Modifiers::SHIFT, Code::KeyZ),
            Self::Redo => (CMD_OR_CTRL, Code::KeyY),
            Self::Copy => (CMD_OR_CTRL, Code::KeyC),
            Self::PasteImage => (CMD_OR_CTRL, Code::KeyV),
            Self::Settings => (CMD_OR_CTRL, Code::Comma),
            #[cfg(target_os = "macos")]
            Self::Quit => (CMD_OR_CTRL, Code::KeyQ),
            Self::Search => (CMD_OR_CTRL, Code::KeyK),
            Self::Shortcuts => (Modifiers::empty(), Code::F1),
            Self::Fullscreen => (Modifiers::empty(), Code::F11),
            _ => return None,
        };
        Some(Accelerator::new(modifiers, key))
    }

    fn enabled(self, v: &Viewer, ctx: &egui::Context, editing_text: bool) -> bool {
        let picture = v.picture.is_some();
        let show = v.slideshow.is_some();
        match self {
            #[cfg(target_os = "macos")]
            Self::Quit => true,
            Self::Compare => !show && ((picture && v.file.is_some()) || v.reference.is_some()),
            Self::Animation => !show && v.animation.is_some() && !v.has_pixel_edits(),
            Self::ZoomLock => !show,
            Self::Shortcuts
            | Self::FeatureGuide
            | Self::News
            | Self::Updates
            | Self::About
            | Self::Settings
            | Self::Playback => true,
            Self::Tool(tool) => tool.enabled(v),
            Self::Pick => picture && v.file.is_some() && !show,
            Self::AllPicks => !show && !v.browse.picks.is_empty(),
            Self::PicksOnly | Self::Filter => !show && v.folder.is_some(),
            Self::ShowAll => !show && v.browse.scope.active(),
            Self::Batch => !show && v.can_batch(),
            Self::CreateCollage => !show,
            Self::OpenCollageProject => OpenTarget::Project.enabled(v),
            Self::Open(target) => target.enabled(v),
            Self::Recover => !show && !v.browse.private && v.extras.draft.is_some(),
            Self::CopyPicks => !show && v.can_copy_picks(),
            Self::Back => v.can_travel(false),
            Self::Forward => v.can_travel(true),
            Self::QuickExport => picture && !v.saving_image && v.extras.export.is_some(),
            Self::ClearRecent => !v.recents.paths().is_empty(),
            Self::Private => true,
            Self::Save => v.can_save_image() || v.pasted(),
            Self::PasteImage => !editing_text && (v.can_paste() || v.can_paste_into_area()),
            Self::SaveAs => picture && !v.saving_image,
            Self::SaveProject => v.can_save_project(),
            Self::Print => picture && !v.printing,
            Self::Manage(action) => v.can_manage_file(action),
            Self::Metadata => {
                picture
                    && !show
                    && !v.in_archive()
                    && v.file.is_some()
                    && v.can_transform_image()
                    && v.privacy.is_none()
            }
            Self::Undo | Self::Redo if v.region_editor_open() => {
                !editing_text
                    && v.area_history_available(ctx)
                    && v.crop.as_ref().is_some_and(|crop| {
                        crop.selection.can_step_area(matches!(self, Self::Redo))
                    })
            }
            Self::Undo => !editing_text && v.can_transform_image() && v.edit_history.can_undo(),
            Self::Redo => !editing_text && v.can_transform_image() && v.edit_history.can_redo(),
            Self::Copy if v.region_editor_open() => {
                !editing_text
                    && !v.copying
                    && v.area_history_available(ctx)
                    && v.crop.as_ref().is_some_and(|c| c.selection.can_extract())
            }
            Self::Copy | Self::CopyResized | Self::CopySharing => {
                !editing_text && picture && !v.copying
            }
            Self::Revert => v.can_transform_image() && v.image_edit_tools().can_revert,
            Self::Search => !editing_text,
            Self::Recents => !v.browse.private && !v.recents.paths().is_empty(),
            Self::Area(..) => v.can_transform_image(),
            Self::Reedit => v.can_reedit(),
            Self::CopyEdits => v.can_copy_edits(),
            Self::PasteEdits => v.can_transform_image() && !v.copied_edits.is_empty(),
            Self::EditArea
            | Self::Crop
            | Self::Perspective
            | Self::History
            | Self::Resize
            | Self::LightColor
            | Self::Rotate(_)
            | Self::Flip(_) => v.can_transform_image(),
            Self::Fit | Self::Actual | Self::Zoom(_) => picture,
            Self::Filmstrip => !show && ctx.input(|i| i.viewport().fullscreen != Some(true)),
            Self::FolderBrowser => {
                !show && v.folder.is_some() && ctx.input(|i| i.viewport().fullscreen != Some(true))
            }
            Self::Properties => {
                !show && v.file.is_some() && ctx.input(|i| i.viewport().fullscreen != Some(true))
            }
            Self::Fullscreen => !show,
            Self::Start => !show && v.has_slideshow_images(),
            Self::Pause | Self::Stop => show,
            #[cfg(windows)]
            Self::HideMenu => true,
        }
    }

    fn run(self, v: &mut Viewer, ctx: &egui::Context) {
        egui::Popup::close_all(ctx);
        match self {
            Self::Open(target) => v.pick(target.picker()),
            Self::Metadata => {
                if let Some(path) = v.file.clone() {
                    v.open_privacy(ctx, vec![path], None, super::privacy_panel::Mode::Edit);
                }
            }
            Self::Recover => v.recover_collage(ctx),
            Self::PasteImage => v.paste_image(ctx),
            Self::Tool(tool) => tool.run(v, ctx),
            Self::Pick => v.toggle_pick(),
            Self::PicksOnly => v.toggle_picks_only(),
            Self::AllPicks => v.open_all_picks(),
            Self::CopyPicks => v.start_copy_picks(),
            Self::CreateCollage => v.collage_from(ctx, Vec::new()),
            Self::OpenCollageProject => v.pick(OpenTarget::Project.picker()),
            Self::Batch => v.open_batch(),
            Self::Filter => v.start_filter(),
            Self::ShowAll => v.clear_scope(),
            Self::Private => v.browse.private = !v.browse.private,
            Self::Back => v.travel(false),
            Self::Forward => v.travel(true),
            Self::QuickExport => v.quick_export(),
            Self::ClearRecent => v.clear_recents(),
            Self::Save => v.confirm_save_image(),
            Self::SaveAs => v.open_export(ExportKind::SaveAs),
            Self::SaveProject => v.pick(super::PickKind::EditSave),
            Self::Print => v.print_image(ctx),
            Self::Manage(action) => v.manage_file(ctx, action),
            Self::Undo => v.apply_image_edit(ctx, EditAction::Undo),
            Self::Redo => v.apply_image_edit(ctx, EditAction::Redo),
            Self::Copy if v.region_editor_open() => v.copy_selection(ctx),
            Self::Copy => v.copy(ctx, false),
            Self::CopySharing => v.copy_for_sharing(ctx),
            Self::CopyResized => v.open_export(ExportKind::Copy),
            Self::Crop => v.apply_image_edit(ctx, EditAction::Crop),
            Self::Perspective => v.apply_image_edit(ctx, EditAction::Perspective),
            Self::History => v.apply_image_edit(ctx, EditAction::History),
            Self::Reedit => v.reedit(ctx),
            Self::CopyEdits => v.copy_edits(),
            Self::PasteEdits => v.paste_edits(ctx),
            Self::EditArea => v.apply_image_edit(ctx, EditAction::EditArea),
            Self::Resize => v.apply_image_edit(ctx, EditAction::Resize),
            Self::LightColor => v.apply_image_edit(ctx, EditAction::LightColor),
            Self::Flip(true) => v.apply_image_edit(ctx, EditAction::FlipHorizontal),
            Self::Flip(false) => v.apply_image_edit(ctx, EditAction::FlipVertical),
            Self::Revert => v.apply_image_edit(ctx, EditAction::Revert),
            Self::Rotate(angle) => {
                let before = v.canvas.angle;
                v.canvas.rotate_by(angle);
                v.finish_edit_controls(ctx, before, None);
            }
            #[cfg(target_os = "macos")]
            Self::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Self::Compare => v.toggle_comparison(),
            Self::Animation => v.toggle_animation(),
            Self::ZoomLock => v.toggle_zoom_lock(),
            Self::Search => v.tools.search = Some(Default::default()),
            Self::Recents => v.tools.recents = true,
            Self::Area(mode, _) => {
                v.start_region_effect(ctx, mode);
                if mode == super::region_effect::Mode::Paste && v.can_paste_into_area() {
                    v.paste_image(ctx);
                }
            }
            Self::Shortcuts => {
                v.about = None;
                v.shortcuts_open = true;
            }
            Self::FeatureGuide => ctx.open_url(egui::OpenUrl::new_tab(FEATURE_GUIDE_URL)),
            Self::News | Self::About => {
                v.shortcuts_open = false;
                v.about = Some(if matches!(self, Self::News) {
                    super::about::Page::News
                } else {
                    super::about::Page::Overview
                });
            }
            Self::Updates => v.open_updates(ctx),
            Self::Fit => v.canvas.fit(),
            Self::Actual => v.canvas.set_zoom(1.),
            Self::Zoom(factor) => v.canvas.step_zoom(factor),
            Self::Filmstrip => v.toggle_strip(),
            Self::FolderBrowser => v.set_browser_visible(!v.browser),
            Self::Properties => v.toggle_info(),
            Self::Fullscreen => v.toggle_fullscreen(ctx),
            Self::Start => v.start_slideshow(ctx),
            Self::Pause => v.toggle_slideshow_pause(),
            Self::Stop => v.stop_slideshow(ctx),
            Self::Playback => {
                v.settings_tab = super::SettingsTab::Playback;
                v.settings_open = true;
            }
            Self::Settings => v.settings_open = true,
            #[cfg(windows)]
            Self::HideMenu => {
                if let Some(menu) = &v.menu_bar {
                    menu.set_visible(false);
                }
            }
        }
    }
}

struct Entry {
    item: MenuItem,
    command: Command,
    label: &'static str,
    enabled: bool,
}

// Keep stable command IDs while attaching only the relevant items to File.
struct SavedEditMenu {
    file: Submenu,
    position: usize,
    menu: Submenu,
    items: [(MenuItem, bool); super::view_tools::Tool::LOCAL.len()],
    attached: bool,
}

impl SavedEditMenu {
    fn sync(&mut self, v: &Viewer) -> muda::Result<()> {
        let mut position = 0;
        for ((item, shown), action) in self.items.iter_mut().zip(v.saved_edit_actions()) {
            if *shown != action.is_some() {
                if *shown {
                    self.menu.remove(item)?;
                } else {
                    self.menu.insert(item, position)?;
                }
                *shown = action.is_some();
            }
            position += usize::from(*shown);
        }
        if self.attached != (position > 0) {
            if self.attached {
                self.file.remove(&self.menu)?;
            } else {
                self.file.insert(&self.menu, self.position)?;
            }
            self.attached = position > 0;
        }
        Ok(())
    }
}

pub(super) struct MenuBar {
    root: Menu,
    system_titles: Vec<(SystemItem, &'static str)>,
    titles: Vec<(Submenu, &'static str)>,
    language: crate::i18n::Language,
    entries: Vec<Entry>,
    adjustments: CheckMenuItem,
    saved_edit: Option<SavedEditMenu>,
    recent_menu: Submenu,
    recent_paths: Vec<PathBuf>,
    recent_items: Vec<(MenuItem, PathBuf)>,
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(windows)]
    theme: muda::MenuTheme,
}

impl MenuBar {
    fn register(&mut self, command: Command, v: &Viewer, ctx: &egui::Context) -> MenuItem {
        let label = command.label(v, ctx);
        let item = MenuItem::new(label, false, command.shortcut());
        self.entries.push(Entry {
            item: item.clone(),
            command,
            label,
            enabled: false,
        });
        item
    }

    fn add(
        &mut self,
        menu: &Submenu,
        commands: &[Command],
        v: &Viewer,
        ctx: &egui::Context,
    ) -> muda::Result<()> {
        for &command in commands {
            if matches!(command, Command::Tool(super::view_tools::Tool::Adjustments)) {
                menu.append(&self.adjustments)?;
            } else {
                menu.append(&self.register(command, v, ctx))?;
            }
        }
        Ok(())
    }

    fn submenu(&mut self, title: &'static str) -> Submenu {
        let item = Submenu::new(crate::i18n::native(title), true);
        self.titles.push((item.clone(), title));
        item
    }

    fn build(&mut self, v: &Viewer, ctx: &egui::Context) -> muda::Result<()> {
        use Command::*;
        let separator = SystemItem::separator;
        #[cfg(target_os = "macos")]
        {
            let app = Submenu::new("Seyir", true);
            let hide = SystemItem::hide(Some(crate::i18n::native("Hide Seyir")));
            self.add(&app, &[About, News, Updates], v, ctx)?;
            app.append(&separator())?;
            self.add(&app, &[Settings], v, ctx)?;
            app.append_items(&[
                &separator(),
                &SystemItem::services(None),
                &separator(),
                &hide,
                &SystemItem::hide_others(None),
                &SystemItem::show_all(None),
                &separator(),
            ])?;
            self.system_titles.push((hide, "Hide Seyir"));
            // Route Cmd+Q through the same unsaved-edit check as the window close button.
            self.add(&app, &[Quit], v, ctx)?;
            self.root.append(&app)?;
        }
        let file = self.submenu("&File");
        let open = self.submenu("Open");
        self.add(&open, &OpenTarget::ALL.map(Open), v, ctx)?;
        self.add(&open, &[PasteImage, Recents], v, ctx)?;
        open.append_items(&[&separator(), &self.recent_menu])?;
        file.append(&open)?;
        self.add(&file, &[Recover], v, ctx)?;
        let picks = self.submenu("Picks");
        self.add(&picks, &[Pick, PicksOnly, AllPicks, CopyPicks], v, ctx)?;
        file.append(&picks)?;
        let collage = self.submenu("Collage");
        self.add(&collage, &[CreateCollage, OpenCollageProject], v, ctx)?;
        file.append(&collage)?;
        let history = self.submenu("History");
        self.add(&history, &[Back, Forward, Private, ClearRecent], v, ctx)?;
        file.append(&history)?;
        file.append(&separator())?;
        self.add(
            &file,
            &[Save, SaveAs, SaveProject, QuickExport, Batch],
            v,
            ctx,
        )?;
        self.saved_edit = Some(SavedEditMenu {
            file: file.clone(),
            position: file.items().len(),
            menu: self.submenu("Saved Edit"),
            items: super::view_tools::Tool::LOCAL
                .map(|tool| (self.register(Tool(tool), v, ctx), false)),
            attached: false,
        });
        file.append(&separator())?;
        self.add(&file, &super::view_tools::Tool::FILE.map(Tool), v, ctx)?;
        self.add(&file, &FileAction::ALL.map(Manage), v, ctx)?;
        file.append(&separator())?;
        self.add(&file, &[Print], v, ctx)?;
        file.append(&separator())?;
        let close = SystemItem::close_window(Some(crate::i18n::native("Close Window")));
        file.append(&close)?;
        self.system_titles.push((close, "Close Window"));

        let edit = self.submenu("&Edit");
        self.add(&edit, &[Undo, Redo], v, ctx)?;
        edit.append(&separator())?;
        self.add(
            &edit,
            &[Copy, CopySharing, CopyResized, CopyEdits, PasteEdits],
            v,
            ctx,
        )?;
        edit.append(&separator())?;
        self.add(
            &edit,
            &[
                EditArea,
                LightColor,
                Crop,
                Resize,
                Perspective,
                Reedit,
                History,
            ],
            v,
            ctx,
        )?;
        self.add(
            &edit,
            &[Rotate(-90.), Rotate(90.), Flip(true), Flip(false), Revert],
            v,
            ctx,
        )?;

        let view = self.submenu("&View");
        self.add(
            &view,
            &[Fit, Actual, Zoom(1.25), Zoom(0.8), ZoomLock],
            v,
            ctx,
        )?;
        view.append(&separator())?;
        self.add(&view, &super::view_tools::Tool::VIEW.map(Tool), v, ctx)?;
        view.append(&separator())?;
        self.add(&view, &[Compare, Animation, Filter, ShowAll], v, ctx)?;
        view.append(&separator())?;
        self.add(
            &view,
            &[FolderBrowser, Filmstrip, Properties, Fullscreen],
            v,
            ctx,
        )?;
        #[cfg(windows)]
        {
            view.append(&separator())?;
            self.add(&view, &[HideMenu, Settings], v, ctx)?;
        }
        let slideshow = self.submenu("&Slideshow");
        self.add(&slideshow, &[Start, Pause, Stop], v, ctx)?;
        slideshow.append(&separator())?;
        self.add(&slideshow, &[Playback], v, ctx)?;
        let help = self.submenu("&Help");
        self.add(&help, &[Search, Shortcuts, FeatureGuide], v, ctx)?;
        #[cfg(windows)]
        {
            self.add(&help, &[News, Updates], v, ctx)?;
            help.append(&separator())?;
            self.add(&help, &[About], v, ctx)?;
        }
        self.root
            .append_items(&[&file, &edit, &view, &slideshow, &help])?;
        Ok(())
    }

    fn sync_recents(&mut self, v: &Viewer, available: bool) {
        if self.recent_paths != v.recents.paths() {
            for (item, _) in self.recent_items.drain(..) {
                let _ = self.recent_menu.remove(&item);
            }
            self.recent_paths = v.recents.paths().to_vec();
            for path in v.recents.paths() {
                let item = MenuItem::new(path_name(path).replace('&', "&&"), true, None);
                if self.recent_menu.append(&item).is_ok() {
                    self.recent_items.push((item, path.to_owned()));
                }
            }
        }
        let enabled = available && !v.browse.private && !self.recent_items.is_empty();
        if self.recent_menu.is_enabled() != enabled {
            self.recent_menu.set_enabled(enabled);
        }
    }

    #[cfg(windows)]
    pub(super) fn visible(&self) -> bool {
        // The menu and HWND belong to the same live main window.
        unsafe { self.root.is_visible_on_hwnd(self.hwnd) }
    }

    #[cfg(windows)]
    pub(super) fn set_visible(&self, visible: bool) {
        let result = unsafe {
            if visible {
                self.root.show_for_hwnd(self.hwnd)
            } else {
                self.root.hide_for_hwnd(self.hwnd)
            }
        };
        if let Err(error) = result {
            eprintln!("Could not change menu visibility: {error}");
        }
    }
}

impl Viewer {
    pub(crate) fn install_native_menu(
        &mut self,
        creation: &eframe::CreationContext<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let ctx = &creation.egui_ctx;
        #[cfg(windows)]
        let hwnd = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(handle) = creation.window_handle()?.as_raw() else {
                return Err("The main Win32 window is unavailable".into());
            };
            handle.hwnd.get()
        };
        let mut menu = MenuBar {
            root: Menu::new(),
            titles: Vec::new(),
            system_titles: Vec::new(),
            language: crate::i18n::current(),
            entries: Vec::new(),
            adjustments: CheckMenuItem::new(ADJUSTMENTS.label(self, ctx), false, false, None),
            saved_edit: None,
            recent_menu: Submenu::new(crate::i18n::native("Recent Images"), false),
            recent_paths: Vec::new(),
            recent_items: Vec::new(),
            #[cfg(windows)]
            hwnd,
            #[cfg(windows)]
            theme: muda::MenuTheme::Auto,
        };
        menu.build(self, ctx)?;
        #[cfg(target_os = "macos")]
        menu.root.init_for_nsapp();
        #[cfg(windows)]
        {
            // eframe owns this window throughout the lifetime of the menu.
            unsafe {
                menu.root.init_for_hwnd(hwnd)?;
                menu.root.hide_for_hwnd(hwnd)?;
            }
            WINDOWS_MENU.with_borrow_mut(|slot| *slot = Some((hwnd, menu.root.clone())));
        }
        let send = post(self.sender.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |event| send(Reply::Menu(event.id)))));
        self.menu_bar = Some(menu);
        self.sync_native_menu(ctx);
        Ok(())
    }

    pub(super) fn help_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};
        use Command::*;
        ui.set_width(226.);
        for (command, icon, key) in [
            (Shortcuts, Icon::Menu, "F1"),
            (FeatureGuide, Icon::ExternalLink, ""),
            (News, Icon::File, ""),
            (Updates, Icon::History, ""),
            (About, Icon::Info, ""),
        ] {
            if matches!(command, About) {
                ui.separator();
            }
            if menu_item(ui, icon, command.source_label(self, ui.ctx()), true, key) {
                command.run(self, ui.ctx());
            }
        }
    }

    fn native_commands_available(&self) -> bool {
        self.tools.grid.is_none() && !self.settings_open && !self.image_dialog_open()
    }

    pub(super) fn sync_native_menu(&mut self, ctx: &egui::Context) {
        let Some(mut menu) = self.menu_bar.take() else {
            return;
        };
        if menu.language != crate::i18n::current() {
            menu.language = crate::i18n::current();
            for (item, title) in &menu.system_titles {
                item.set_text(crate::i18n::native(title));
            }
            for (item, title) in &menu.titles {
                item.set_text(crate::i18n::native(title));
            }
            menu.recent_menu
                .set_text(crate::i18n::native("Recent Images"));
            menu.adjustments.set_text(ADJUSTMENTS.label(self, ctx));
        }
        let available = self.native_commands_available();
        let editing_text = text_focused(ctx);
        for entry in &mut menu.entries {
            let label = entry.command.label(self, ctx);
            if label != entry.label {
                entry.item.set_text(label);
                entry.label = label;
            }
            let enabled =
                entry.command.available(self) && entry.command.enabled(self, ctx, editing_text);
            if enabled != entry.enabled {
                entry.item.set_enabled(enabled);
                entry.enabled = enabled;
            }
        }
        let enabled = ADJUSTMENTS.available(self) && ADJUSTMENTS.enabled(self, ctx, editing_text);
        if menu.adjustments.is_enabled() != enabled {
            menu.adjustments.set_enabled(enabled);
        }
        let visible = self.adjustments_visible(ctx);
        if menu.adjustments.is_checked() != visible {
            menu.adjustments.set_checked(visible);
        }
        if let Some(saved_edit) = &mut menu.saved_edit {
            let _ = saved_edit.sync(self);
        }
        menu.sync_recents(self, available);
        #[cfg(windows)]
        {
            let theme = match self.appearance {
                egui::ThemePreference::System => muda::MenuTheme::Auto,
                egui::ThemePreference::Dark => muda::MenuTheme::Dark,
                egui::ThemePreference::Light => muda::MenuTheme::Light,
            };
            if menu.theme != theme
                && unsafe { menu.root.set_theme_for_hwnd(menu.hwnd, theme) }.is_ok()
            {
                menu.theme = theme;
            }
        }
        self.menu_bar = Some(menu);
    }

    pub(super) fn native_menu_event(&mut self, ctx: &egui::Context, id: &MenuId) {
        let Some(menu) = &self.menu_bar else { return };
        let command = if menu.adjustments.id() == id {
            Some(ADJUSTMENTS)
        } else {
            menu.entries
                .iter()
                .find(|e| e.item.id() == id)
                .map(|e| e.command)
        };
        if let Some(command) = command {
            if command.available(self) && command.enabled(self, ctx, text_focused(ctx)) {
                command.run(self, ctx);
            }
        } else if self.native_commands_available()
            && let Some((_, path)) = menu.recent_items.iter().find(|(item, _)| item.id() == id)
        {
            let path = path.clone();
            self.open_input(ctx, vec![path]);
        }
    }
}

pub(super) fn text_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
}

#[cfg(windows)]
thread_local! {
    static PASTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOWS_MENU: std::cell::RefCell<Option<(isize, Menu)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
pub(super) fn take_paste() -> bool {
    PASTE.with(|p| p.take())
}

#[cfg(windows)]
pub(crate) fn install_alt_hook(
    builder: &mut winit::event_loop::EventLoopBuilder<eframe::UserEvent>,
) {
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
        WindowsAndMessaging::{MSG, WM_KEYDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP},
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let mut alt_alone = false;
    builder.with_msg_hook(move |raw| {
        // winit passes a live MSG before it dispatches the message.
        let msg = unsafe { &*raw.cast::<MSG>() };
        // egui-winit consumes Ctrl+V and emits no Paste event for an image-only
        // clipboard. Leave the key with winit so text editors keep native paste.
        if msg.message == WM_KEYDOWN
            && msg.wParam.0 == usize::from(b'V')
            && msg.lParam.0 & (1 << 30) == 0
            && unsafe {
                GetKeyState(VK_CONTROL.0.into()) < 0 && GetKeyState(VK_SHIFT.0.into()) >= 0
            }
            && WINDOWS_MENU
                .with_borrow(|s| s.as_ref().is_some_and(|(h, _)| *h == msg.hwnd.0 as isize))
        {
            PASTE.with(|p| p.set(true));
        }
        let alt = msg.wParam.0 == usize::from(VK_MENU.0);
        match msg.message {
            WM_SYSKEYDOWN if alt && msg.lParam.0 & (1 << 30) == 0 => {
                alt_alone = unsafe {
                    GetKeyState(VK_CONTROL.0.into()) >= 0 && GetKeyState(VK_SHIFT.0.into()) >= 0
                };
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if !alt => alt_alone = false,
            WM_SYSKEYUP if alt && std::mem::take(&mut alt_alone) => {
                WINDOWS_MENU.with_borrow(|slot| {
                    if let Some((hwnd, menu)) = slot
                        && *hwnd == msg.hwnd.0 as isize
                        && unsafe { !menu.is_visible_on_hwnd(*hwnd) }
                    {
                        let _ = unsafe { menu.show_for_hwnd(*hwnd) };
                    }
                });
            }
            _ => {}
        }
        // Win32 handles keyboard focus and menu navigation on Alt release.
        false
    });
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        MenuEvent::set_event_handler(None);
        #[cfg(windows)]
        WINDOWS_MENU.with_borrow_mut(|slot| *slot = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenQueue, decode::Decoded};

    #[test]
    fn information_commands_keep_their_labels_shortcuts_and_edit_state() {
        use Command::*;
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.file = Some("test.jpg".into());
        v.canvas.angle = 23.;
        assert_eq!(Shortcuts.shortcut().unwrap().key(), Code::F1);
        assert_eq!(
            Settings.shortcut(),
            Some(Accelerator::new(CMD_OR_CTRL, Code::Comma))
        );
        let labels = [
            "Help & tutorials",
            "Feature Guide",
            "What’s New",
            v.updates.edition.check_label(),
            "About Seyir",
        ];
        for (command, expected) in [Shortcuts, FeatureGuide, News, Updates, About]
            .into_iter()
            .zip(labels)
        {
            assert_eq!(command.label(&v, &ctx).replace("&&", "&"), expected);
            assert!(command.available(&v) && command.enabled(&v, &ctx, false));
        }
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| v.help_menu(ui));
        });
        let text = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .filter(|text| labels.contains(text))
            .collect::<Vec<_>>();
        assert_eq!(text, labels);
        About.run(&mut v, &ctx);
        assert_eq!(v.about, Some(super::super::about::Page::Overview));
        assert!(Shortcuts.available(&v) && !Settings.available(&v));
        Shortcuts.run(&mut v, &ctx);
        assert!(v.shortcuts_open && v.about.is_none());
        assert!(News.available(&v));
        News.run(&mut v, &ctx);
        assert_eq!(v.about, Some(super::super::about::Page::News));
        assert!(!v.shortcuts_open);
        #[cfg(not(mac_app_store))]
        {
            assert!(!v.updates.check.requested);
            Updates.run(&mut v, &ctx);
            assert!(v.updates.check.requested);
            assert_eq!(v.about, Some(super::super::about::Page::Updates));
        }
        Shortcuts.run(&mut v, &ctx);
        assert!(v.shortcuts_open && v.about.is_none());
        assert_eq!(v.file.as_deref(), Some(std::path::Path::new("test.jpg")));
        assert_eq!(v.canvas.angle, 23.);
    }

    #[test]
    fn feature_guide_opens_only_the_public_url_and_keeps_edits() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.file = Some("private.png".into());
        let picture = Arc::new(Decoded {
            pixels: image::RgbaImage::new(60, 40),
            format: "PNG".into(),
        });
        v.picture = Some((
            picture.clone(),
            super::super::load_texture(&ctx, "test", &picture.pixels),
        ));
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Blur);
        assert!(v.region_editor_open());
        assert!(Command::FeatureGuide.available(&v));
        let out = ctx.run(Default::default(), |ctx| {
            Command::FeatureGuide.run(&mut v, ctx)
        });
        assert!(matches!(
            out.platform_output.commands.as_slice(),
            [egui::OutputCommand::OpenUrl(link)]
                if link.url == "https://seyir.gokcol.online/features.html" && link.new_tab
        ));
        assert!(v.region_editor_open());
        assert!(Arc::ptr_eq(&picture, &v.picture.as_ref().unwrap().0));
        assert_eq!(v.file.as_deref(), Some(std::path::Path::new("private.png")));
    }

    #[test]
    fn create_collage_command_opens_the_editor_without_choosing_photos() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        Command::CreateCollage.run(&mut v, &ctx);
        assert!(v.collage.is_some());
        assert!(v.picker.is_none());
    }

    #[test]
    fn both_project_commands_use_the_same_localized_picker() {
        let ctx = egui::Context::default();
        let v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let targets = OpenTarget::ALL.map(Command::Open);
        assert!(targets[0].shortcut().is_some());
        assert!(targets[1..].iter().all(|cmd| cmd.shortcut().is_none()));
        assert!(matches!(
            OpenTarget::Project.picker(),
            super::super::PickKind::CollageOpen
        ));
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            for (cmd, title) in targets.into_iter().zip([
                "Image…",
                "Folder…",
                "ZIP…",
                "Collage Project…",
                "Edit Project",
            ]) {
                assert_eq!(cmd.label(&v, &ctx), crate::i18n::native(title));
            }
            assert_eq!(
                Command::OpenCollageProject.label(&v, &ctx),
                crate::i18n::native(super::super::collage::OPEN_PROJECT)
            );
            assert_eq!(
                Command::OpenCollageProject.enabled(&v, &ctx, false),
                targets[3].enabled(&v, &ctx, false)
            );
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn adjustment_commands_and_scope_labels_are_localized_together() {
        use crate::i18n::{Language, native};
        let ctx = egui::Context::default();
        let v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        for &lang in Language::ALL {
            lang.activate();
            let adjust = Command::EditArea.label(&v, &ctx);
            assert_eq!(adjust, format!("{}…", native("Adjust Image")));
            assert_eq!(
                Command::LightColor.label(&v, &ctx),
                native("Light && Color…")
            );
            for key in ["Full Image", "Selected Area", "Adjust Image…"] {
                assert!(lang.is_english() || native(key) != key, "{lang:?} {key}");
            }
            assert_ne!(native("Full Image"), native("Selected Area"));
        }
        Language::English.activate();
    }

    #[test]
    fn image_paste_leaves_text_shortcuts_and_dialogs_alone() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        assert_eq!(Command::PasteImage.label(&v, &ctx), "From Clipboard");
        assert_eq!(
            Command::PasteImage.shortcut(),
            Some(Accelerator::new(CMD_OR_CTRL, Code::KeyV))
        );
        assert!(Command::PasteImage.enabled(&v, &ctx, false));
        assert!(!Command::PasteImage.enabled(&v, &ctx, true));
        v.settings_open = true;
        assert!(!Command::PasteImage.enabled(&v, &ctx, false));
        v.settings_open = false;
        v.toggle_grid();
        assert!(!Command::PasteImage.enabled(&v, &ctx, false));
        assert!(!Command::PasteImage.available(&v));
    }

    #[test]
    fn applied_adjustments_is_available_during_editing_without_changing_history() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        assert!(!ADJUSTMENTS.enabled(&v, &ctx, false));
        let pixels = image::RgbaImage::new(12, 6);
        let texture = super::super::load_texture(&ctx, "test", &pixels);
        v.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        assert!(!ADJUSTMENTS.enabled(&v, &ctx, false));
        v.start_region_effect(&ctx, super::super::region_effect::Mode::Blur);
        assert!(v.region_editor_open());
        assert!(ADJUSTMENTS.available(&v) && ADJUSTMENTS.enabled(&v, &ctx, false));
        let before = v.adjustments_visible(&ctx);
        let had_undo = Command::Undo.enabled(&v, &ctx, false);
        for expected in [!before, before] {
            ADJUSTMENTS.run(&mut v, &ctx);
            assert_eq!(v.adjustments_visible(&ctx), expected);
            assert!(v.region_editor_open());
            assert_eq!(Command::Undo.enabled(&v, &ctx, false), had_undo);
        }
        v.preview_exit = Some(super::super::PreviewExit::Confirm { quit: false });
        assert!(!ADJUSTMENTS.available(&v));
    }

    #[test]
    fn native_paste_targets_edit_area_only_when_the_preview_can_accept_an_image() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let pixels = image::RgbaImage::new(12, 6);
        let texture = super::super::load_texture(&ctx, "test", &pixels);
        v.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        Command::EditArea.run(&mut v, &ctx);
        assert_eq!(Command::Copy.label(&v, &ctx), "Copy Selection");
        assert!(Command::Copy.available(&v) && Command::Copy.enabled(&v, &ctx, false));
        assert!(!Command::Copy.enabled(&v, &ctx, true));
        assert_eq!(Command::PasteImage.label(&v, &ctx), "Paste Image");
        assert!(Command::PasteImage.available(&v) && Command::PasteImage.enabled(&v, &ctx, false));
        assert!(!Command::PasteImage.enabled(&v, &ctx, true));
        v.preview_exit = Some(super::super::PreviewExit::Confirm { quit: false });
        assert!(!Command::PasteImage.available(&v));
        v.finish_preview_exit(&ctx, false);
        assert_eq!(Command::PasteImage.label(&v, &ctx), "From Clipboard");
    }

    #[test]
    fn native_rotations_use_viewer_history_and_respect_text_focus() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        let rotate = Command::Rotate(-90.);
        assert!(!rotate.enabled(&viewer, &ctx, false));
        let pixels = image::RgbaImage::new(8, 4);
        let texture = super::super::load_texture(&ctx, "test photo", &pixels);
        viewer.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        assert!(rotate.enabled(&viewer, &ctx, false));
        rotate.run(&mut viewer, &ctx);
        assert!(Command::Undo.enabled(&viewer, &ctx, false));
        assert!(!Command::Undo.enabled(&viewer, &ctx, true));
        Command::Undo.run(&mut viewer, &ctx);
        assert_eq!(viewer.canvas.angle, 0.);
        Command::Redo.run(&mut viewer, &ctx);
        assert_eq!(viewer.canvas.angle, -90.);
        Command::EditArea.run(&mut viewer, &ctx);
        assert!(Command::Undo.available(&viewer));
        assert!(!Command::Undo.enabled(&viewer, &ctx, false));
        viewer.paste_into_area(&ctx, Ok(image::RgbaImage::new(3, 2)));
        assert!(Command::Undo.enabled(&viewer, &ctx, false));
        assert!(!Command::Undo.enabled(&viewer, &ctx, true));
        Command::Undo.run(&mut viewer, &ctx);
        assert!(!Command::Undo.enabled(&viewer, &ctx, false));
        assert!(Command::Redo.enabled(&viewer, &ctx, false));
        Command::Redo.run(&mut viewer, &ctx);
        assert!(!Command::Redo.enabled(&viewer, &ctx, false));
        assert_eq!(viewer.canvas.angle, -90.);
        viewer.finish_preview_exit(&ctx, false);
        Command::Crop.run(&mut viewer, &ctx);
        assert!(viewer.crop.is_some());
        assert!(!viewer.native_commands_available());
    }
}
