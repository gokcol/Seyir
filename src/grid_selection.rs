//! Temporary selection in displayed order. Persistent Picks live separately.
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Selection {
    pub indices: BTreeSet<usize>,
    pub mode: bool,
    pub changed: bool,
    pub anchor: Option<usize>,
    drag: Option<Drag>,
}
struct Drag {
    start: Pos2,
    base: BTreeSet<usize>,
    moved: bool,
}
impl Selection {
    pub fn clear(&mut self) -> bool {
        let had = self.mode || !self.indices.is_empty() || self.drag.is_some();
        *self = Self::default();
        self.changed = true;
        had
    }
    pub fn click(&mut self, index: usize, cursor: usize, modifiers: egui::Modifiers) -> bool {
        let additive = modifiers.command || modifiers.ctrl;
        if modifiers.shift {
            let start = *self.anchor.get_or_insert(cursor);
            if !additive {
                self.indices.clear();
            }
            self.indices.extend(start.min(index)..=start.max(index));
        } else if additive || self.mode {
            self.anchor = Some(index);
            if !self.indices.insert(index) {
                self.indices.remove(&index);
            }
        } else {
            return false;
        }
        self.changed = true;
        true
    }
    pub fn select_all(&mut self, count: usize) {
        self.indices = (0..count).collect();
        self.changed = true;
    }

    /// Retain the start in content coordinates, even when the viewport scrolls.
    pub fn marquee(
        &mut self,
        ui: &egui::Ui,
        origin: Pos2,
        stride: Vec2,
        cols: usize,
        len: usize,
    ) -> Option<Rect> {
        let (pointer, pressed, down, mods, touch) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers,
                i.any_touches(),
            )
        });
        let view = ui.clip_rect().intersect(Rect::from_min_size(
            origin,
            egui::vec2(
                cols as f32 * stride.x - super::GAP,
                len.div_ceil(cols) as f32 * stride.y,
            ),
        ));
        let Some(point) = pointer.filter(|_| !touch && ui.is_enabled()) else {
            self.drag = None;
            return None;
        };
        if pressed && view.contains(point) && ui.ctx().layer_id_at(point) == Some(ui.layer_id()) {
            self.drag = Some(Drag {
                start: (point - origin).to_pos2(),
                base: if mods.command || mods.ctrl || mods.shift {
                    self.indices.clone()
                } else {
                    BTreeSet::new()
                },
                moved: false,
            });
        }
        let drag = self.drag.as_mut()?;
        let start = origin + drag.start.to_vec2();
        if !down {
            self.drag = None;
            return None;
        }
        if !drag.moved && start.distance(point) < 6. {
            return None;
        }
        drag.moved = true;
        self.changed = true;
        let rect = Rect::from_two_pos(start, point);
        let local = rect.translate(-origin.to_vec2());
        let row0 = (local.top() / stride.y) as usize;
        let row1 = ((local.bottom() / stride.y) as usize + 1).min(len.div_ceil(cols));
        let col0 = (local.left() / stride.x) as usize;
        let col1 = ((local.right() / stride.x) as usize + 1).min(cols);
        self.indices.clone_from(&drag.base);
        for row in row0..row1 {
            for col in col0..col1 {
                let i = row * cols + col;
                let cell = Rect::from_min_size(
                    origin + egui::vec2(col as f32 * stride.x, row as f32 * stride.y),
                    stride - Vec2::splat(super::GAP),
                );
                if i < len && cell.intersects(rect) {
                    self.indices.insert(i);
                }
            }
        }
        self.anchor = self.indices.first().copied();
        if point.y < view.top() || point.y > view.bottom() {
            ui.scroll_to_rect(Rect::from_center_size(point, Vec2::splat(10.)), None);
            ui.ctx().request_repaint();
        }
        Some(rect)
    }
}
