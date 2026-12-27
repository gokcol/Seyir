//! Virtualized thumbnail layouts backed by the viewer's shared thumbnail cache.
use crate::{
    viewer::{
        ThumbnailCache,
        panel_ui::{self, Glyph},
    },
    work::Entry,
};
use eframe::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::{
    ops::Range,
    path::{Path, PathBuf},
};

pub(crate) const FILMSTRIP_HEIGHT: f32 = 68.0;
const FILMSTRIP_CARD_WIDTH: f32 = 154.0;
const FILMSTRIP_CARD_HEIGHT: f32 = 62.0;
const GRID_MIN_WIDTH: f32 = 118.0;
const GAP: f32 = 8.0;
const THUMBNAIL_BATCH: usize = 6;
#[path = "grid_selection.rs"]
mod grid_selection;
pub(crate) use grid_selection::Selection;

#[derive(Default)]
pub(crate) struct Outcome {
    pub scroll: f32,
    pub stack: Option<usize>,
    pub best: Option<usize>,
    pub origin: Option<Rect>,
    pub hovered_image: Option<(PathBuf, Rect)>,
    pub selected: Option<(PathBuf, bool)>,
    pub clicked_index: Option<usize>,
    pub context: Option<(usize, egui::Response)>,
    pub date_heading: Option<(usize, egui::Response)>,
    pub toggle_pick: Option<(PathBuf, usize)>,
    pub missing: Vec<PathBuf>,
}

#[derive(Clone, Copy)]
pub(crate) struct Marks<'a> {
    pub picks: &'a std::collections::HashSet<PathBuf>,
    // The quick filmstrip skips the leading directory rows.
    pub selection: Option<(&'a Selection, usize)>,
    pub rejected: &'a std::collections::HashSet<PathBuf>,
}

impl Marks<'_> {
    fn marked(&self, index: usize) -> bool {
        self.selection
            .is_some_and(|(s, offset)| s.indices.contains(&(index + offset)))
    }
}

pub(crate) fn columns(ui: &egui::Ui, scale: f32) -> usize {
    let width = (ui.available_width() - ui.spacing().scroll.allocated_width()).max(1.);
    (((width + GAP) / (GRID_MIN_WIDTH * scale + GAP)).floor() as usize).max(1)
}

pub(crate) fn filmstrip(
    ui: &mut egui::Ui,
    entries: &[Entry],
    file: Option<&Path>,
    images: &ThumbnailCache,
    marks: Marks<'_>,
    focus: Option<usize>,
    scale: f32,
) -> Outcome {
    let extra_width = 60. * (scale - 1.);
    let width = FILMSTRIP_CARD_WIDTH + extra_width;
    let stride = width + GAP;
    let strip = horizontal_list(ui, "filmstrip-thumbnails", focus, width, GAP)
        .max_height(FILMSTRIP_HEIGHT * scale)
        .auto_shrink([false, true]);
    let mut outcome = Outcome::default();
    strip.show_viewport(ui, |ui, viewport| {
        let content_width = ((entries.len() as f32 * stride) - GAP).max(0.0);
        ui.set_min_size(egui::vec2(content_width, FILMSTRIP_HEIGHT * scale));
        let origin = ui.min_rect().left_top() + egui::vec2(0.0, 2.0);
        for index in visible(viewport.min.x, viewport.max.x, stride, entries.len()) {
            let rect = Rect::from_min_size(
                origin + egui::vec2(index as f32 * stride, 0.0),
                egui::vec2(width, FILMSTRIP_CARD_HEIGHT * scale),
            );
            let preview = Rect::from_center_size(
                rect.left_center() + egui::vec2(37.0 + extra_width / 2., 0.0),
                egui::vec2(60.0, 46.0) * scale,
            );
            let name = Rect::from_min_max(
                rect.left_top() + egui::vec2(75.0 + extra_width, 0.0),
                rect.right_bottom() - egui::vec2(8.0, 0.0),
            );
            outcome.card(
                ui,
                &entries[index],
                file,
                images,
                Card {
                    index,
                    quick: false,
                    marked: marks.marked(index),
                    picked: marks.picks.contains(&entries[index].path),
                    rejected: marks.rejected.contains(&entries[index].path),
                    rect,
                    preview,
                    name,
                },
            );
        }
    });
    outcome
}

pub(crate) fn contact_sheet(
    ui: &mut egui::Ui,
    entries: &[Entry],
    file: Option<&Path>,
    images: &ThumbnailCache,
    marks: Marks<'_>,
    focus: Option<usize>,
    scale: f32,
) -> Outcome {
    sheet(
        ui,
        Sheet {
            entries,
            rows: &[],
            jump: false,
            badges: None,
            stacks: None,
            indices: None,
            quick: None,
        },
        file,
        images,
        marks,
        focus,
        scale,
    )
}

/// Indices map a temporary search result to the original folder order.
/// Only visible cards borrow entries, even if the result has thousands of rows.
pub(crate) struct Row {
    pub row: usize,
    pub first: usize,
    pub end: usize,
    pub heading: Option<String>,
    pub section: usize,
}
const HEAD: f32 = 29.;
pub(super) struct Rows<'a> {
    rows: &'a [Row],
    columns: usize,
    len: usize,
    stride: f32,
}
impl Rows<'_> {
    fn start(&self, i: usize) -> f32 {
        i as f32 * self.stride + self.rows.get(i).map_or(0., |r| r.section as f32 * HEAD)
    }
    fn range(&self, i: usize) -> Range<usize> {
        self.rows.get(i).map_or(
            i * self.columns..((i + 1) * self.columns).min(self.len),
            |r| r.first..r.end,
        )
    }
    fn height(&self) -> f32 {
        if self.rows.is_empty() {
            self.len.div_ceil(self.columns) as f32 * self.stride
        } else {
            self.start(self.rows.len() - 1) + self.stride
        }
    }
    fn visible(&self, top: f32, bottom: f32) -> Range<usize> {
        if self.rows.is_empty() {
            return visible(top, bottom, self.stride, self.len.div_ceil(self.columns));
        }
        let start = self
            .rows
            .partition_point(|r| self.start_for(r) + self.stride < top);
        let end = self
            .rows
            .partition_point(|r| self.start_for(r) - HEAD <= bottom);
        start..end
    }
    fn start_for(&self, r: &Row) -> f32 {
        // Each section starts a new row, even when the preceding row isn't full.
        r.row as f32 * self.stride + r.section as f32 * HEAD
    }
}
type Stacks<'a> = (
    &'a std::collections::HashMap<usize, Vec<usize>>,
    &'a std::collections::HashMap<usize, bool>,
);
pub(crate) struct Sheet<'a> {
    pub stacks: Option<Stacks<'a>>,
    pub rows: &'a [Row],
    pub jump: bool,
    pub badges: Option<&'a std::collections::HashMap<usize, (usize, bool)>>,
    pub entries: &'a [Entry],
    pub indices: Option<&'a [usize]>,
    pub quick: Option<&'a mut Selection>,
}

// Reset inertial scrolling as well as the offset. A trackpad flick can
// otherwise keep moving the rows after the selected photo is closed.
pub(super) fn restore_grid_scroll(ui: &egui::Ui, offset: f32) {
    let id = ui.make_persistent_id(egui::Id::new(("contact-sheet-thumbnails", true)));
    let mut state = egui::scroll_area::State::default();
    state.offset.y = offset;
    state.store(ui.ctx(), id);
}
pub(crate) fn sheet(
    ui: &mut egui::Ui,
    mut sheet: Sheet<'_>,
    file: Option<&Path>,
    images: &ThumbnailCache,
    marks: Marks<'_>,
    focus: Option<usize>,
    scale: f32,
) -> Outcome {
    let len = sheet.indices.map_or(sheet.entries.len(), <[usize]>::len);
    let width = (ui.available_width() - ui.spacing().scroll.allocated_width()).max(1.0);
    let columns = columns(ui, scale);
    let card_width = ((width + GAP) / columns as f32 - GAP).max(1.0);
    let preview_height = (card_width * 0.64).clamp(45.0, 112.0 * scale);
    let card_height = preview_height + 29.0;
    let row_stride = card_height + GAP;
    let rows = Rows {
        rows: sheet.rows,
        columns,
        len,
        stride: row_stride,
    };
    let quick = sheet.quick.is_some();
    let mut scroll = vertical_list(
        ui,
        ("contact-sheet-thumbnails", quick),
        focus
            .filter(|_| sheet.rows.is_empty())
            .map(|index| index / columns),
        card_height,
        GAP,
        ui.available_height(),
    )
    .auto_shrink([false, false]);
    if let Some(index) = focus
        && !sheet.rows.is_empty()
    {
        let y = rows.start(sheet.rows.partition_point(|r| r.end <= index));
        let top = (y - HEAD).max(0.);
        scroll = scroll.vertical_scroll_offset(if sheet.jump {
            top
        } else {
            reveal_offset(
                scroll_offset(ui, ("contact-sheet-thumbnails", quick)).y,
                ui.available_height(),
                top,
                card_height + HEAD,
            )
        });
    }
    if quick && !ui.input(|i| i.any_touches()) {
        scroll = scroll.scroll_source(egui::scroll_area::ScrollSource {
            drag: false,
            ..Default::default()
        });
    }
    let mut outcome = Outcome::default();
    scroll.show_viewport(ui, |ui, viewport| {
        outcome.scroll = viewport.min.y;
        let bottom = if sheet.quick.as_ref().is_some_and(|s| !s.indices.is_empty()) {
            68.
        } else {
            0.
        };
        ui.set_min_height((rows.height() - GAP).max(0.0) + bottom);
        let origin = ui.min_rect().left_top();
        let marquee = sheet
            .quick
            .as_mut()
            .and_then(|s| s.marquee(ui, origin, egui::vec2(card_width + GAP, row_stride), &rows));
        for row in rows.visible(viewport.min.y, viewport.max.y) {
            let y = rows.start(row);
            if let Some(label) = sheet.rows.get(row).and_then(|r| r.heading.as_ref()) {
                let title = crate::i18n::tr(label);
                let ink = ui.visuals().selection.stroke.color;
                let text = ui.painter().layout_no_wrap(
                    title.to_owned(),
                    egui::FontId::proportional(14.),
                    ink,
                );
                let rect = Rect::from_min_size(
                    origin + egui::vec2(0., y - HEAD),
                    egui::vec2((text.size().x + 35.).min(width), HEAD - 2.),
                );
                let first = sheet.rows[row].first;
                let button = ui
                    .interact(rect, ui.id().with(("grid-date", first)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(crate::i18n::tr("Jump to date"));
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title)
                });
                let active = button.clicked() || egui::Popup::menu(&button).is_open();
                if active || button.hovered() || button.has_focus() {
                    ui.painter()
                        .rect_filled(rect, 7, ui.visuals().selection.bg_fill);
                }
                ui.painter().galley(
                    rect.left_center() + egui::vec2(6., -text.size().y * 0.5),
                    text,
                    ink,
                );
                panel_ui::glyph(
                    ui,
                    Rect::from_center_size(
                        rect.right_center() - egui::vec2(13., 0.),
                        Vec2::splat(15.),
                    ),
                    Glyph::Down,
                    ink,
                );
                if active {
                    outcome.date_heading = Some((first, button));
                }
                if rect.right() + 8. < origin.x + width {
                    ui.painter().hline(
                        rect.right() + 8. ..=origin.x + width,
                        rect.center().y,
                        ui.visuals().window_stroke,
                    );
                }
            }
            for (column, index) in rows.range(row).enumerate() {
                let entry = &sheet.entries[sheet.indices.map_or(index, |indices| indices[index])];
                let rect = Rect::from_min_size(
                    origin + egui::vec2(column as f32 * (card_width + GAP), y),
                    egui::vec2(card_width, card_height),
                );
                // Keep the inset valid even while the parent pane is being collapsed.
                let inset = (card_width * 0.12).min(6.0);
                let preview = Rect::from_min_size(
                    rect.min + egui::vec2(inset, 6.0),
                    egui::vec2(card_width - 2.0 * inset, preview_height),
                );
                let name = Rect::from_min_max(
                    egui::pos2(preview.left(), preview.bottom() + 1.0),
                    egui::pos2(preview.right(), rect.bottom() - 3.0),
                );
                outcome.card(
                    ui,
                    entry,
                    file,
                    images,
                    Card {
                        index,
                        quick,
                        marked: sheet
                            .quick
                            .as_deref()
                            .is_some_and(|s| s.indices.contains(&index))
                            || marks.marked(index),
                        picked: marks.picks.contains(&entry.path),
                        rejected: marks.rejected.contains(&entry.path),
                        rect,
                        preview,
                        name,
                    },
                );
                if let Some((bursts, members)) = sheet.stacks
                    && let Some(&best) = members.get(&index)
                {
                    let region = Rect::from_min_size(
                        preview.right_bottom() - egui::vec2(30., 30.),
                        Vec2::splat(29.),
                    );
                    let hover = ui.rect_contains_pointer(preview);
                    if best
                        || hover
                        || !members.is_empty()
                            && sheet.badges.is_some_and(|b| !b.contains_key(&index))
                    {
                        let star =
                            ui.interact(region, ui.id().with(("best", index)), Sense::click());
                        ui.painter().circle_filled(
                            region.center(),
                            12.,
                            Color32::from_black_alpha(155),
                        );
                        panel_ui::glyph(
                            ui,
                            region.shrink(4.),
                            Glyph::Star(best),
                            if best {
                                Color32::from_rgb(255, 203, 71)
                            } else {
                                Color32::WHITE
                            },
                        );
                        if star.on_hover_text(crate::i18n::tr("Best shot")).clicked() {
                            outcome.best = Some(index);
                            outcome.clicked_index = None;
                            outcome.selected = None;
                        }
                    }
                    if hover
                        && let Some(group) = bursts.get(&index)
                        && sheet.badges.is_some_and(|b| !b[&index].1)
                        && sheet
                            .quick
                            .as_ref()
                            .is_none_or(|s| s.indices.is_empty() && !s.mode)
                        && let Some(pos) = ui.input(|i| {
                            i.modifiers
                                .is_none()
                                .then(|| i.pointer.hover_pos())
                                .flatten()
                        })
                        && pos.y > preview.top() + 24.
                        && pos.y < preview.bottom() - 30.
                    {
                        let frac = ((pos.x - preview.left()) / preview.width()).clamp(0., 1.);
                        let n = ((frac * group.len() as f32) as usize).min(group.len() - 1);
                        let photo = &sheet.entries[group[n]];
                        if images.online_only(&photo.path) || images.texture(&photo.path).is_some()
                        {
                            let area = preview;
                            ui.painter().rect_filled(area, 6, ui.visuals().panel_fill);
                            if let Some(tex) = images.texture(&photo.path) {
                                let scale = (area.size() / tex.size_vec2()).min_elem();
                                egui::Image::new(tex).corner_radius(5).paint_at(
                                    ui,
                                    Rect::from_center_size(area.center(), tex.size_vec2() * scale),
                                );
                            } else {
                                panel_ui::cloud_preview(ui, area);
                            }
                            let painter = ui.painter();
                            painter.rect_filled(name, 2, ui.visuals().panel_fill);
                            panel_ui::clipped_text(
                                ui,
                                name,
                                &photo.name,
                                11.5,
                                ui.visuals().text_color(),
                            );
                            let step = area.width() / group.len() as f32;
                            painter.rect_filled(
                                Rect::from_min_size(
                                    area.min + egui::vec2(step * n as f32, 0.),
                                    egui::vec2(step, 3.),
                                ),
                                1,
                                ui.visuals().selection.stroke.color,
                            );
                            if outcome.clicked_index == Some(index) {
                                outcome.selected = Some((photo.path.clone(), false));
                            }
                        }
                        if images.needs(&photo.path, preview.width())
                            && outcome.missing.len() < THUMBNAIL_BATCH
                        {
                            outcome.missing.push(photo.path.clone());
                        }
                    }
                }
                if let Some(&(n, open)) = sheet.badges.and_then(|b| b.get(&index)) {
                    let badge = Rect::from_min_size(
                        preview.left_bottom() + egui::vec2(3., -25.),
                        egui::vec2(54., 23.),
                    );
                    let text = format!("{} {n}", if open { "−" } else { "+" });
                    if ui
                        .put(badge, egui::Button::new(text).corner_radius(7))
                        .on_hover_text(crate::i18n::tr("Photo Stacks"))
                        .clicked()
                    {
                        outcome.stack = Some(index);
                        outcome.clicked_index = None;
                        outcome.selected = None;
                    }
                }
            }
        }
        // Sticky date for the first visible group, only during scrolling.
        if !sheet.rows.is_empty() && sheet.quick.is_some() {
            let id = ui.id().with("scroll-date");
            let now = ui.input(|i| i.time);
            let previous = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(id, || (viewport.min.y, f64::NEG_INFINITY))
                    .to_owned()
            });
            if (previous.0 - viewport.min.y).abs() > 0.25 {
                ui.data_mut(|d| d.insert_temp(id, (viewport.min.y, now)));
                ui.ctx().request_repaint();
            }
            let age = now - previous.1;
            if age < 0.95 {
                let first = rows
                    .visible(viewport.min.y, viewport.max.y)
                    .start
                    .min(sheet.rows.len() - 1);
                let section = sheet.rows[first].section;
                let start = sheet.rows.partition_point(|r| r.section < section);
                if let Some(label) = sheet.rows.get(start).and_then(|r| r.heading.as_ref()) {
                    let p = ui.clip_rect().right_top() + egui::vec2(-102., 26.);
                    crate::viewer::pill(
                        ui,
                        p,
                        crate::i18n::tr(label),
                        ((0.95 - age) * 6.).min(1.) as f32,
                    );
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(
                            (0.78 - age).max(0.035),
                        ));
                }
            }
        }
        if let Some(rect) = marquee {
            let ink = ui.visuals().selection.stroke.color;
            ui.painter().rect(
                rect,
                4,
                ink.gamma_multiply(0.12),
                Stroke::new(1.2_f32, ink),
                StrokeKind::Inside,
            );
        }
    });
    outcome
}

// Read the same state as ScrollArea::id_salt before computing the visible rows.
fn scroll_offset(ui: &egui::Ui, salt: impl std::hash::Hash) -> Vec2 {
    let id = ui.make_persistent_id(egui::Id::new(salt));
    egui::scroll_area::State::load(ui.ctx(), id).map_or(Vec2::ZERO, |state| state.offset)
}

// Keep visible items still. At an edge, reveal only the clipped part of the item.
fn reveal_offset(current: f32, view: f32, start: f32, size: f32) -> f32 {
    let room = (view - size).max(0.);
    current.clamp((start - room).max(0.), start)
}

pub(crate) fn horizontal_list(
    ui: &egui::Ui,
    salt: impl std::hash::Hash + Copy,
    focus: Option<usize>,
    width: f32,
    gap: f32,
) -> egui::ScrollArea {
    let area = egui::ScrollArea::horizontal().id_salt(salt);
    let Some(column) = focus else { return area };
    area.horizontal_scroll_offset(reveal_offset(
        scroll_offset(ui, salt).x,
        ui.available_width(),
        column as f32 * (width + gap),
        width,
    ))
}

pub(crate) fn vertical_list(
    ui: &egui::Ui,
    salt: impl std::hash::Hash + Copy,
    focus: Option<usize>,
    height: f32,
    gap: f32,
    viewport: f32,
) -> egui::ScrollArea {
    let area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(viewport);
    let Some(row) = focus else { return area };
    let start = row as f32 * (height + gap);
    area.vertical_scroll_offset(reveal_offset(
        scroll_offset(ui, salt).y,
        viewport,
        start,
        height,
    ))
}

fn visible(min: f32, max: f32, stride: f32, count: usize) -> Range<usize> {
    let start = ((min / stride).floor() as usize).min(count.saturating_sub(1));
    let end = ((max / stride).ceil() as usize)
        .saturating_add(1)
        .min(count);
    start..end
}

struct Card {
    index: usize,
    quick: bool,
    marked: bool,
    rect: Rect,
    preview: Rect,
    name: Rect,
    picked: bool,
    rejected: bool,
}

impl Outcome {
    fn card(
        &mut self,
        ui: &egui::Ui,
        entry: &Entry,
        file: Option<&Path>,
        images: &ThumbnailCache,
        card: Card,
    ) {
        let Card {
            index,
            quick,
            marked,
            picked,
            rejected,
            rect,
            preview,
            name,
        } = card;
        if !ui.is_rect_visible(rect) {
            return;
        }
        let selected = Some(entry.path.as_path()) == file;
        let response = ui.interact(rect, ui.make_persistent_id(&entry.path), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected || marked,
                images.label(&entry.path, &entry.name),
            )
        });
        let visuals = ui.visuals();
        let (fill, line) = crate::theme::photo_style(ui, &response, selected, marked);
        let painter = ui.painter();
        if marked || selected || response.hovered() {
            let shade = if visuals.dark_mode { 46 } else { 18 };
            painter.rect_filled(
                rect.translate(egui::vec2(0., 2.)).expand(1.),
                11,
                Color32::from_black_alpha(shade),
            );
        }
        painter.rect(rect, 10, fill, line, StrokeKind::Inside);
        let preview_fill = visuals
            .panel_fill
            .lerp_to_gamma(visuals.text_color(), 0.075);
        painter.rect_filled(preview, 6, preview_fill);

        if !entry.directory
            && self.missing.len() < THUMBNAIL_BATCH
            && images.needs(
                &entry.path,
                preview.size().max_elem() * ui.ctx().pixels_per_point(),
            )
        {
            self.missing.push(entry.path.clone());
        }
        if !entry.directory
            && let Some(texture) = images.texture(&entry.path)
        {
            let area = preview.shrink2(egui::vec2(3.0_f32.min(preview.width() * 0.25), 3.0));
            let pixels = texture.size_vec2();
            let scale = (area.size() / pixels).min_elem();
            let image_rect = Rect::from_center_size(area.center(), pixels * scale);
            painter.rect_filled(
                image_rect.translate(egui::vec2(0., 1.5)).expand(0.8),
                6,
                Color32::from_black_alpha(31),
            );
            egui::Image::new(texture)
                .corner_radius(5)
                .paint_at(ui, Rect::from_center_size(area.center(), pixels * scale));
        } else if preview.width() >= 18.0 {
            let side = if entry.directory { 42.0_f32 } else { 25.0_f32 };
            let icon = Rect::from_center_size(
                preview.center(),
                Vec2::splat(side.min(preview.size().min_elem())),
            );
            if entry.directory {
                panel_ui::folder_art(ui, icon);
            } else if images.online_only(&entry.path) {
                panel_ui::cloud_preview(ui, preview);
            } else {
                let ink = visuals.weak_text_color();
                if preview.width() > 68. && preview.height() > 54. {
                    let inset = preview.size() * 0.18;
                    painter.rect_filled(preview.shrink2(inset), 8, ink.gamma_multiply(0.07));
                }
                panel_ui::glyph(ui, icon, Glyph::Image, ink.gamma_multiply(0.7));
            }
        }
        if marked {
            let badge =
                Rect::from_center_size(preview.left_top() + egui::vec2(11., 11.), Vec2::splat(19.));
            let fill = if visuals.dark_mode {
                Color32::from_rgb(130, 205, 255)
            } else {
                Color32::from_rgb(38, 93, 184)
            };
            painter.rect(
                badge,
                6,
                fill,
                Stroke::new(1.2_f32, visuals.window_fill),
                StrokeKind::Inside,
            );
            panel_ui::glyph(
                ui,
                badge.shrink(2.),
                Glyph::Check,
                if visuals.dark_mode {
                    Color32::from_rgb(13, 35, 55)
                } else {
                    Color32::WHITE
                },
            );
        }
        if quick {
            let center = preview.right_top() + egui::vec2(-10., 10.);
            let hit = Rect::from_center_size(center, Vec2::splat(27.));
            let pick = ui.interact(hit, response.id.with("pick"), Sense::click());
            let action = crate::i18n::tr(if picked { "Unpick" } else { "Pick" });
            pick.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, picked, action)
            });
            if picked
                || rejected
                || selected
                || response.hovered()
                || pick.hovered()
                || pick.has_focus()
            {
                let color = if picked {
                    Color32::from_rgb(0, 117, 103)
                } else if rejected {
                    Color32::from_rgb(175, 64, 74)
                } else {
                    Color32::from_black_alpha(if pick.hovered() { 180 } else { 90 })
                };
                painter.circle(center, 9., color, Stroke::new(1.3_f32, Color32::WHITE));
                if picked || rejected || pick.hovered() {
                    panel_ui::glyph(
                        ui,
                        hit.shrink(6.),
                        if rejected && !pick.hovered() {
                            Glyph::Close
                        } else {
                            Glyph::Check
                        },
                        Color32::WHITE,
                    );
                }
            }
            if pick.clicked() {
                self.toggle_pick = Some((entry.path.clone(), index));
            }
            pick.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{action}  ·  P"));
        } else if picked || rejected {
            badge(ui, preview, rejected, 1.);
        }
        if entry.edited {
            // The selection check owns the left corner, Picks the right.
            let mut space = preview;
            if marked {
                space.min.x += 22.;
            }
            space.max.x -= 22.;
            edit_badge(ui, space);
        }
        if selected && self.selected.is_none() {
            self.origin = Some(preview);
        }

        panel_ui::clipped_text(ui, name, &entry.name, 11.5, visuals.text_color());
        if response.clicked() && self.toggle_pick.is_none() {
            self.origin = Some(preview);
            self.clicked_index = Some(index);
            self.selected = Some((entry.path.clone(), entry.directory));
        }
        if !entry.directory && (response.secondary_clicked() || response.context_menu_opened()) {
            self.context = Some((index, response.clone()));
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if images.online_only(&entry.path) {
            response.on_hover_text(format!(
                "{}
{}",
                entry.path.display(),
                crate::i18n::tr("Online only · Open to download")
            ));
        } else if !quick && !entry.directory && response.hovered() {
            self.hovered_image = Some((entry.path.clone(), rect.intersect(ui.clip_rect())));
            if !ui.input(|i| i.key_down(egui::Key::Space)) {
                use crate::i18n::tr;
                response.on_hover_text(format!(
                    "{}\n{}  ·  {}",
                    entry.name,
                    tr("Space"),
                    tr("Hold to preview")
                ));
            }
        } else {
            response.on_hover_text(entry.path.display().to_string());
        }
    }
}

pub(crate) fn edit_badge(ui: &egui::Ui, preview: Rect) {
    if preview.size().min_elem() < 20. {
        return;
    }
    let c = preview.left_top() + egui::vec2(9., 9.);
    ui.painter().circle(
        c,
        8.,
        ui.visuals().panel_fill,
        Stroke::new(1_f32, ui.visuals().selection.stroke.color),
    );
    panel_ui::glyph(
        ui,
        Rect::from_center_size(c, Vec2::splat(12.)),
        Glyph::Rename,
        ui.visuals().selection.stroke.color,
    );
}

pub(crate) fn badge(ui: &egui::Ui, preview: Rect, rejected: bool, scale: f32) {
    if preview.width() < 20. {
        return;
    }
    let mark = preview.right_top() + egui::vec2(-7., 7.);
    ui.painter().circle(
        mark,
        7.5 * scale,
        if rejected {
            Color32::from_rgb(175, 64, 74)
        } else {
            Color32::from_rgb(0, 117, 103)
        },
        Stroke::new(1.0_f32, Color32::WHITE),
    );
    panel_ui::glyph(
        ui,
        Rect::from_center_size(mark, Vec2::splat(13. * scale)),
        if rejected { Glyph::Close } else { Glyph::Check },
        Color32::WHITE,
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_scrolls_only_past_the_visible_edges() {
        assert_eq!(reveal_offset(120., 200., 145., 40.), 120.);
        assert_eq!(reveal_offset(120., 200., 280., 40.), 120.);
        assert_eq!(reveal_offset(120., 200., 290., 40.), 130.);
        assert_eq!(reveal_offset(120., 200., 110., 40.), 110.);
        assert_eq!(reveal_offset(120., 200., 0., 40.), 0.);
        assert_eq!(reveal_offset(120., 20., 240., 40.), 240.);
    }

    #[test]
    fn galleries_scroll_to_selection_and_only_request_visible_thumbnails() {
        let folder = tempfile::tempdir().unwrap();
        for index in 0..120 {
            std::fs::File::create(folder.path().join(format!("image-{index:03}.png"))).unwrap();
        }
        let entries = crate::work::folder(folder.path()).unwrap();
        let selected = entries[84].path.as_path();
        let cache = ThumbnailCache::new();

        for render in [filmstrip, contact_sheet] {
            let context = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(330.0, 235.0),
                )),
                ..egui::RawInput::default()
            };
            let _ = context.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let result = render(
                        ui,
                        &entries,
                        Some(selected),
                        &cache,
                        Marks {
                            picks: &Default::default(),
                            selection: None,
                            rejected: &Default::default(),
                        },
                        Some(84),
                        1.,
                    );
                    assert!(result.missing.iter().any(|path| path == selected));
                    assert!(result.missing.len() <= THUMBNAIL_BATCH);
                    assert!(!result.missing.contains(&entries[0].path));
                });
            });
        }
    }
}
