//! A compact library of favourite folders. The persisted list remains in its
//! original order when filtering, grouping or sorting the displayed rows.
use super::{
    ActionButton, Favourites, Glyph, Viewer, panel_ui, path_name, previews::Cover, tr, work,
};
use crate::viewer::ThumbnailCache;
use eframe::egui::{self, Rect, Sense, Ui, Vec2, vec2};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

const INLINE_LIMIT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum View {
    Inline,
    Library,
    Filmstrip,
}

enum Row<'a> {
    Heading(Option<&'a Path>),
    Folder(&'a Path),
}

impl Favourites {
    fn shortcuts(&self) -> Vec<Row<'_>> {
        // Pinning changes the saved order. Limit work here even with a large library.
        let pinned = self
            .paths
            .iter()
            .filter(|p| self.pinned.contains(*p))
            .take(self.pinned.len());
        let others = self.paths.iter().filter(|p| !self.pinned.contains(*p));
        pinned
            .chain(others)
            .take(INLINE_LIMIT)
            .map(|p| Row::Folder(p))
            .collect()
    }

    fn rows(&self) -> Vec<Row<'_>> {
        let query = self.search.trim().nfc().collect::<String>().to_lowercase();
        let mut folders = self
            .paths
            .iter()
            .map(PathBuf::as_path)
            .filter(|p| {
                query.is_empty()
                    || work::display_name(p.as_os_str())
                        .to_lowercase()
                        .contains(&query)
            })
            .collect::<Vec<_>>();
        if self.alphabetical {
            folders.sort_by_cached_key(|path| path_name(path).to_lowercase());
        }
        let mut rows = Vec::new();
        for &path in &folders {
            if self.pinned.contains(path) {
                if rows.is_empty() && !self.covers && !self.alphabetical {
                    rows.push(Row::Heading(None));
                }
                rows.push(Row::Folder(path));
            }
        }
        let mut groups: Vec<(&Path, Vec<&Path>)> = Vec::new();
        let mut by_parent = HashMap::new();
        for path in folders {
            if self.pinned.contains(path) {
                continue;
            }
            if self.alphabetical || self.covers {
                rows.push(Row::Folder(path));
            } else {
                let parent = path.parent().unwrap_or(path);
                let index = *by_parent.entry(parent).or_insert_with(|| {
                    groups.push((parent, Vec::new()));
                    groups.len() - 1
                });
                groups[index].1.push(path);
            }
        }
        for (parent, folders) in groups {
            rows.push(Row::Heading(Some(parent)));
            rows.extend(folders.into_iter().map(Row::Folder));
        }
        rows
    }
}

fn toolbar(ui: &mut Ui, fav: &mut Favourites) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
        ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        let wide = ui.available_width() >= 205.;
        let buttons = if wide { 3. } else { 2. };
        let width = (ui.available_width() - buttons * 31.).max(48.);
        let field = ui.add_sized(
            [width, 28.],
            egui::TextEdit::singleline(&mut fav.search)
                .hint_text(egui::RichText::new(tr("Search folders…")).size(12.).weak())
                .desired_width(1.)
                .vertical_align(egui::Align::Center)
                .margin(egui::Margin::symmetric(7, 4)),
        );
        changed = field.changed();
        if field.has_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            fav.search.clear();
            field.surrender_focus();
            changed = true;
        }
        if panel_ui::action(ui, Glyph::SortName, "Sort by name", None, fav.alphabetical).clicked() {
            fav.alphabetical = !fav.alphabetical;
            changed = true;
        }
        let current = fav.covers;
        for (covers, icon, name) in [
            (false, Glyph::List, "Folder Library"),
            (true, Glyph::Covers, "Folder Covers"),
        ] {
            if (wide || current != covers)
                && panel_ui::action(ui, icon, name, None, wide && current == covers).clicked()
            {
                fav.covers = covers;
                changed = true;
            }
        }
    });
    changed
}

fn heading(ui: &Ui, rect: Rect, parent: Option<&Path>) {
    let (icon, label) = parent.map_or_else(
        || (Glyph::Pin, tr("Pinned").to_owned()),
        |p| (Glyph::Folder, path_name(p)),
    );
    let ink = ui.visuals().weak_text_color();
    let art = Rect::from_center_size(rect.left_center() + vec2(12., 0.), Vec2::splat(14.));
    panel_ui::glyph(ui, art, icon, ink);
    let mut title = rect;
    title.min.x += 25.;
    panel_ui::clipped_text(ui, title, &label, 11.5, ink);
    if let Some(path) = parent {
        ui.interact(rect, ui.id().with(("location", path)), Sense::hover())
            .on_hover_text(work::display_name(path.as_os_str()));
    }
}

fn paint_cover(
    ui: &Ui,
    rect: Rect,
    cover: &Cover,
    cache: &ThumbnailCache,
    missing: &mut Vec<PathBuf>,
) {
    let mut images = Vec::new();
    for path in &cover.photos {
        if let Some(texture) = cache.texture(path) {
            images.push(texture);
        } else if cache.needs(path, rect.width() * ui.ctx().pixels_per_point()) {
            missing.push(path.clone());
        }
    }
    if images.is_empty() {
        panel_ui::folder_art(ui, Rect::from_center_size(rect.center(), Vec2::splat(33.)));
        return;
    }
    let count = images.len();
    for (i, tex) in images.into_iter().enumerate() {
        let mut cell = rect;
        if count > 1 {
            let split = rect.left() + rect.width() * 0.65;
            if i == 0 {
                cell.max.x = split - 1.;
            } else {
                cell.min.x = split + 1.;
                if count == 3 {
                    if i == 1 {
                        cell.max.y = rect.center().y - 1.;
                    } else {
                        cell.min.y = rect.center().y + 1.;
                    }
                }
            }
        }
        let ratio = cell.size() / tex.size_vec2();
        let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), ratio / ratio.max_elem());
        egui::Image::new(tex)
            .uv(uv)
            .corner_radius(if count == 1 { 7 } else { 4 })
            .paint_at(ui, cell);
    }
}

#[derive(Clone, Copy)]
enum Command {
    Select,
    Open,
    Pin,
    First,
    Remove,
}

fn commands(ui: &mut Ui, pinned: bool, action: &mut Option<Command>) {
    let mut button = |icon, label, command| {
        if ui.add(ActionButton::new(icon, label)).clicked() {
            *action = Some(command);
            ui.close();
        }
    };
    button(Glyph::Folder, "Open folder", Command::Open);
    button(
        Glyph::Pin,
        if pinned { "Unpin" } else { "Pin to top" },
        Command::Pin,
    );
    if pinned {
        button(Glyph::Up, "Move to top", Command::First);
    }
    ui.separator();
    if ui
        .add(ActionButton::new(Glyph::Reject, "Remove from Favourites"))
        .clicked()
    {
        *action = Some(Command::Remove);
        ui.close();
    }
}

struct Library<'a> {
    fav: &'a Favourites,
    selected: Option<&'a Path>,
    thumbnails: &'a ThumbnailCache,
    missing: Vec<PathBuf>,
    next: Option<PathBuf>,
    command: Option<(Command, PathBuf)>,
}

impl Library<'_> {
    fn row(&mut self, ui: &mut Ui, rect: Rect, path: &Path, inline: bool) {
        let selected = self.selected == Some(path);
        let pinned = self.fav.pinned.contains(path);
        let mut body = rect;
        body.max.x -= 32.;
        let r = ui.interact(body, ui.id().with("open"), Sense::click());
        let full = work::display_name(path.as_os_str());
        r.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                &full,
            )
        });
        let v = ui.visuals();
        let accent = v.selection.stroke.color;
        if self.fav.covers {
            ui.painter().rect(
                rect,
                10,
                v.window_fill,
                v.window_stroke,
                egui::StrokeKind::Inside,
            );
        }
        panel_ui::browser_row(ui, rect, &r, selected);
        let mut title = body.shrink2(vec2(6., 2.));
        let mut detail = None;
        if self.fav.covers {
            let width = (rect.width() * 0.30).clamp(40., 110.);
            let art = Rect::from_center_size(
                rect.left_center() + vec2(7. + width * 0.5, 0.),
                vec2(width, rect.height() - 12.),
            );
            if self.next.is_none() && self.fav.artwork.needs(path) {
                self.next = Some(path.to_owned());
            }
            if let Some(cover) = self.fav.artwork.visible(path) {
                paint_cover(ui, art, cover, self.thumbnails, &mut self.missing);
                let count = cover.count.map_or_else(
                    || tr("Folder unavailable").to_owned(),
                    |n| crate::i18n::count_label(n, false),
                );
                detail = Some(
                    if rect.width() > 285.
                        && let Some(parent) = path.parent()
                    {
                        format!("{} · {count}", path_name(parent))
                    } else {
                        count
                    },
                );
            } else {
                panel_ui::folder_art(ui, Rect::from_center_size(art.center(), Vec2::splat(32.)));
            }
            title.min.x = art.right() + 9.;
        } else if inline {
            let art = Rect::from_center_size(rect.left_center() + vec2(16., 0.), Vec2::splat(20.));
            if pinned {
                panel_ui::glyph(ui, art.shrink(1.), Glyph::Pin, accent);
            } else {
                panel_ui::folder_art(ui, art);
            }
            title.min.x = art.right() + 8.;
            if title.width() > 133.
                && let Some(parent) = path.parent()
            {
                let label = path_name(parent);
                let ink = v.weak_text_color();
                let width = ui
                    .painter()
                    .layout_no_wrap(label.clone(), egui::FontId::proportional(11.), ink)
                    .size()
                    .x;
                let mut location = title;
                location.min.x = title.right() - width.min(title.width() * 0.38);
                panel_ui::clipped_text(ui, location, &label, 11., ink);
                title.max.x = location.left() - 7.;
            }
        } else {
            let art = Rect::from_center_size(rect.left_center() + vec2(20., 0.), Vec2::splat(26.));
            panel_ui::folder_art(ui, art);
            title.min.x = art.right() + 8.;
        }
        if detail.is_none() && (self.fav.covers || !inline && (pinned || self.fav.alphabetical)) {
            detail = path.parent().map(path_name);
        }
        if let Some(location) = detail {
            title = title.shrink2(vec2(0., (title.height() - 36.).max(0.) / 2.));
            let mut sub = title;
            sub.min.y = title.center().y;
            title.max.y = sub.min.y;
            panel_ui::clipped_text(ui, sub, &location, 11., v.weak_text_color());
        }
        panel_ui::clipped_text(
            ui,
            title,
            &path_name(path),
            13.,
            if selected { accent } else { v.text_color() },
        );
        if pinned && (self.fav.covers || !inline && self.fav.alphabetical) {
            let badge = Rect::from_center_size(rect.left_top() + vec2(15., 14.), Vec2::splat(18.));
            ui.painter()
                .circle_filled(badge.center(), 9., v.window_fill);
            panel_ui::glyph(ui, badge.shrink(2.), Glyph::Pin, accent);
        }
        let mut command = r.clicked().then_some(Command::Select);
        r.context_menu(|ui| commands(ui, pinned, &mut command));
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(full);
        let mut menu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(
            rect.right_center() - vec2(17., 0.),
            Vec2::splat(28.),
        )));
        let more = panel_ui::browser_action(&mut menu, Glyph::More, "Folder tools");
        egui::Popup::menu(&more)
            .frame(crate::theme::floating(ui.ctx()))
            .show(|ui| {
                ui.set_max_width(270.);
                commands(ui, pinned, &mut command);
            });
        if let Some(action) = command {
            self.command = Some((action, path.to_owned()));
        }
    }
}

impl Viewer {
    fn removal_notice(&mut self, ui: &mut Ui) {
        let saved = &mut self.favourites;
        if let Some(item) = &saved.removed {
            let mut undo = false;
            let mut dismiss = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let button = ActionButton::new(Glyph::Undo, "Undo");
                let button = button.compact(ui.available_width() < button.width(ui) + 95.);
                let width = (ui.available_width() - button.width(ui) - 34.).max(1.);
                ui.add_sized(
                    [width, 28.],
                    egui::Label::new(path_name(&item.path)).truncate(),
                )
                .on_hover_text(tr("Removed from Favourites"));
                undo = ui.add(button).clicked();
                dismiss = panel_ui::browser_action(ui, Glyph::Close, "Close").clicked();
            });
            if undo {
                let path = item.path.clone();
                self.set_favourite(&path, true);
                return;
            }
            if dismiss {
                saved.removed = None;
            }
        }
    }

    pub(super) fn inline_favourites(&mut self, ui: &mut Ui) {
        self.removal_notice(ui);
        if self.favourites.paths.is_empty() {
            return;
        }
        let saved = &mut self.favourites;
        let before = (saved.collapsed, saved.covers);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let title = tr("Favourites");
            let count = saved.paths.len();
            let show_all = !saved.collapsed && (count > INLINE_LIMIT || saved.all_open);
            let toggle_view = !saved.collapsed && !saved.all_open;
            let link = if saved.all_open {
                tr("Done")
            } else {
                tr("See all")
            };
            let accent = ui.visuals().selection.stroke.color;
            let link_width = ui
                .painter()
                .layout_no_wrap(link.into(), egui::FontId::proportional(12.), accent)
                .size()
                .x
                + 10.;
            let room = ui.available_width() - if toggle_view { 31. } else { 0. };
            let compact = room < link_width + 92.;
            let button_width = if compact { 28. } else { link_width };
            let width = room - if show_all { button_width + 3. } else { 0. };
            let (rect, toggle) = ui.allocate_exact_size(vec2(width.max(1.), 28.), Sense::click());
            toggle.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::CollapsingHeader,
                    ui.is_enabled(),
                    !saved.collapsed,
                    title,
                )
            });
            panel_ui::browser_row(ui, rect, &toggle, false);
            let icon = if saved.collapsed {
                Glyph::Chevron
            } else {
                Glyph::Down
            };
            let ink = ui.visuals().weak_text_color();
            panel_ui::glyph(
                ui,
                Rect::from_center_size(rect.left_center() + vec2(10., 0.), Vec2::splat(17.)),
                icon,
                ink,
            );
            let mut name = rect;
            name.min.x += 22.;
            let amount = count.to_string();
            let n = ui
                .painter()
                .layout_no_wrap(amount, egui::FontId::proportional(11.5), ink);
            if name.width() > 70. + n.size().x {
                name.max.x -= n.size().x + 9.;
                ui.painter().galley(
                    egui::pos2(name.max.x + 5., name.center().y - n.size().y * 0.5),
                    n,
                    ink,
                );
            }
            panel_ui::clipped_text(ui, name, title, 12.5, ui.visuals().text_color());
            if toggle
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{title} · {}",
                    crate::i18n::count_label(count, true)
                ))
                .clicked()
            {
                saved.collapsed = !saved.collapsed;
                saved.return_to_browse();
                ui.ctx().request_repaint();
            }
            if show_all {
                let action = if compact {
                    panel_ui::browser_action(
                        ui,
                        if saved.all_open {
                            Glyph::Close
                        } else {
                            Glyph::More
                        },
                        if saved.all_open { "Done" } else { "See all" },
                    )
                } else {
                    ui.add_sized(
                        [button_width, 28.],
                        egui::Button::new(egui::RichText::new(link).size(12.).color(accent))
                            .frame_when_inactive(false),
                    )
                };
                if action.clicked() {
                    saved.all_open = !saved.all_open;
                    saved.search.clear();
                }
            }
            if toggle_view {
                let (icon, label) = if saved.covers {
                    (Glyph::List, "Folder Library")
                } else {
                    (Glyph::Covers, "Folder Covers")
                };
                if panel_ui::browser_action(ui, icon, label).clicked() {
                    saved.covers = !saved.covers;
                }
            }
        });
        if before != (saved.collapsed, saved.covers) {
            self.persist_settings();
        }
        if self.favourites.collapsed {
            return;
        }
        if self.favourites.all_open {
            self.favourites_list(ui, View::Library);
        } else {
            self.favourites_list(ui, View::Inline);
            if !self.favourites.expanded {
                ui.separator();
            }
        }
    }

    pub(super) fn favourites_list(&mut self, ui: &mut Ui, view: View) {
        if view == View::Filmstrip {
            self.removal_notice(ui);
        }
        let saved = &mut self.favourites;
        if saved.paths.is_empty() {
            return;
        }
        let inline = view == View::Inline;
        let before = saved.covers;
        let reset = !inline && toolbar(ui, saved);
        if before != saved.covers {
            self.persist_settings();
        }
        let saved = &mut self.favourites;
        saved.artwork.receive();
        let rows = if inline {
            saved.shortcuts()
        } else {
            saved.rows()
        };
        if rows.is_empty() {
            ui.weak(tr("No matching folders"));
            return;
        }
        let split = view != View::Filmstrip && saved.split_active();
        let selected = saved
            .preview
            .folder
            .as_deref()
            .filter(|_| split)
            .or(self.folder.as_deref());
        let mut library = Library {
            fav: saved,
            selected,
            thumbnails: &self.thumbnails,
            missing: vec![],
            next: None,
            command: None,
        };
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("folder-library", view, saved.covers))
            .auto_shrink([false, view != View::Library])
            .min_scrolled_height(30.);
        let row_height = match (inline, saved.covers) {
            (true, false) => 30.,
            (true, true) => 52.,
            (false, false) => 41.,
            (false, true) => 68.,
        };
        if view == View::Filmstrip {
            scroll = scroll.max_height(244.);
        } else if inline && !split {
            // Keep the path, sorting and the first file visible below favourites.
            let stride = row_height + 3.;
            let slots = ((ui.available_height() - 132.) / stride).floor().max(1.);
            scroll = scroll.max_height(slots * stride - 3.);
        }
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        // Only materialize controls and request artwork within the viewport.
        scroll.show_viewport(ui, |ui, view| {
            let start = ui.min_rect().min;
            let width = ui.available_width();
            let mut y = 0.;
            for row in rows {
                let height = match row {
                    Row::Heading(_) => 25.,
                    Row::Folder(_) => row_height,
                };
                if y + height > view.top() && y < view.bottom() {
                    let rect = Rect::from_min_size(start + vec2(0., y), vec2(width, height));
                    match row {
                        Row::Heading(parent) => heading(ui, rect, parent),
                        Row::Folder(path) => {
                            ui.push_id(path, |ui| library.row(ui, rect, path, inline));
                        }
                    }
                }
                y += height + 3.;
            }
            ui.set_min_height((y - 3.).max(0.));
        });
        let Library {
            next,
            missing,
            command,
            ..
        } = library;
        if let Some(path) = next {
            #[cfg(mac_app_store)]
            self.store.access.restore(&path);
            self.favourites.artwork.request(ui.ctx(), path);
        }
        self.request_thumbnails(missing);
        if let Some((command, path)) = command {
            let fav = &mut self.favourites;
            match command {
                Command::Select if split => {
                    if self.folder.as_ref() == Some(&path) && !self.browse.scope.active() {
                        fav.preview.clear();
                    } else {
                        fav.preview.select(path);
                    }
                }
                Command::Select | Command::Open => {
                    self.open_favourite(path);
                    if view == View::Filmstrip {
                        ui.close();
                    }
                }
                Command::Remove => self.set_favourite(&path, false),
                Command::Pin | Command::First => {
                    fav.alphabetical = false;
                    let pin = !fav.pinned.contains(&path);
                    let result = if matches!(command, Command::First) {
                        fav.prioritize(&path)
                    } else if pin {
                        fav.prioritize(&path).and_then(|()| fav.pin(&path, true))
                    } else {
                        fav.pin(&path, false)
                    };
                    if let Err(e) = result {
                        self.report(Err(e.to_string()));
                    }
                }
            }
        }
    }
}
