//! Local targets form contiguous runs in paint order. All members of a run
//! share one immutable header, including in undo snapshots and preview jobs.
//! Full Image is a fixed input to the stack. Its reserved id is zero.
use super::*;
use image::RgbaImage;
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    Difference,
}

impl BlendMode {
    pub(super) const ALL: [Self; 6] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::SoftLight,
        Self::Difference,
    ];
    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
            Self::SoftLight => "Soft Light",
            Self::Difference => "Difference",
        })
    }
    fn channel(self, base: u8, top: u8) -> u8 {
        let (a, b) = (f32::from(base) / 255., f32::from(top) / 255.);
        let c = match self {
            Self::Normal => return top,
            Self::Multiply => a * b,
            Self::Screen => a + b - a * b,
            Self::Overlay if a <= 0.5 => 2. * a * b,
            Self::Overlay => 1. - 2. * (1. - a) * (1. - b),
            Self::Difference => (a - b).abs(),
            Self::SoftLight if b <= 0.5 => a - (1. - 2. * b) * a * (1. - a),
            Self::SoftLight => {
                let d = if a <= 0.25 {
                    ((16. * a - 12.) * a + 4.) * a
                } else {
                    a.sqrt()
                };
                a + (2. * b - 1.) * (d - a)
            }
        };
        (c * 255.).round() as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Layer {
    pub(super) id: u32,
    pub(super) name: String,
    pub(super) opacity: u8,
    #[serde(default)]
    pub(super) blend: BlendMode,
    pub(super) visible: bool,
    pub(super) locked: bool,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: 1,
            name: String::new(),
            opacity: 100,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
        }
    }
}

impl Layer {
    pub(super) fn needs_mix(&self) -> bool {
        self.opacity < 100 || self.blend != BlendMode::Normal
    }

    pub(super) fn unblended(&mut self) {
        self.opacity = 100;
        self.blend = BlendMode::Normal;
    }

    pub(super) fn base() -> Arc<Self> {
        Arc::new(Self {
            id: 0,
            ..Self::default()
        })
    }

    pub(super) fn label(&self) -> String {
        if self.name.is_empty() {
            format!("{} {}", tr("Layer"), self.id)
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone)]
pub(crate) enum LayerCommand {
    New,
    Select,
    Rename(String),
    Opacity(u8),
    Blend(BlendMode),
    Visibility,
    Lock,
    UnlockPositions,
    Earlier,
    Later,
    Delete,
    Move,
    Transfer(Option<u32>),
}

impl Area {
    pub(super) fn shown(&self) -> bool {
        self.visible && self.layer.visible
    }

    // Position locks don't prevent editing the adjustment settings.
    pub(super) fn fixed(&self) -> bool {
        self.locked || self.layer.locked || !self.layer.visible
    }

    fn local(&self) -> bool {
        !self.full && !self.effect.unrestricted_healing()
    }
}

// This is a tool state, never part of a saved project.
#[derive(Default)]
pub(super) struct Movement {
    start: Option<(Pos2, Vec<Rect>)>,
}

// The document limit includes the fixed Full Image target, if present.
pub(super) const MAX_TARGETS: usize = 1024;

impl CropSelection {
    pub(super) fn layer_range(&self, index: usize) -> Range<usize> {
        let id = self.areas[index].layer.id;
        let other = |a: &Area| a.layer.id != id;
        let start = self.areas[..index]
            .iter()
            .rposition(other)
            .map_or(0, |i| i + 1);
        let end = self.areas[index..]
            .iter()
            .position(other)
            .map_or(self.areas.len(), |i| index + i);
        start..end
    }

    pub(super) fn layer_starts(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.areas.len()).filter(|&i| {
            !self.areas[i].full && (i == 0 || self.areas[i - 1].layer.id != self.areas[i].layer.id)
        })
    }

    pub(super) fn custom_layers(&self) -> bool {
        self.areas
            .iter()
            .any(|a| !a.full && *a.layer != Layer::default())
    }

    fn next_layer(&self) -> Arc<Layer> {
        let highest = self.areas.iter().map(|a| a.layer.id).max().unwrap_or(0);
        let id = highest.checked_add(1).unwrap_or_else(|| {
            (1..)
                .find(|id| self.areas.iter().all(|a| a.layer.id != *id))
                .unwrap()
        });
        Arc::new(Layer {
            id,
            ..Layer::default()
        })
    }

    pub(super) fn can_reorder(&self, from: usize, to: usize) -> bool {
        let a = &self.areas[from];
        !a.full && !a.layer.locked && self.areas.get(to).is_some_and(|b| b.layer.id == a.layer.id)
    }

    // All creation paths (paste, duplicate, pen, lift, Add Area) end here.
    pub(super) fn insert_in_layer(&mut self, mut item: Area) {
        let active = &self.areas[self.active];
        let index = if active.full {
            self.areas
                .len()
                .checked_sub(1)
                .filter(|&i| !self.areas[i].full)
        } else {
            Some(self.active)
        };
        let at = if let Some(i) = index.filter(|&i| {
            let l = &self.areas[i].layer;
            !l.locked && l.visible
        }) {
            item.layer = self.areas[i].layer.clone();
            self.layer_range(i).end
        } else {
            item.layer = self.next_layer();
            self.areas.len()
        };
        self.areas.insert(at, item);
        self.activate(at);
    }

    pub(super) fn can_move_layer(&self, idx: usize) -> bool {
        let group = &self.areas[self.layer_range(idx)];
        group.iter().any(|a| a.shown() && a.local())
            && group.iter().all(|a| a.local() && !a.fixed())
    }

    pub(super) fn can_transfer(&self, idx: usize, dest: Option<u32>) -> bool {
        let Some(a) = self.areas.get(idx) else {
            return false;
        };
        if a.full || a.layer.locked {
            return false;
        }
        match dest {
            None => self.layer_range(idx).len() > 1,
            Some(id) => {
                id != a.layer.id
                    && self
                        .areas
                        .iter()
                        .any(|b| !b.full && b.layer.id == id && !b.layer.locked)
            }
        }
    }

    fn transfer(&mut self, index: usize, dest: Option<u32>) {
        if !self.can_transfer(index, dest) {
            return;
        }
        let mut a = self.areas.remove(index);
        let at = if let Some(id) = dest {
            let last = self.areas.iter().rposition(|b| b.layer.id == id).unwrap();
            a.layer = self.areas[last].layer.clone();
            last + 1
        } else {
            a.layer = self.next_layer();
            self.areas.len()
        };
        // Keep photo coordinates, masks, inserts and individual visibility intact.
        self.areas.insert(at, a);
        self.active = at;
        self.activate(at);
    }

    pub(super) fn layer_command(&mut self, index: usize, cmd: LayerCommand) {
        use LayerCommand::*;
        if index >= self.areas.len() {
            return;
        }
        if matches!(cmd, New) {
            if self.areas.len() >= MAX_TARGETS {
                return;
            }
            let header = self.next_layer();
            self.add_area(false);
            let new = self.areas.remove(self.active);
            self.areas.push(Area {
                layer: header,
                ..new
            });
            self.activate(self.areas.len() - 1);
            return;
        }
        if self.areas[index].full {
            return;
        }
        let range = self.layer_range(index);
        let mut layer = (*self.areas[index].layer).clone();
        let active = range.contains(&self.active);
        let focus = if active { self.active } else { index };
        let reset = matches!(cmd, Visibility | Lock);
        match cmd {
            New => unreachable!(),
            Select => {
                self.activate(index);
                return;
            }
            Visibility => layer.visible = !layer.visible,
            Lock => layer.locked = !layer.locked,
            Rename(name) => {
                layer.name = name
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect()
            }
            Blend(mode) => layer.blend = mode,
            Opacity(value) => layer.opacity = value.min(100),
            _ if layer.locked => return,
            Transfer(dest) => {
                self.transfer(index, dest);
                return;
            }
            Move => {
                let enable = !(active && self.layer_move.is_some()) && self.can_move_layer(index);
                self.activate(focus);
                self.toolbar.close_panel();
                self.layer_move = enable.then(Movement::default);
                return;
            }
            UnlockPositions => {
                for a in &mut self.areas[range] {
                    a.locked = false
                }
                return;
            }
            Earlier | Later => {
                let previous = matches!(cmd, Earlier);
                let adjacent = if previous {
                    range.start.checked_sub(1)
                } else {
                    Some(range.end)
                };
                let Some(i) = adjacent.filter(|&i| {
                    self.areas
                        .get(i)
                        .is_some_and(|a| !a.full && !a.layer.locked)
                }) else {
                    return;
                };
                let other = self.layer_range(i);
                let new = if previous {
                    self.areas[other.start..range.end].rotate_right(range.len());
                    focus - other.len()
                } else {
                    self.areas[range.start..other.end].rotate_left(range.len());
                    focus + other.len()
                };
                self.active = new;
                self.activate(new);
                return;
            }
            Delete => {
                if range.len() == self.areas.len() {
                    return;
                }
                let next = if active {
                    range.start
                } else if self.active >= range.end {
                    self.active - range.len()
                } else {
                    self.active
                };
                self.areas.drain(range);
                self.active = next.min(self.areas.len() - 1);
                self.activate(self.active);
                return;
            }
        }
        let shared = Arc::new(layer);
        for a in &mut self.areas[range] {
            a.layer = shared.clone();
        }
        if active && reset {
            self.activate(focus);
            self.toolbar.close_panel();
        }
    }

    pub(super) fn move_layer_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
    ) {
        if !self.can_move_layer(self.active) {
            self.layer_move = None;
            return;
        }
        let range = self.layer_range(self.active);
        let tool = self.layer_move.as_mut().unwrap();
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Move);
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            tool.start = Some((
                pos,
                self.areas[range.clone()].iter().map(|a| a.rect).collect(),
            ));
        }
        if let Some((origin, rects)) = &tool.start
            && let Some(pos) = response.interact_pointer_pos()
            && rects.len() == range.len()
        {
            let delta = (pos - *origin) / image.size();
            Self::translate_layer(&mut self.areas[range], rects, delta);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            tool.start = None;
        }
    }

    fn translate_layer(areas: &mut [Area], rects: &[Rect], delta: Vec2) {
        let bounds = rects.iter().copied().fold(Rect::NOTHING, Rect::union);
        let delta = delta.clamp(
            -bounds.min.to_vec2().max(Vec2::ZERO),
            (Vec2::splat(1.) - bounds.max.to_vec2()).max(Vec2::ZERO),
        );
        for (a, rect) in areas.iter_mut().zip(rects) {
            a.rect = rect.translate(delta);
        }
    }

    pub(super) fn paint_layer_bounds(&self, ui: &egui::Ui, image: Rect, size: [u32; 2]) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(image));
        let mut bounds = Rect::NOTHING;
        for a in &self.areas[self.layer_range(self.active)] {
            if !a.shown() {
                continue;
            }
            bounds = bounds.union(a.world_bounds(size));
            let r = from_image(image, a.fitted(size));
            a.draw_outline(&p, r, Stroke::new(3., Color32::from_black_alpha(150)));
            a.draw_outline(&p, r, Stroke::new(1.5, Color32::WHITE));
        }
        if bounds.is_positive() {
            p.rect_stroke(
                from_image(image, bounds).expand(3.),
                4,
                Stroke::new(2., ui.visuals().selection.stroke.color),
                egui::StrokeKind::Inside,
            );
        }
    }
}

// Interpolate in premultiplied alpha. A partially faded cutout must keep
// the original colour rather than acquiring a black fringe.
pub(super) fn mix(
    before: &RgbaImage,
    after: &mut RgbaImage,
    amount: u8,
    mode: BlendMode,
    coverage: Option<&image::GrayImage>,
) {
    let t = u32::from(amount);
    for (idx, (a, b)) in before.pixels().zip(after.pixels_mut()).enumerate() {
        let mask = coverage.map_or(0, |c| u32::from(c.as_raw()[idx]));
        if a == b && mask == 0 {
            continue;
        }
        let left = (100 - t) * u32::from(a[3]);
        let right = t * u32::from(b[3]);
        let alpha = left + right;
        if alpha > 0 {
            for c in 0..3 {
                let top = u32::from(b[c]);
                let result = if mode == BlendMode::Normal || (mask == 0 && a.0[..3] == b.0[..3]) {
                    top
                } else {
                    // Where the backdrop is translucent, retain the source contribution.
                    // Recover foreground colour before blending. Otherwise even a
                    // near-transparent feather would receive the entire blend.
                    let fg = if mask > 0 && mask < 255 {
                        // A translucent insert covers a larger fraction of the visible
                        // colour over a partially transparent photo. Adjustments that
                        // keep alpha simply interpolate over the original RGB.
                        let fraction = if b[3] > a[3] {
                            (mask as f32 / f32::from(b[3])).min(1.)
                        } else {
                            mask as f32 / 255.
                        };
                        let bg = f32::from(a[c]);
                        let src = (bg + (f32::from(b[c]) - bg) / fraction).round() as u8;
                        (bg + fraction * (f32::from(mode.channel(a[c], src)) - bg)).round() as u32
                    } else {
                        u32::from(mode.channel(a[c], b[c]))
                    };
                    let backdrop = u32::from(a[3]);
                    (fg * backdrop + top * (255 - backdrop) + 127) / 255
                };
                b[c] = ((left * u32::from(a[c]) + right * result + alpha / 2) / alpha) as u8;
            }
        }
        b[3] = ((alpha + 50) / 100) as u8;
    }
}

impl CropSelection {
    pub(super) fn render_into(areas: &[Area], image: &mut RgbaImage, composite: bool) {
        Self::render_until(areas, image, composite, &|| false);
    }

    // One compositing pass per layer, sharing one temporary buffer across
    // partially opaque layers. Ordinary edits need no extra image allocation.
    pub(super) fn render_until(
        areas: &[Area],
        image: &mut RgbaImage,
        composite: bool,
        cancelled: &dyn Fn() -> bool,
    ) {
        let mut backup: Option<RgbaImage> = None;
        let size = [image.width(), image.height()];
        for group in areas.chunk_by(|a, b| a.layer.id == b.layer.id) {
            if cancelled() {
                return;
            }
            let layer = &group[0].layer;
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            if layer.needs_mix() {
                if !group.iter().any(|a| a.shown() && a.effect.active()) {
                    continue;
                }
                if let Some(base) = &mut backup {
                    base.clone_from(image)
                } else {
                    backup = Some(image.clone())
                }
            }
            let mut coverage =
                (layer.blend != BlendMode::Normal).then(|| image::GrayImage::new(size[0], size[1]));
            for area in group {
                if cancelled() {
                    return;
                }
                if let Some(CropAction::Apply {
                    x,
                    y,
                    width,
                    height,
                }) = area.bounds(size)
                {
                    area.effect.apply_layer(
                        image,
                        [x, y, width, height],
                        composite || layer.needs_mix(),
                        coverage.as_mut(),
                    );
                }
            }
            if layer.needs_mix()
                && let Some(base) = &backup
            {
                mix(base, image, layer.opacity, layer.blend, coverage.as_ref());
            }
        }
    }

    // The input to an individual tool includes preceding layers at their
    // chosen opacity, and preceding siblings at full strength.
    pub(super) fn input_before(areas: &[Area], index: usize) -> (Vec<Area>, usize) {
        let mut prior = areas[..index].to_vec();
        let mut start = index;
        if areas[index].layer.needs_mix() {
            for a in prior
                .iter_mut()
                .rev()
                .take_while(|a| a.layer.id == areas[index].layer.id)
            {
                Arc::make_mut(&mut a.layer).unblended();
                start -= 1;
            }
        }
        (prior, start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::{Mode, Shape};
    use LayerCommand::*;
    use image::Rgba;

    fn sample() -> (egui::Context, RgbaImage, CropSelection) {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_pixel(48, 48, Rgba([0, 0, 0, 255]));
        let mut e = CropSelection::new(0.);
        e.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap());
        (ctx, base, e)
    }
    fn solid(ctx: &egui::Context, e: &mut CropSelection, color: [u8; 4]) {
        let item = &mut e.areas[e.active];
        assert!(
            item.effect
                .paste(ctx, Ok(RgbaImage::from_pixel(16, 16, Rgba(color))))
        );
        item.rect = CropSelection::default_area();
    }

    #[test]
    fn layer_opacity_mixes_once_across_overlaps_and_restores_own_eyes() {
        let (ctx, base, mut e) = sample();
        solid(&ctx, &mut e, [255, 0, 0, 255]);
        e.add_area(false);
        solid(&ctx, &mut e, [0, 0, 255, 255]);
        let pixel = |e: &CropSelection| e.apply_areas(base.clone())[(24, 24)].0;
        assert_eq!(pixel(&e), [0, 0, 255, 255]);
        e.layer_command(0, Opacity(50));
        assert_eq!(pixel(&e), [0, 0, 128, 255]);
        assert_eq!(
            e.render_areas(base.clone(), true),
            e.apply_areas(base.clone())
        );
        let (prior, _) = CropSelection::input_before(&e.areas, 1);
        let mut input = base.clone();
        CropSelection::render_into(&prior, &mut input, true);
        assert_eq!(input[(24, 24)].0, [255, 0, 0, 255]);
        e.areas[1].visible = false;
        assert_eq!(pixel(&e), [128, 0, 0, 255]);
        e.layer_command(0, Visibility);
        assert_eq!(e.apply_areas(base.clone()), base);
        assert!(!e.areas[0].contains([48, 48], pos2(0.5, 0.5)));
        e.layer_command(0, Visibility);
        assert!(e.areas[0].visible && !e.areas[1].visible);
        assert_eq!(pixel(&e), [128, 0, 0, 255]);
        e.layer_command(0, Opacity(0));
        assert_eq!(e.apply_areas(base.clone()), base);
        let mut transparent = RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 0]));
        mix(
            &RgbaImage::from_pixel(1, 1, Rgba([120, 60, 140, 255])),
            &mut transparent,
            50,
            BlendMode::Normal,
            None,
        );
        assert_eq!(transparent[(0, 0)].0, [120, 60, 140, 128]);
    }

    #[test]
    fn layers_transfer_real_inserts_and_rotated_areas_preserving_geometry_and_history() {
        let (ctx, base, mut e) = sample();
        e.areas[0].effect.quick_tool(&ctx, Mode::Mono);
        e.areas[0].effect.add_step(&ctx, Mode::Blur);
        e.areas[0].effect.rotation = 17.;
        e.areas[0].effect.shape = Shape::Ellipse;
        e.areas[0].name = "Portrait".into();
        e.add_area(false);
        solid(&ctx, &mut e, [225, 180, 60, 255]);
        e.areas[1].name = "Logo".into();
        e.layer_command(1, New);
        e.areas[2].effect.quick_tool(&ctx, Mode::Pixelate);
        e.layer_command(2, Rename("Details".into()));
        e.layer_command(2, Opacity(75));
        e.reopen_adjustments();
        let before = e.apply_areas(base.clone());
        let portrait = e.areas[0].clone();
        let logo = e.areas[1].clone();
        e.revisit_inventory(&ctx, InventoryAction::Layer(1, Transfer(Some(2))));
        assert_eq!(e.active, 2);
        assert_eq!(e.areas[2].layer.label(), "Details");
        assert_eq!(e.areas[2].rect, logo.rect);
        assert!(e.areas[2].effect.same_edit(&logo.effect));
        assert!(Arc::ptr_eq(&e.areas[1].layer, &e.areas[2].layer));
        assert_eq!(e.changed_since_apply(), Some(true));
        let after = e.apply_areas(base.clone());
        assert_ne!(before, after);
        e.step_area(&ctx, false);
        assert_eq!(e.apply_areas(base.clone()), before);
        assert_eq!(e.changed_since_apply(), Some(false));
        e.step_area(&ctx, true);
        assert_eq!(e.apply_areas(base.clone()), after);
        e.layer_command(0, Transfer(Some(2)));
        assert_eq!(e.layer_starts().count(), 1);
        assert_eq!(e.areas[2].rect, portrait.rect);
        assert!(e.areas[2].effect.same_edit(&portrait.effect));
        e.layer_command(2, Transfer(None));
        assert_eq!(e.layer_starts().count(), 2);
        assert!(e.areas[2].effect.same_edit(&portrait.effect));
        assert_eq!(e.areas[2].name, "Portrait");
        assert!(!e.can_reorder(1, 2));
    }

    #[test]
    fn layer_order_visibility_lock_and_delete_leave_full_image_fixed() {
        let (ctx, base, mut e) = sample();
        e.start_full(false);
        e.layer_command(0, New);
        solid(&ctx, &mut e, [255, 0, 0, 255]);
        e.layer_command(1, New);
        solid(&ctx, &mut e, [0, 0, 255, 255]);
        e.layer_command(2, Earlier);
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [255, 0, 0, 255]);
        e.layer_command(1, Earlier);
        assert!(e.areas[0].full);
        e.layer_command(1, Later);
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [0, 0, 255, 255]);
        e.layer_command(2, Lock);
        assert!(e.areas[2].fixed());
        assert!(!e.can_move_layer(2));
        assert!(!e.can_transfer(1, Some(2)));
        assert!(!e.can_transfer(2, Some(1)));
        assert!(!e.can_transfer(0, Some(1)));
        e.layer_command(2, Delete);
        assert_eq!(e.areas.len(), 3);
        e.layer_command(2, Lock);
        e.revisit_inventory(&ctx, InventoryAction::Layer(2, Delete));
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [255, 0, 0, 255]);
        e.step_area(&ctx, false);
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [0, 0, 255, 255]);
        e.activate(1);
        e.add_area(true);
        assert_eq!(e.layer_range(e.active), 1..3);
        e.lift(&ctx, base.clone(), e.areas[1].rect);
        assert_eq!(e.layer_range(e.active), 1..4);
        assert_eq!(e.areas[4].layer.id, 2);
    }

    #[test]
    fn grouped_movement_clamps_once_and_undo_preserves_spacing() {
        let (ctx, _, mut e) = sample();
        e.add_area(false);
        e.areas[1].rect = e.areas[1].rect.translate(vec2(0.2, -0.1));
        let before: Vec<_> = e.areas.iter().map(|a| a.rect).collect();
        e.begin_history();
        CropSelection::translate_layer(&mut e.areas, &before, vec2(2., -1.));
        assert!((e.areas[1].rect.max.x - 1.).abs() < 0.0001);
        assert!(e.areas[1].rect.min.y.abs() < 0.0001);
        assert!(
            ((e.areas[0].rect.min - e.areas[1].rect.min) - (before[0].min - before[1].min))
                .length()
                < 0.0001
        );
        e.record_history(&ctx);
        e.step_area(&ctx, false);
        assert_eq!(e.areas[0].rect, before[0]);
        assert_eq!(e.areas[1].rect, before[1]);
        e.areas[0].locked = true;
        assert!(!e.can_move_layer(1));
        e.layer_command(1, UnlockPositions);
        assert!(e.can_move_layer(1));
    }

    #[test]
    fn blend_modes_respect_the_layer_footprint_even_for_identical_colours() {
        let (ctx, _, mut e) = sample();
        let base = RgbaImage::from_pixel(48, 48, Rgba([64, 128, 192, 255]));
        solid(&ctx, &mut e, [64, 128, 192, 255]);
        for mode in BlendMode::ALL {
            e.layer_command(0, Blend(mode));
            let result = e.apply_areas(base.clone());
            assert_eq!(result[(0, 0)], base[(0, 0)]);
            let expected = match mode {
                BlendMode::Normal => [64, 128, 192, 255],
                BlendMode::Multiply => [16, 64, 145, 255],
                BlendMode::Screen => [112, 192, 239, 255],
                BlendMode::Overlay => [32, 128, 224, 255],
                BlendMode::Difference => [0, 0, 0, 255],
                BlendMode::SoftLight => [40, 128, 207, 255],
            };
            for (value, target) in result[(24, 24)].0.into_iter().zip(expected) {
                assert!(value.abs_diff(target) <= 1, "{mode:?} {value} {target}");
            }
        }
        e.layer_command(0, Blend(BlendMode::Difference));
        e.layer_command(0, Opacity(50));
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [32, 64, 96, 255]);
        solid(&ctx, &mut e, [64, 128, 192, 128]);
        let result = e.apply_areas(base.clone());
        assert_eq!(result[(24, 24)].0, [48, 96, 144, 255]);
        let mut doc = vec![];
        editable::write(&mut doc, &base, &e).unwrap();
        assert_eq!(&doc[..8], b"SEYAREA3");
        let (reopened, editor) = editable::read(doc.as_slice(), &ctx).unwrap();
        assert_eq!(editor.apply_areas(reopened), result);
    }

    #[test]
    fn non_normal_blends_keep_cutout_colours_and_respect_translucent_inserts() {
        let (ctx, _, mut e) = sample();
        let base = RgbaImage::from_pixel(48, 48, Rgba([120, 120, 120, 128]));
        solid(&ctx, &mut e, [120, 120, 120, 128]);
        e.layer_command(0, Blend(BlendMode::Difference));
        // Each side contributes 1/4, and their 1/4 overlap contributes black.
        assert_eq!(e.apply_areas(base.clone())[(24, 24)].0, [80, 80, 80, 192]);
        let mut cutout = RgbaImage::from_pixel(48, 48, Rgba([120, 120, 120, 64]));
        mix(
            &base,
            &mut cutout,
            100,
            BlendMode::Multiply,
            Some(&image::GrayImage::new(48, 48)),
        );
        assert_eq!(cutout[(24, 24)].0, [120, 120, 120, 64]);
    }

    #[test]
    fn copy_stack_across_layers_preserves_the_destination_and_is_one_undo_step() {
        use super::super::area_inventory::Target;
        let (ctx, base, mut e) = sample();
        let src = &mut e.areas[0].effect;
        src.quick_tool(&ctx, Mode::Invert);
        src.add_step(&ctx, Mode::Mono);
        src.add_step(&ctx, Mode::Invert);
        src.flip_step(1);
        e.layer_command(0, New);
        e.areas[1].effect.shape = Shape::Ellipse;
        e.areas[1].effect.quick_tool(&ctx, Mode::Sharpen);
        let dest = e.areas[1].clone();
        e.revisit_inventory(&ctx, Target::CopyStack(0));
        e.revisit_inventory(&ctx, Target::PasteStack(1));
        let copied = &e.areas[1];
        assert_eq!(copied.rect, dest.rect);
        assert_eq!(copied.layer, dest.layer);
        assert!(copied.effect.shape == Shape::Ellipse);
        assert_eq!(copied.effect.inventory().count(), 4);
        assert!(copied.effect.step_hidden(2));
        assert_eq!(copied.effect.current_step(), 3);
        let expected = e.apply_areas(base.clone());
        e.step_area(&ctx, false);
        assert!(e.areas[1].effect.same_edit(&dest.effect));
        e.step_area(&ctx, true);
        assert_eq!(e.areas[1].effect.inventory().count(), 4);
        let mut doc = vec![];
        editable::write(&mut doc, &base, &e).unwrap();
        let (photo, reopened) = editable::read(doc.as_slice(), &ctx).unwrap();
        assert_eq!(reopened.apply_areas(photo), expected);
        assert_eq!(reopened.areas[1].effect.inventory().count(), 4);
        assert!(reopened.areas[1].effect.step_hidden(2));
    }

    #[test]
    fn layers_round_trip_legacy_project_and_recovery_without_flattening() {
        let (ctx, base, mut e) = sample();
        e.areas[0].effect.quick_tool(&ctx, Mode::Blur);
        let mut legacy = vec![];
        editable::write(&mut legacy, &base, &e).unwrap();
        assert_eq!(&legacy[..8], b"SEYAREA1");
        let (_, mut e) = editable::read(legacy.as_slice(), &ctx).unwrap();
        assert!(!e.custom_layers());
        e.change_scope(&ctx, true);
        e.layer_command(1, Visibility);
        e.layer_command(1, New);
        solid(&ctx, &mut e, [178, 190, 21, 255]);
        e.layer_command(2, Rename("Test 💡".into()));
        e.layer_command(2, Opacity(29));
        e.add_area(true);
        e.layer_command(2, Lock);
        let expected = e.apply_areas(base.clone());
        let mut draft = vec![];
        editable::write_draft(&mut draft, None, &e).unwrap();
        let (_, restored) =
            editable::read_draft(draft.as_slice(), &ctx, Some(&base), true).unwrap();
        assert!(!restored.areas[2].locked && restored.areas[2].layer.locked);
        assert_eq!(restored.apply_areas(base.clone()), expected);
        let dir = tempfile::tempdir().unwrap();
        let file = editable::save_project(dir.path().join("test.seyir"), &base, &e, false).unwrap();
        assert!(editable::is_edit_project(&file));
        let (photo, restored) = editable::open_project(&file, &ctx).unwrap();
        assert_eq!(restored.layer_starts().collect::<Vec<_>>(), vec![1, 2]);
        assert!(restored.areas[0].full && !restored.areas[1].layer.visible);
        assert_eq!(restored.areas[2].layer.name, "Test 💡");
        assert!(restored.areas.iter().all(|a| a.locked));
        assert!(Arc::ptr_eq(
            &restored.areas[2].layer,
            &restored.areas[3].layer
        ));
        assert_eq!(restored.areas[2].layer.opacity, 29);
        assert_eq!(restored.editable_copy().apply_areas(photo), expected);
    }
}
