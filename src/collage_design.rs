//! The design stores a partition of a small grid, independent of photo order.
use super::*;
use egui::Pos2;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Cell {
    x: u8,
    y: u8,
    right: u8,
    bottom: u8,
}

impl Cell {
    fn unit(x: u8, y: u8) -> Self {
        Self {
            x,
            y,
            right: x + 1,
            bottom: y + 1,
        }
    }

    fn intersects(self, b: Self) -> bool {
        self.x < b.right && b.x < self.right && self.y < b.bottom && b.y < self.bottom
    }

    fn union(self, b: Self) -> Self {
        Self {
            x: self.x.min(b.x),
            y: self.y.min(b.y),
            right: self.right.max(b.right),
            bottom: self.bottom.max(b.bottom),
        }
    }

    fn units(self) -> impl Iterator<Item = Self> {
        (self.y..self.bottom).flat_map(move |y| (self.x..self.right).map(move |x| Self::unit(x, y)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Design {
    cols: u8,
    rows: u8,
    frames: Vec<Cell>,
}

impl Design {
    fn grid(cols: u8, rows: u8) -> Self {
        let all = Cell {
            x: 0,
            y: 0,
            right: cols,
            bottom: rows,
        };
        Self {
            cols,
            rows,
            frames: all.units().collect(),
        }
    }

    pub(super) fn for_count(n: usize) -> Self {
        let n = n.clamp(2, WALL_LIMIT);
        let cols = (n as f32).sqrt().ceil() as u8;
        let rows = n.div_ceil(cols as usize) as u8;
        let mut grid = Self::grid(cols, rows);
        // Absorb spare cells into a leading feature frame, preserving exactly n slots.
        if grid.frames.len() > n {
            grid.merge(0, grid.frames.len() - n);
        }
        grid
    }

    pub(super) fn fits_collage(&self) -> bool {
        self.cols <= 8 && self.rows <= 8
    }
    pub(super) fn valid(&self) -> bool {
        if !(1..=20).contains(&self.cols)
            || !(1..=20).contains(&self.rows)
            || !(2..=WALL_LIMIT).contains(&self.frames.len())
        {
            return false;
        }
        let mut used = [false; WALL_LIMIT];
        for f in &self.frames {
            if f.x >= f.right || f.y >= f.bottom || f.right > self.cols || f.bottom > self.rows {
                return false;
            }
            for p in f.units() {
                if std::mem::replace(
                    &mut used[p.y as usize * self.cols as usize + p.x as usize],
                    true,
                ) {
                    return false;
                }
            }
        }
        used[..self.cols as usize * self.rows as usize]
            .iter()
            .all(|b| *b)
    }

    // Never cut through a previous merge. Extend the selection to contain it.
    fn selection(&self, first: usize, last: usize) -> Option<Cell> {
        let mut block = self.frames.get(first)?.union(*self.frames.get(last)?);
        loop {
            let before = block;
            for &f in &self.frames {
                if block.intersects(f) {
                    block = block.union(f);
                }
            }
            if before == block {
                return Some(block);
            }
        }
    }
    pub(super) fn merge(&mut self, a: usize, b: usize) {
        let Some(block) = self.selection(a, b) else {
            return;
        };
        if self.frames.iter().all(|&f| block.intersects(f)) {
            return;
        }
        self.frames.retain(|&f| !block.intersects(f));
        self.frames.push(block);
        self.frames.sort_by_key(|f| (f.y, f.x));
    }
    pub(super) fn split(&mut self, i: usize) {
        if let Some(&block) = self.frames.get(i) {
            self.frames.remove(i);
            self.frames.extend(block.units());
            self.frames.sort_by_key(|f| (f.y, f.x));
        }
    }
    pub(super) fn slots(&self, area: Rect, gap: f32) -> Vec<Rect> {
        let dims = vec2(self.cols as f32, self.rows as f32);
        let gap = Vec2::splat(gap.min((area.size() / dims).min_elem() * 0.36));
        let step = (area.size() + gap) / dims;
        let point = |x: u8, y: u8| area.min + step * vec2(x as f32, y as f32);
        self.frames
            .iter()
            .map(|f| Rect::from_min_max(point(f.x, f.y), point(f.right, f.bottom) - gap))
            .collect()
    }
}

impl Plan {
    pub(super) fn design(&self) -> Design {
        self.design.clone().unwrap_or_else(|| {
            Design::for_count(if self.frame_count() < 2 {
                DEFAULT_COUNT
            } else {
                self.frame_count()
            })
        })
    }
    pub(super) fn custom_count(&self) -> usize {
        self.design().frames.len()
    }
    pub(super) fn frames_match(&self) -> bool {
        self.template != Template::Custom || self.design().frames.len() == self.photos.len()
    }
}

const STORE: &str = "collage-layouts.json";
fn library(path: &Path) -> Result<Vec<Design>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > 1024 * 1024 {
        return Err("Invalid template library".into());
    }
    let designs: Vec<Design> = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if !designs.iter().all(Design::valid) {
        return Err("Invalid template library".into());
    }
    Ok(designs)
}
fn save(path: &Path, design: Design) -> Result<Vec<Design>, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let target = crate::output::target_metadata(path)?;
    let mut list = library(path)?;
    list.retain(|d| d != &design);
    list.insert(0, design);
    let data = serde_json::to_vec(&list).map_err(|e| e.to_string())?;
    if data.len() > 1024 * 1024 {
        return Err("Template library is full".into());
    }
    crate::output::write_file(path, target, |file| {
        use std::io::Write;
        file.write_all(&data).map_err(|e| e.to_string())
    })?;
    Ok(list)
}

#[derive(Default)]
pub(super) struct Designer {
    pub editing: bool,
    selected: Option<(usize, usize)>,
    saved: Option<Vec<Design>>,
}

impl Editor {
    pub(super) fn design_canvas(&mut self, ui: &mut Ui, slots: &[Rect]) {
        let Some(bounds) = slots.iter().copied().reduce(Rect::union) else {
            return;
        };
        let response = ui.interact(bounds, ui.id().with("design-grid"), Sense::click_and_drag());
        let hit = |p: Pos2| slots.iter().position(|s| s.contains(p));
        if response.drag_started() || response.clicked() {
            let point = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos());
            self.designer.selected = point.and_then(hit).map(|i| (i, i));
        }
        if (response.dragged() || response.drag_stopped())
            && let Some(i) = response.interact_pointer_pos().and_then(hit)
            && let Some((_, end)) = &mut self.designer.selected
        {
            *end = i
        }
        let design = self.plan.design();
        let block = self
            .designer
            .selected
            .and_then(|(a, b)| design.selection(a, b));
        for (i, (&slot, &f)) in slots.iter().zip(&design.frames).enumerate() {
            let selected = block.is_some_and(|s| s.intersects(f));
            let color = if selected {
                ui.visuals().selection.stroke.color
            } else {
                Color32::WHITE
            };
            ui.painter().rect_filled(
                slot,
                2,
                if selected {
                    color.gamma_multiply(0.42)
                } else {
                    Color32::from_black_alpha(50)
                },
            );
            ui.painter().rect_stroke(
                slot,
                2,
                (if selected { 3. } else { 1. }, color),
                StrokeKind::Inside,
            );
            if slot.size().min_elem() > 22. {
                ui.painter().text(
                    slot.center(),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    FontId::proportional(13.),
                    Color32::WHITE,
                );
            }
        }
        response.on_hover_cursor(egui::CursorIcon::Crosshair);
    }

    pub(super) fn design_controls(&mut self, ui: &mut Ui) {
        let mut d = self.plan.design();
        let old = d.clone();
        if !self.designer.editing {
            if ui
                .add(ActionButton::row(Glyph::Grid, tr("Edit layout")))
                .clicked()
            {
                self.designer.editing = true;
                self.reframing = false;
            }
            let path = crate::path_list::config_path(STORE);
            let saved = self
                .designer
                .saved
                .get_or_insert_with(|| path.and_then(|p| library(&p).ok()).unwrap_or_default());
            if !saved.is_empty() {
                ui.menu_button(tr("My templates"), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(200.)
                        .show(ui, |ui| {
                            for item in saved.iter() {
                                let (r, response) =
                                    ui.allocate_exact_size(vec2(96., 64.), Sense::click());
                                for frame in item.slots(r, 2.) {
                                    ui.painter().rect_filled(
                                        frame,
                                        2,
                                        ui.visuals().selection.stroke.color,
                                    );
                                }
                                if response
                                    .on_hover_text(format!(
                                        "{} · {}",
                                        tr("Frames"),
                                        item.frames.len()
                                    ))
                                    .clicked()
                                {
                                    if !item.fits_collage() {
                                        self.plan.set_wall(true);
                                        self.plan.template = Template::Custom;
                                    }
                                    if self.plan.frame_count() != item.frames.len() {
                                        self.plan.empty_frames.clear();
                                    }
                                    self.plan.design = Some(item.clone());
                                    self.designer.selected = None;
                                    ui.close();
                                }
                            }
                        });
                });
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.strong(tr("Edit layout"));
            if ui.add(ActionButton::new(Glyph::Check, "Done")).clicked() {
                self.designer.editing = false;
                self.designer.selected = None;
            }
        });
        let max = if self.plan.wall { 20 } else { 8 };
        let mut count = d.frames.len();
        ui.horizontal(|ui| {
            ui.label(tr("Frames"));
            if ui
                .add(egui::DragValue::new(&mut count).range(2..=self.plan.limit()))
                .changed()
            {
                d = Design::for_count(count)
            }
            ui.weak(format!(" / {}", self.plan.photos.len()));
        });
        let (mut cols, mut rows) = (d.cols, d.rows);
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut cols).range(1..=max))
                .on_hover_text(tr("Columns"));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut rows).range(1..=max))
                .on_hover_text(tr("Rows"));
            if ui
                .add(ActionButton::new(Glyph::Refresh, "Reset").compact(true))
                .clicked()
            {
                d = Design::grid(cols.max(u8::from(rows == 1) + 1), rows)
            }
        });
        if (cols, rows) != (old.cols, old.rows) && d == old && (cols > 1 || rows > 1) {
            d = Design::grid(cols, rows)
        }
        let selected = self
            .designer
            .selected
            .filter(|(_, b)| *b < d.frames.len() && d == old);
        let group = selected.and_then(|(a, b)| d.selection(a, b));
        let can_merge = group
            .is_some_and(|g| d.frames.iter().any(|&f| !g.intersects(f)) && !d.frames.contains(&g));
        let can_split = group.is_some_and(|g| d.frames.contains(&g) && g != Cell::unit(g.x, g.y));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(can_merge, ActionButton::new(Glyph::Collage, "Merge"))
                .clicked()
                && let Some((a, b)) = selected
            {
                d.merge(a, b)
            }
            if ui
                .add_enabled(can_split, ActionButton::new(Glyph::Grid, "Split"))
                .clicked()
                && let Some((a, _)) = selected
            {
                d.split(a)
            }
        });
        ui.small(tr("Drag across cells to merge. Select a frame to split."));
        let path = crate::path_list::config_path(STORE);
        if ui
            .add(ActionButton::row(Glyph::Save, tr("Save template")))
            .clicked()
            && let Some(path) = &path
        {
            match save(path, d.clone()) {
                Ok(list) => {
                    self.designer.saved = Some(list);
                    self.message = Some(Ok(SaveNotice::new(tr("Saved").into())))
                }
                Err(e) => self.message = Some(Err(e)),
            }
        }
        let saved = self
            .designer
            .saved
            .get_or_insert_with(|| path.and_then(|p| library(&p).ok()).unwrap_or_default());
        if !saved.is_empty() {
            ui.menu_button(tr("My templates"), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(225.)
                    .show(ui, |ui| {
                        for item in saved.iter() {
                            ui.horizontal(|ui| {
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(48., 38.), Sense::click());
                                for frame in item.slots(rect, 2.) {
                                    ui.painter().rect_filled(
                                        frame,
                                        1,
                                        ui.visuals().selection.stroke.color,
                                    );
                                }
                                let label = format!(
                                    "{} × {} · {}",
                                    item.cols,
                                    item.rows,
                                    item.frames.len()
                                );
                                if ui.selectable_label(item == &d, label).clicked()
                                    || resp.clicked()
                                {
                                    if item.rows > 8 || item.cols > 8 {
                                        self.plan.set_wall(true);
                                        self.plan.template = Template::Custom;
                                    }
                                    d = item.clone();
                                    ui.close();
                                }
                            });
                        }
                    });
            });
        }
        if d != old {
            self.designer.selected = None;
            if self.plan.frame_count() != d.frames.len() {
                self.plan.empty_frames.clear();
            }
            self.plan.design = Some(d);
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn designs_partition_the_grid_and_reopen_without_photo_data() {
        for n in 2..=WALL_LIMIT {
            let d = Design::for_count(n);
            assert!(d.valid());
            assert_eq!(d.frames.len(), n);
        }
        let mut d = Design::grid(3, 3);
        d.merge(0, 4);
        assert_eq!(d.frames.len(), 6);
        assert!(d.valid());
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(STORE);
        save(&p, d.clone()).unwrap();
        assert_eq!(library(&p).unwrap(), [d.clone()]);
        d.split(0);
        assert_eq!(d, Design::grid(3, 3));
        d.frames[0] = d.frames[1];
        assert!(!d.valid());
    }
}
