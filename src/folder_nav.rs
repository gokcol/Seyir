//! Navigation inside Browse is folder-based. Image history has its own cursor.
use super::{
    ActionButton, Glyph, Path, PathBuf, PickKind, Viewer, egui, panel_ui, path_name, tr, work,
};
use egui::{FontId, Rect, Sense, Ui, vec2};
use std::sync::mpsc;

#[path = "cloud_locations.rs"]
mod cloud;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Visit {
    Open,
    Back,
    Forward,
}

struct Place {
    path: PathBuf,
    title: Option<&'static str>,
    icon: Glyph,
}

fn shortcuts() -> Vec<Place> {
    let mut result = vec![];
    if let Some(dirs) = directories::UserDirs::new() {
        for (path, title, icon) in [
            (Some(dirs.home_dir()), "Home", Glyph::Home),
            (dirs.desktop_dir(), "Desktop", Glyph::Interface),
            (dirs.document_dir(), "Documents", Glyph::Folder),
            (dirs.picture_dir(), "Pictures", Glyph::Image),
            (dirs.download_dir(), "Downloads", Glyph::Down),
        ] {
            if let Some(path) = path {
                result.push(Place {
                    path: path.to_owned(),
                    title: Some(title),
                    icon,
                });
            }
        }
    }
    result
}

#[cfg(target_os = "macos")]
fn volumes() -> Vec<PathBuf> {
    use objc2_foundation::{NSFileManager, NSVolumeEnumerationOptions};
    objc2::rc::autoreleasepool(|_| {
        let urls = NSFileManager::defaultManager()
            .mountedVolumeURLsIncludingResourceValuesForKeys_options(
                None,
                NSVolumeEnumerationOptions::SkipHiddenVolumes,
            );
        let mut drives: Vec<PathBuf> = urls
            .map(|urls| urls.iter().filter_map(|url| url.to_file_path()).collect())
            .unwrap_or_default();
        // A restricted process can see an empty volume list. Keep the startup
        // disk and any visible mount points accessible through the normal
        // folder permission flow. Do not follow the startup disk symlink.
        if drives.is_empty() {
            drives.extend(mount_points(Path::new("/Volumes")));
        }
        drives.push(PathBuf::from("/"));
        drives
    })
}

#[cfg(target_os = "macos")]
fn mount_points(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| !e.file_name().as_encoded_bytes().starts_with(b"."))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

#[cfg(windows)]
fn volumes() -> Vec<PathBuf> {
    // Includes mapped network drives. Avoid probing inaccessible shares or empty media.
    let mask = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter(|c| mask & (1 << (c - b'A')) != 0)
        .map(|c| PathBuf::from(format!(r"{}:\", char::from(c))))
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn volumes() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

// A provider may expose both a sync root and a mounted disk. Show it once.
fn append_storage(places: &mut Vec<Place>, clouds: Vec<PathBuf>, drives: Vec<PathBuf>) {
    for path in clouds {
        places.push(Place {
            path,
            title: None,
            icon: Glyph::Cloud,
        });
    }
    for path in drives {
        if places
            .iter()
            .any(|place| cloud::same_path(&place.path, &path))
        {
            continue;
        }
        let title = (path == Path::new("/")).then_some("Computer");
        places.push(Place {
            path,
            title,
            icon: Glyph::Drive,
        });
    }
}

#[derive(Default)]
pub(super) struct Locations {
    places: Vec<Place>,
    pending: Option<mpsc::Receiver<Vec<Place>>>,
}

impl Locations {
    // Query system locations only when the menu opens. A slow network
    // mount must not delay drawing the viewer or opening a local folder.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut places = shortcuts();
            let mut drives = volumes();
            drives.sort();
            drives.dedup();
            let clouds = cloud::detect(&drives);
            append_storage(&mut places, clouds, drives);
            let _ = tx.send(places);
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(items) => self.places = items,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
        }
    }
}

impl Viewer {
    pub(super) fn history_target(&self, visit: Visit) -> Option<&Path> {
        if self.browse.private
            || self.picker.is_some()
            || self.slideshow.is_some()
            || visit == Visit::Open
        {
            return None;
        }
        self.browse.trail.adjacent(visit == Visit::Forward)
    }

    pub(super) fn finish_folder_visit(&mut self, path: PathBuf, visit: Visit) {
        if visit != Visit::Open && !self.browse.private {
            self.browse.trail.follow(visit == Visit::Forward, &path);
        }
        self.load_folder(path);
    }

    fn locations_menu(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        ui.set_width((ui.ctx().content_rect().width() - 48.).clamp(174., 252.));
        ui.spacing_mut().item_spacing.y = 3.;
        ui.strong(tr("Locations"));
        let mut target = None;
        let places = &mut self.browse.locations;
        places.receive();
        // Use the final viewport height immediately. Inheriting the previous
        // spinner's height moves the footer down a few rows on every frame.
        let height = (ui.ctx().content_rect().height() - 158.).clamp(82., 360.);
        egui::ScrollArea::vertical()
            .min_scrolled_height(height)
            .max_height(height)
            .show(ui, |ui| {
                let mut section = None;
                for place in &places.places {
                    let group = match place.icon {
                        Glyph::Cloud => Some("Cloud drives"),
                        Glyph::Drive => Some("Drives"),
                        _ => None,
                    };
                    if let Some(title) = group
                        && group != section
                    {
                        ui.separator();
                        ui.weak(tr(title));
                        section = group;
                    }
                    let label = if matches!(place.icon, Glyph::Cloud) {
                        cloud::label(&place.path)
                    } else {
                        place
                            .title
                            .map_or_else(|| path_name(&place.path), |s| tr(s).to_owned())
                    };
                    let current = self.folder.as_ref() == Some(&place.path);
                    if ui
                        .add(ActionButton::row(place.icon, &label).active(current))
                        .on_hover_text(work::display_name(place.path.as_os_str()))
                        .clicked()
                    {
                        target = Some(place.path.clone());
                        ui.close();
                    }
                }
                if places.pending.is_some() && places.places.is_empty() {
                    ui.set_min_height(height);
                    ui.spinner();
                }
            });
        ui.separator();
        if ui
            .add(ActionButton::row(Glyph::Folder, tr("Open Folder…")))
            .clicked()
        {
            ui.close();
            self.pick(PickKind::Folder);
        }
        if ui
            .checkbox(&mut self.show_hidden_folders, tr("Show Hidden Folders"))
            .changed()
        {
            self.refresh_folder();
            self.persist_settings();
        }
        target
    }

    pub(super) fn path_bar(&mut self, ui: &mut Ui, width: f32) -> Option<PathBuf> {
        let mut target = None;
        ui.allocate_ui_with_layout(
            vec2(width, 28.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let full = ActionButton::new(Glyph::Drive, "Locations").dropdown();
                let compact = self.folder.is_some() && width - full.width(ui) < 133.
                    || width < full.width(ui);
                let button = ui.add(full.compact(compact));
                if button.clicked() {
                    self.browse.locations.receive();
                    self.browse.locations.refresh(ui.ctx());
                }
                if let Some(result) = egui::Popup::menu(&button)
                    .frame(crate::theme::floating(ui.ctx()).inner_margin(9))
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.locations_menu(ui))
                {
                    target = result.inner;
                }
                if let Some(path) = &self.folder
                    && let Some(choice) = breadcrumbs(ui, path)
                {
                    target = Some(choice);
                }
            },
        );
        target
    }
}

// Keep the nearest parent clickable. Older ancestors collapse into a path
// menu rather than making a long name widen the sidebar.
fn breadcrumbs(ui: &mut Ui, path: &Path) -> Option<PathBuf> {
    let mut chosen = None;
    let font = FontId::proportional(12.);
    let ink = ui.visuals().text_color();
    let accent = ui.visuals().selection.stroke.color;
    let measure = |p: &Path| {
        let title = path_name(p);
        let w = ui
            .painter()
            .layout_no_wrap(title.clone(), font.clone(), ink)
            .size()
            .x
            + 12.;
        (title, w.ceil().max(22.))
    };
    let mut parts = path
        .ancestors()
        .filter(|p| !p.as_os_str().is_empty())
        .collect::<Vec<_>>();
    let current = parts.first().copied()?;
    let (title, width) = measure(current);
    const MORE: f32 = 26.;
    const GAP: f32 = 14.;
    let room = ui.available_width();
    let mut left = room - width.min((room * 0.52).max(44.));
    let mut visible = vec![];
    for (i, ancestor) in parts.iter().copied().enumerate().skip(1) {
        let (name, w) = measure(ancestor);
        let reserve = if i + 1 < parts.len() { MORE } else { 0. };
        let budget = left - GAP - reserve;
        if budget < 25. || i > 1 && w > budget {
            break;
        }
        let size = w.min(budget);
        visible.push((ancestor, name, size));
        left -= size + GAP;
    }
    if parts.len() > visible.len() + 1 {
        let more = ui
            .add_sized([MORE - 2., 26.], egui::Button::new("…").frame(false))
            .on_hover_text(tr("Parent folder"));
        if let Some(menu) = egui::Popup::menu(&more)
            .frame(crate::theme::floating(ui.ctx()).inner_margin(8))
            .show(|ui| {
                ui.set_width(220.);
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 60.).min(320.))
                    .show(ui, |ui| {
                        for p in parts.drain(visible.len() + 1..) {
                            if ui
                                .add(ActionButton::row(Glyph::Folder, &path_name(p)))
                                .on_hover_text(work::display_name(p.as_os_str()))
                                .clicked()
                            {
                                ui.close();
                                return Some(p.to_owned());
                            }
                        }
                        None
                    })
                    .inner
            })
        {
            chosen = menu.inner;
        }
    }
    for (ancestor, name, w) in visible.into_iter().rev() {
        let (rect, response) = ui.allocate_exact_size(vec2(w, 26.), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
        let hover = response.hovered() || response.has_focus();
        if hover {
            ui.painter()
                .rect_filled(rect, 6, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        panel_ui::clipped_text(
            ui,
            rect.shrink2(vec2(5., 0.)),
            &name,
            12.,
            if hover { accent } else { ink },
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(work::display_name(ancestor.as_os_str()))
            .clicked()
        {
            chosen = Some(ancestor.to_owned());
        }
        let (divider, _) = ui.allocate_exact_size(vec2(GAP - 4., 22.), Sense::hover());
        panel_ui::glyph(
            ui,
            Rect::from_center_size(divider.center(), vec2(11., 11.)),
            Glyph::Chevron,
            ui.visuals().weak_text_color(),
        );
    }
    let w = width.min(ui.available_width().max(1.));
    let (rect, response) = ui.allocate_exact_size(vec2(w, 24.), Sense::hover());
    ui.painter().rect_filled(
        rect,
        7,
        ui.visuals().window_fill().lerp_to_gamma(accent, 0.11),
    );
    panel_ui::clipped_text(ui, rect.shrink2(vec2(5., 0.)), &title, 12., accent);
    response.on_hover_text(work::display_name(path.as_os_str()));
    chosen
}

#[cfg(test)]
#[path = "folder_nav_tests.rs"]
mod tests;
