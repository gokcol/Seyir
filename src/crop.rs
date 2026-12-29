//! Interactive selection of a crop in the current image orientation.
#[cfg(test)]
#[path = "adjust_workspace_tests.rs"]
mod adjust_workspace_tests;
#[path = "area_color.rs"]
mod area_color;
#[path = "area_draw.rs"]
mod area_draw;
#[path = "area_editor.rs"]
mod area_editor;
#[path = "area_footer.rs"]
mod area_footer;
#[cfg(test)]
#[path = "area_footer_tests.rs"]
mod area_footer_tests;
#[path = "area_history.rs"]
mod area_history;
#[path = "area_inspect.rs"]
mod area_inspect;
#[path = "area_inventory.rs"]
mod area_inventory;
#[path = "area_layers.rs"]
mod layers;
use layers::{Layer, LayerCommand};
#[path = "area_menu.rs"]
mod area_menu;
#[path = "area_modify.rs"]
mod area_modify;
#[path = "area_precision.rs"]
mod area_precision;
#[path = "area_rotation.rs"]
mod area_rotation;
#[path = "area_selection.rs"]
mod area_selection;
#[path = "area_stamp_ui.rs"]
mod area_stamp_ui;
#[path = "area_toolbar.rs"]
mod area_toolbar;
#[path = "area_transfer.rs"]
mod area_transfer;
#[path = "area_zoom.rs"]
mod area_zoom;
#[path = "crop_shape.rs"]
mod crop_shape;
#[path = "multi_crop.rs"]
mod multi;
pub(crate) use multi::{CropMask, CropSet};
#[path = "editable_version.rs"]
pub(crate) mod editable;
use crate::viewer::region_effect::Shape as CropShape;
use crate::{
    canvas, theme,
    viewer::panel_ui::{ActionButton, Glyph, dialog_button, dialog_title},
};
use crate::{i18n::tr, viewer::region_effect::RegionEffect};
pub(crate) use area_inventory::Target as InventoryAction;
use area_rotation::{rotate_point, turned};
pub(crate) use area_selection::SelectionMode;
use area_selection::{SelectionDraft, Tool};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CropAction {
    Apply {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Cancel,
    Paste,
    InsertFile,
    CopySelection,
    LiftSelection,
    AddAdjustment,
    CropPaste,
    CropPhoto,
    Select(SelectionMode),
    Polygon,
    Trace,
    Draw,
    UndoStroke,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CropDraft {
    selection: Option<Rect>,
    #[serde(default)]
    shape: Arc<CropShape>,
    #[serde(default)]
    multi: multi::Crops,
    preset: Preset,
    straighten: f32,
    trim: bool,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Preset {
    Free,
    Original,
    Square,
    FourThree,
    SixteenNine,
    FourFive,
    NineSixteen,
}

impl Preset {
    fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Original => "Original",
            Self::Square => "Square",
            Self::FourThree => "4:3",
            Self::SixteenNine => "16:9",
            Self::FourFive => "4:5",
            Self::NineSixteen => "9:16",
        }
    }
}

#[derive(Clone)]
struct Area {
    layer: std::sync::Arc<Layer>,
    // The optional full-image base is always first. Its geometry is fixed.
    full: bool,
    look: Option<crate::viewer::light_color::Look>,
    name: String,
    locked: bool,
    visible: bool,
    rect: Rect,
    effect: RegionEffect,
}

impl Area {
    fn lock_label(&self) -> &'static str {
        if self.locked {
            "Unlock Area"
        } else {
            "Lock Area"
        }
    }

    fn same_visible(a: &[Area], b: &[Area]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(a, b)| {
                a.visible == b.visible
                    && a.layer.id == b.layer.id
                    && a.layer.visible == b.layer.visible
                    && a.layer.opacity == b.layer.opacity
                    && a.layer.blend == b.layer.blend
                    && (!a.shown() || (a.rect == b.rect && a.effect.same_edit(&b.effect)))
            })
    }

    fn has_selection(&self) -> bool {
        !self.full && !self.effect.unrestricted_healing() && !self.effect.shape.empty()
    }

    fn fitted(&self, [w, h]: [u32; 2]) -> Rect {
        if self.effect.unrestricted_healing() {
            return Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        }
        if let Some(ratio) = self.effect.paste_ratio() {
            let size = fit_aspect(self.rect.size(), ratio * h as f32 / w as f32);
            Rect::from_center_size(self.rect.center(), size)
        } else {
            self.rect
        }
    }

    fn bounds(&self, size: [u32; 2]) -> Option<CropAction> {
        if !self.shown() || !self.effect.active() {
            return None;
        }
        pixel_bounds(self.fitted(size), size)
    }
}

struct Trim {
    pasted: bool,
    editor: Box<CropSelection>,
}

pub(crate) struct CropSelection {
    selection: Option<Rect>,
    pub(crate) crop_shape: Arc<CropShape>,
    multi: multi::Crops,
    path: Vec<Pos2>,
    cutout: Option<crop_shape::Preview>,
    drag: Option<Drag>,
    preset: Preset,
    initial_angle: f32,
    straighten: f32,
    grid: bool,
    trim: bool,
    horizon: bool,
    areas: Vec<Area>,
    color: area_color::Workspace,
    modify: area_modify::Modify,
    effects: Option<crate::viewer::region_effect::Effects>,
    edges: bool,
    edge_cache: Option<area_selection::EdgeRegion>,
    history: area_history::History,
    pub(crate) inventory_open: Option<bool>,
    inventory_menu: area_inventory::Menu,
    layer_move: Option<layers::Movement>,
    active: usize,
    drawing: Option<SelectionDraft>,
    heal_drag: bool,
    stamp_drag: bool,
    stamp_release: Option<Pos2>,
    stamp_preview: Option<area_stamp_ui::Preview>,
    notice: Option<area_transfer::Notice>,
    brush_radius: u8,
    wand_tolerance: u8,
    toolbar: area_toolbar::Toolbar,
    menu: area_menu::SelectionMenu,
    view: area_zoom::View,
    last_polygon_click: Option<(Pos2, f64)>,
    ink: Option<area_draw::Ink>,
    vertex: Option<usize>,
    reveal: Option<usize>,
    trim_editor: Option<Trim>,
    photo_crop: Option<Rect>,
    compare: bool,
    clean: bool,
    sample: Option<Pos2>,
}

// All interaction is normalized to the final, oriented pixel canvas.
struct CropFrame {
    size: [u32; 2],
    limit: Rect,
    ratio: Option<f32>,
}

fn fit_aspect(space: Vec2, ratio: f32) -> Vec2 {
    let width = space.x.min(space.y * ratio);
    vec2(width, width / ratio)
}

impl CropFrame {
    fn fitted(&self, rect: Rect) -> Rect {
        let size = rect.size().min(self.limit.size());
        let size = self.ratio.map_or(size, |ratio| fit_aspect(size, ratio));
        let min = rect
            .min
            .clamp(self.limit.min, (self.limit.max - size).max(self.limit.min));
        Rect::from_min_size(min, size)
    }

    fn draw(&self, anchor: Pos2, pointer: Pos2) -> Rect {
        let pointer = pointer.clamp(self.limit.min, self.limit.max);
        let delta = pointer - anchor;
        if let Some(ratio) = self.ratio {
            let size = fit_aspect(delta.abs(), ratio);
            Rect::from_two_pos(
                anchor,
                anchor + vec2(size.x.copysign(delta.x), size.y.copysign(delta.y)),
            )
        } else {
            Rect::from_two_pos(anchor, pointer)
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Rotate { offset: f32 },
    Resize { anchor: Pos2, angle: f32 },
    Draw { anchor: Pos2 },
    Move { origin: Pos2, rect: Rect },
}

impl CropSelection {
    pub(crate) fn new(initial_angle: f32) -> Self {
        Self {
            initial_angle,
            selection: None,
            crop_shape: Default::default(),
            multi: Default::default(),
            path: Vec::new(),
            cutout: None,
            drag: None,
            preset: Preset::Free,
            straighten: 0.,
            grid: true,
            trim: false,
            horizon: false,
            areas: Vec::new(),
            color: Default::default(),
            modify: Default::default(),
            effects: None,
            edges: false,
            edge_cache: None,
            history: Default::default(),
            // Auto until the user opens or hides the panel. No panel for an empty list.
            inventory_open: None,
            inventory_menu: Default::default(),
            layer_move: None,
            active: 0,
            drawing: None,
            heal_drag: false,
            stamp_drag: false,
            stamp_release: None,
            stamp_preview: None,
            notice: None,
            brush_radius: 24,
            wand_tolerance: 15,
            toolbar: Default::default(),
            menu: Default::default(),
            view: Default::default(),
            last_polygon_click: None,
            ink: None,
            vertex: None,
            reveal: None,
            trim_editor: None,
            photo_crop: None,
            compare: false,
            clean: false,
            sample: None,
        }
    }

    pub(crate) fn draft(&self) -> CropDraft {
        CropDraft {
            selection: self.selection,
            shape: self.crop_shape.clone(),
            multi: self.multi.clone(),
            preset: self.preset,
            straighten: self.straighten,
            trim: self.trim,
        }
    }

    pub(crate) fn restore_draft(&mut self, crop: CropDraft) -> bool {
        let bounds = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)).expand(0.0001);
        if crop.straighten.abs() > 90.
            || !crop.multi.valid(bounds)
            || !crop_shape::valid(&crop.shape, crop.selection, crop.preset)
            || crop
                .selection
                .is_some_and(|r| !r.is_positive() || !bounds.contains_rect(r))
        {
            return false;
        }
        self.selection = crop.selection;
        self.crop_shape = crop.shape;
        self.multi = crop.multi;
        self.path.clear();
        self.cutout = None;
        self.preset = crop.preset;
        self.trim = crop.trim;
        self.straighten = crop.straighten;
        true
    }

    pub(crate) fn editable_copy(&self) -> Self {
        // Only capture the composition, never an unfinished pointer gesture or modal.
        Self {
            areas: self.areas.clone(),
            active: self.active,
            reveal: Some(self.active),
            photo_crop: self.photo_crop,
            ..Self::new(self.angle())
        }
    }

    pub(crate) fn history_bytes(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.areas
            .iter()
            .map(|a| a.effect.history_bytes(&mut seen))
            .sum()
    }

    pub(crate) fn set_effect(&mut self, effect: RegionEffect) {
        self.view = Default::default();
        self.history = Default::default();
        self.modify = Default::default();
        self.effects = None;
        self.toolbar.for_effect(&effect);
        self.layer_move = None;
        self.areas = vec![Area {
            layer: Default::default(),
            full: false,
            look: None,
            name: String::new(),
            locked: false,
            visible: true,
            rect: Self::default_area(),
            effect,
        }];
        self.active = 0;
    }

    pub(crate) fn is_area_editor(&self) -> bool {
        !self.areas.is_empty()
    }

    pub(crate) fn accepts_paste(&self) -> bool {
        self.is_area_editor()
            && self.trim_editor.is_none()
            && self.drawing.is_none()
            && self.ink.is_none()
            && !self.areas[self.active].effect.picking()
    }

    fn activate(&mut self, index: usize) {
        self.inventory_menu.clear_targets();
        self.layer_move = None;
        self.heal_drag = false;
        self.modify = Default::default();
        self.sample = None;
        self.color.picker = None;
        self.areas[self.active].effect.stop_picking();
        self.active = index;
        if !self.areas[index].full {
            self.color.last_local = Some(index);
        }
        self.toolbar.for_effect(&self.areas[index].effect);
        self.drag = None;
        self.vertex = None;
        self.reveal = Some(index);
    }

    fn toggle_lock(&mut self, index: usize) {
        self.modify = Default::default();
        self.drag = None;
        self.vertex = None;
        if !self.areas[index].full && !self.areas[index].layer.locked {
            self.areas[index].locked = !self.areas[index].locked;
        }
    }

    fn add_area(&mut self, duplicate: bool) {
        let mut next = self.areas[self.active].clone();
        next.full = false;
        if !duplicate {
            next.look = None;
            next.name.clear();
            next.effect = next.effect.fresh();
            next.rect = Self::default_area();
        }
        next.visible = true;
        next.locked = false;
        next.effect.stop_picking();
        let mut rect = next.rect;
        for _ in 0..self.areas.len() {
            if !self.areas.iter().any(|a| a.rect == rect) {
                break;
            }
            let mut min = rect.min + Vec2::splat(0.06);
            for axis in 0..2 {
                if min[axis] + rect.size()[axis] > 1. {
                    min[axis] = 0.;
                }
            }
            rect = Rect::from_min_size(min, rect.size());
        }
        next.rect = rect;
        self.insert_in_layer(next);
    }

    fn reset_area(&mut self, ctx: &egui::Context) {
        self.drag = None;
        let area = &mut self.areas[self.active];
        area.look = None;
        if area.full {
            // Reset a full-frame fill, blur, etc. to an untouched photograph.
            // Those tools have nonzero defaults and the base cannot be removed.
            let color = area.effect.mode() == crate::viewer::region_effect::Mode::Color;
            area.effect = area.effect.fresh();
            if color {
                area.effect.select_color(ctx);
            }
            self.toolbar.open_adjust(color);
            return;
        }
        area.rect = Self::default_area();
        area.effect.shape = Default::default();
        area.effect.reset(ctx);
    }

    fn remove_area(&mut self) {
        if self.full_image() || self.areas[self.active].layer.locked {
            return;
        }
        if self.areas.len() == 1 {
            self.areas[0] = Area {
                layer: Default::default(),
                full: false,
                look: None,
                name: String::new(),
                locked: false,
                visible: true,
                rect: Self::default_area(),
                effect: self.areas[0].effect.fresh(),
            };
        } else {
            self.areas.remove(self.active);
            self.active = self.active.min(self.areas.len() - 1);
        }
        self.activate(self.active);
    }

    pub(crate) fn pick_color(&mut self, ctx: &egui::Context, source: &image::RgbaImage) {
        let Some(pos) = self.sample.take() else {
            return;
        };
        let (source, angle) = if let Some(picker) = &self.color.picker {
            let Some(pixels) = picker.sampled_image() else {
                // The worker will request a repaint when this click can be sampled.
                self.sample = Some(pos);
                return;
            };
            (pixels, 0.)
        } else {
            (source, self.angle())
        };
        let (width, height) = canvas::oriented_size(source.dimensions(), angle);
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let coord = |t: f32, n: u32| {
            (f64::from(t) * f64::from(n)).floor().min(f64::from(n - 1)) + 0.5 - f64::from(n) / 2.
        };
        let x = coord(pos.x, width);
        let y = coord(pos.y, height);
        let pixel = canvas::sample(
            source,
            x * cos + y * sin + f64::from(source.width()) / 2. - 0.5,
            -x * sin + y * cos + f64::from(source.height()) / 2. - 0.5,
        );
        if pixel[3] != 0 {
            self.areas[self.active]
                .effect
                .pick(ctx, [pixel[0], pixel[1], pixel[2]]);
            self.record_history(ctx);
            ctx.request_repaint();
        }
    }

    // A tool preview can be showing a temporary composition on the last
    // frame. Prepare the committed areas in order before Apply and on restore.
    pub(crate) fn prepare_composition(&mut self, ctx: &egui::Context, base: &image::RgbaImage) {
        let (w, h) = canvas::oriented_size(base.dimensions(), self.angle());
        if !self.composite() {
            self.prepare_areas(ctx, [w, h]);
        }
    }

    fn prepare_areas(&mut self, ctx: &egui::Context, size: [u32; 2]) {
        for idx in 0..self.areas.len() {
            let (prior, remaining) = self.areas.split_at_mut(idx);
            let area = &mut remaining[0];
            if !area.shown() {
                continue;
            }
            let target = area.fitted(size);
            let world = area.world_bounds(size);
            area.effect.prepare(
                ctx,
                prior
                    .iter()
                    .filter(|a| {
                        a.shown() && a.effect.active() && a.world_bounds(size).intersects(world)
                    })
                    .map(|a| (a.fitted(size), &a.effect)),
            );
            area.effect.prepare_shape(ctx, target);
        }
    }

    fn composite(&self) -> bool {
        self.areas.iter().any(|a| {
            a.shown() && (a.layer.needs_mix() || a.effect.composite()) && a.effect.active()
        })
    }

    fn render_areas(&self, mut image: image::RgbaImage, composite: bool) -> image::RgbaImage {
        Self::render_into(&self.areas, &mut image, composite);
        image
    }

    pub(crate) fn apply_areas(&self, image: image::RgbaImage) -> image::RgbaImage {
        let image = self.render_areas(image, self.composite());
        let size = [image.width(), image.height()];
        if let Some(CropAction::Apply {
            x,
            y,
            width,
            height,
        }) = self.photo_crop.and_then(|r| pixel_bounds(r, size))
        {
            return image::imageops::crop_imm(&image, x, y, width, height).to_image();
        }
        image
    }

    fn default_area() -> Rect {
        Rect::from_center_size(pos2(0.5, 0.5), vec2(0.4, 0.4))
    }

    fn keep_adjustments(&mut self, effect: RegionEffect, rect: Rect) {
        // The original keeps its lock. The new insert behaves like a duplicate
        // so it can be moved independently above the protected selection.
        let area = &mut self.areas[self.active];
        let mut insert = std::mem::replace(
            area,
            Area {
                layer: area.layer.clone(),
                full: area.full,
                look: area.look,
                effect,
                rect,
                name: area.name.clone(),
                locked: area.locked,
                visible: area.visible,
            },
        );
        insert.full = false;
        insert.look = None;
        insert.locked = false;
        self.insert_in_layer(insert);
    }

    pub(crate) fn paste(&mut self, ctx: &egui::Context, result: Result<image::RgbaImage, String>) {
        if !self.accepts_paste() {
            return;
        }
        self.begin_history();
        if result.is_ok()
            && (self.full_image()
                || self.areas[self.active].layer.locked
                || !self.areas[self.active].layer.visible)
        {
            self.add_area(false);
        }
        if result.is_ok()
            && let Some(original) = self.areas[self.active].effect.separate_stack()
        {
            self.keep_adjustments(original, self.areas[self.active].rect);
        }
        if self.areas[self.active].effect.paste(ctx, result) {
            self.areas[self.active].visible = true;
            self.drag = None;
            self.record_history(ctx);
        }
        self.toolbar.after_paste(&self.areas[self.active].effect);
    }

    pub(crate) fn initial_angle(&self) -> f32 {
        self.initial_angle
    }

    pub(crate) fn angle(&self) -> f32 {
        self.initial_angle + self.straighten
    }

    fn frame(&self, size: [u32; 2]) -> CropFrame {
        self.frame_for(size, self.preset)
    }

    fn frame_for(&self, [w, h]: [u32; 2], preset: Preset) -> CropFrame {
        let angle = self.angle();
        let (width, height) = canvas::oriented_size((w, h), angle);
        let (fw, fh) = (width as f32, height as f32);
        let ratio = match preset {
            Preset::Free => self
                .areas
                .get(self.active)
                .and_then(|a| a.effect.paste_ratio()),
            Preset::Original => {
                let (w, h) =
                    canvas::oriented_size((w, h), (self.initial_angle / 90.).round() * 90.);
                Some(w as f32 / h as f32)
            }
            Preset::Square => Some(1.),
            Preset::FourThree => Some(4. / 3.),
            Preset::SixteenNine => Some(16. / 9.),
            Preset::FourFive => Some(4. / 5.),
            Preset::NineSixteen => Some(9. / 16.),
        };
        let mut limit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        if self.trim && angle.rem_euclid(90.) != 0. {
            // Inverse-rotating all four corners must keep them inside the
            // source pixel centers, including the bilinear sampling footprint.
            let (sin, cos) = f64::from(angle).to_radians().sin_cos();
            let r = f64::from(ratio.unwrap_or(fw / fh));
            let crop_w = (f64::from(w - 1) / (cos.abs() + sin.abs() / r))
                .min(f64::from(h - 1) / (sin.abs() + cos.abs() / r));
            let inset = |span: u32, length: f64| {
                ((f64::from(span) - length) / 2.).ceil() as f32 / span as f32
            };
            let x = inset(width, crop_w);
            let y = inset(height, crop_w / r);
            limit = Rect::from_min_max(pos2(x, y), pos2(1. - x, 1. - y));
        }
        CropFrame {
            size: [width, height],
            limit,
            ratio: ratio.map(|r| r * fh / fw),
        }
    }

    fn current_selection(&self, frame: &CropFrame) -> Option<Rect> {
        if !frame.limit.is_positive() {
            return None;
        }
        if let Some(area) = self.areas.get(self.active) {
            return Some(area.fitted(frame.size));
        }
        if self.is_path_crop() && self.selection.is_none() {
            return None;
        }
        let rect = self.selection.map(|rect| frame.fitted(rect)).or_else(|| {
            (self.preset != Preset::Free
                || (!self.multiple() && (self.straighten != 0. || self.trim)))
                .then(|| {
                    let size = frame
                        .ratio
                        .map_or(frame.limit.size(), |r| fit_aspect(frame.limit.size(), r));
                    Rect::from_center_size(frame.limit.center(), size)
                })
        })?;
        Self::snap_crop(frame, rect, self.preset)
    }

    fn snap_crop(frame: &CropFrame, rect: Rect, preset: Preset) -> Option<Rect> {
        let (rw, rh) = match preset {
            Preset::Square => (1, 1),
            Preset::FourThree => (4, 3),
            Preset::SixteenNine => (16, 9),
            Preset::FourFive => (4, 5),
            Preset::NineSixteen => (9, 16),
            _ => return Some(rect),
        };
        // Snap the overlay and output to the same whole-pixel proportions.
        let CropAction::Apply {
            x,
            y,
            width,
            height,
        } = pixel_bounds(rect, frame.size)?
        else {
            return None;
        };
        let units = (width / rw).min(height / rh);
        if units == 0 {
            return None;
        }
        let left = x + (width - units * rw) / 2;
        let top = y + (height - units * rh) / 2;
        let [w, h] = frame.size.map(|span| span as f32);
        Some(Rect::from_min_max(
            pos2(left as f32 / w, top as f32 / h),
            pos2(
                (left + units * rw) as f32 / w,
                (top + units * rh) as f32 / h,
            ),
        ))
    }

    // Both the bottom action strip and the tool panel commit the entire
    // workspace, using the same oriented dimensions and draft safeguards.
    fn pending_areas(&self, size: [u32; 2]) -> (bool, Option<CropAction>) {
        if self.ink.as_ref().is_some_and(area_draw::Ink::pending) || self.drawing.is_some() {
            return (true, None);
        }
        if let Some(changed) = self.changed_since_apply() {
            // Resetting a restored group must still replace its previous output.
            let [width, height] = size;
            return (
                changed,
                changed.then_some(CropAction::Apply {
                    x: 0,
                    y: 0,
                    width,
                    height,
                }),
            );
        }
        let apply = self
            .areas
            .iter()
            .find_map(|a| a.bounds(size))
            .or_else(|| self.photo_crop.and_then(|r| pixel_bounds(r, size)))
            .or_else(|| {
                self.custom_layers().then_some(CropAction::Apply {
                    x: 0,
                    y: 0,
                    width: size[0],
                    height: size[1],
                })
            });
        (apply.is_some(), apply)
    }

    pub(crate) fn pending_crop(&self, size: [u32; 2]) -> (bool, Option<CropAction>) {
        let frame = self.frame(size);
        if self.is_area_editor() {
            return self.pending_areas(frame.size);
        }
        if !self.path.is_empty() {
            return (true, None);
        }
        if self.multiple() {
            return (true, self.crop_set(size).map(|set| set.bounds));
        }
        let bounds = self
            .current_selection(&frame)
            .and_then(|r| pixel_bounds(r, frame.size));
        let changed = self.straighten != 0.
            || (bounds.is_some() && *self.crop_shape != CropShape::Rectangle)
            || bounds.is_some_and(|action| {
                action
                    != CropAction::Apply {
                        x: 0,
                        y: 0,
                        width: frame.size[0],
                        height: frame.size[1],
                    }
            });
        (changed, bounds)
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
    ) -> Option<CropAction> {
        if size.contains(&0) {
            return Some(CropAction::Cancel);
        }
        if self.is_area_editor() {
            return self.region_editor(ctx, texture, size, false);
        }
        let available = ctx.content_rect().size();
        let width = (available.x - 68.).clamp(260., 840.);
        let modal = egui::Modal::new(egui::Id::new("crop-image"))
            .frame(theme::floating(ctx).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.set_width(width);
                let top = ui.cursor().top();
                dialog_title(ui, Glyph::Crop, "Crop Image", Some(tr(self.shape_hint())));
                ui.add_space(9.);
                self.crop_tools(ui);
                if self.multiple() {
                    self.multi_controls(ui, size);
                }
                ui.horizontal_wrapped(|ui| {
                    if !self.is_path_crop() {
                        let before = self.preset;
                        let label = ui.label(tr("Aspect ratio"));
                        egui::ComboBox::from_id_salt("crop-aspect")
                            .width(82.)
                            .selected_text(tr(self.preset.label()))
                            .show_ui(ui, |ui| {
                                for preset in [
                                    Preset::Free,
                                    Preset::Original,
                                    Preset::Square,
                                    Preset::FourThree,
                                    Preset::SixteenNine,
                                    Preset::FourFive,
                                    Preset::NineSixteen,
                                ] {
                                    ui.selectable_value(
                                        &mut self.preset,
                                        preset,
                                        tr(preset.label()),
                                    );
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        if self.preset != before {
                            self.selection = None;
                            self.drag = None;
                        }
                    }
                    ui.checkbox(&mut self.grid, tr("Grid"));
                    ui.add_enabled(
                        self.path.is_empty(),
                        egui::Checkbox::new(&mut self.trim, tr("Trim empty corners")),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label(tr("Straighten"));
                    let width = (ui.available_size_before_wrap().x - 67.).clamp(64., 240.);
                    let slider = theme::adjustment_slider(
                        ui,
                        egui::Slider::new(&mut self.straighten, -45.0..=45.0)
                            .step_by(0.1)
                            .suffix("°"),
                        width,
                    )
                    .labelled_by(label.id);
                    if theme::repeat_click(ui, &slider) {
                        self.straighten = 0.;
                    }
                    if ui
                        .add_enabled(
                            self.path.is_empty(),
                            egui::Button::selectable(self.horizon, tr("Draw horizon")),
                        )
                        .clicked()
                    {
                        self.horizon = !self.horizon;
                    }
                });
                let frame = self.frame(size);
                // Keep the preview and touch targets steady when the hint changes.
                let hint_height = ui.text_style_height(&egui::TextStyle::Small);
                let footer =
                    ActionButton::height(ctx) + 56. + hint_height + ui.spacing().item_spacing.y;
                let preview = vec2(
                    width,
                    (available.y - (ui.cursor().top() - top) - footer).clamp(66., 550.),
                );
                self.preview(ui, texture, size, preview, &frame);
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    ui.set_min_height(hint_height);
                    if self.has_shaped_crop() {
                        let formats = if self.separate_crops() {
                            "PNG"
                        } else {
                            "PNG / WebP"
                        };
                        let hint = format!("{} · {formats}", tr("Transparency"));
                        ui.label(egui::RichText::new(hint).small().weak());
                    }
                });

                let (changed, bounds) = self.pending_crop(size);
                let mut action = None;
                ui.horizontal(|ui| {
                    self.add_crop_button(ui, size);
                    if let Some(CropAction::Apply { width, height, .. }) = bounds
                        && ui.available_width() > 580.
                        && !self.separate_crops()
                    {
                        ui.label(format!("{width} × {height} px"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let compact = ui.available_width() < 390.;
                        let (icon, label) = if self.separate_crops() {
                            (Glyph::Save, "Save Crops…")
                        } else {
                            (Glyph::Check, "Apply Crop")
                        };
                        if ui
                            .add_enabled_ui(changed && bounds.is_some(), |ui| {
                                ui.add(
                                    ActionButton::new(icon, label)
                                        .active(true)
                                        .compact(ui.available_width() < 220.),
                                )
                            })
                            .inner
                            .clicked()
                        {
                            action = bounds;
                        }
                        if ui
                            .add(ActionButton::new(Glyph::Close, "Cancel").compact(compact))
                            .clicked()
                        {
                            action = Some(CropAction::Cancel);
                        }
                        if ui
                            .add_enabled_ui(
                                self.selection.is_some()
                                    || *self.crop_shape != CropShape::Rectangle
                                    || self.trim
                                    || self.straighten != 0.
                                    || self.preset != Preset::Free
                                    || !self.grid,
                                |ui| {
                                    ui.add(
                                        ActionButton::new(Glyph::Refresh, "Reset").compact(compact),
                                    )
                                },
                            )
                            .inner
                            .clicked()
                        {
                            self.reset_crop();
                        }
                    });
                });
                action
            });
        modal
            .inner
            .or_else(|| modal.should_close().then_some(CropAction::Cancel))
    }

    fn reorder(&mut self, from: usize, to: usize) {
        if !self.can_reorder(from, to) {
            return;
        }
        self.activate(from);
        self.areas.swap(from, to);
        self.active = to;
        self.reveal = Some(to);
    }

    fn area_list(&mut self, ui: &mut egui::Ui, button: ActionButton<'_>) {
        let button = ui.add(button);
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width((ui.ctx().content_rect().width() - 36.).min(360.));
                ui.spacing_mut().item_spacing.x = 4.;
                ui.horizontal(|ui| {
                    let previous = ActionButton::new(Glyph::Previous, "Previous Area")
                        .compact(true)
                        .quiet();
                    let next = ActionButton::new(Glyph::Next, "Next Area")
                        .compact(true)
                        .quiet();
                    let duplicate = ActionButton::new(Glyph::Copy, "Duplicate Area");
                    let remove = ActionButton::new(Glyph::Trash, "Remove");
                    let available = ui.available_width()
                        - 2. * previous.width(ui)
                        - 3. * ui.spacing().item_spacing.x;
                    let count = self.areas.len();
                    if ui.add_enabled(count > 1, previous).clicked() {
                        self.activate((self.active + count - 1) % count);
                    }
                    if ui.add_enabled(count > 1, next).clicked() {
                        self.activate((self.active + 1) % count);
                    }
                    let remove = remove.compact(duplicate.width(ui) + remove.width(ui) > available);
                    let duplicate =
                        duplicate.compact(duplicate.width(ui) + remove.width(ui) > available);
                    if ui.add(duplicate).clicked() {
                        self.add_area(true);
                    }
                    if ui
                        .add_enabled(
                            !self.full_image() && !self.areas[self.active].layer.locked,
                            remove,
                        )
                        .clicked()
                    {
                        self.remove_area();
                    }
                });
                ui.separator();
                ui.add_enabled(
                    !self.full_image(),
                    egui::TextEdit::singleline(&mut self.areas[self.active].name)
                        .hint_text(tr("Area name"))
                        .char_limit(48)
                        .desired_width(f32::INFINITY),
                );
                let n = self.areas.len();
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() * 0.5).min(360.))
                    .show(ui, |ui| {
                        for idx in (0..n).rev() {
                            ui.push_id(idx, |ui| {
                                ui.horizontal(|ui| {
                                    let (icon, label) = self.areas[idx].effect.description();
                                    let visible = self.areas[idx].visible;
                                    if ui
                                        .add(
                                            ActionButton::new(
                                                Glyph::Eye,
                                                if visible { "Hide Area" } else { "Show Area" },
                                            )
                                            .toggle(visible)
                                            .compact(true),
                                        )
                                        .clicked()
                                    {
                                        self.areas[idx].visible = !visible;
                                    }
                                    let area = &self.areas[idx];
                                    if ui
                                        .add_enabled(
                                            !area.full && !area.layer.locked,
                                            ActionButton::new(
                                                Glyph::Lock(area.locked),
                                                area.lock_label(),
                                            )
                                            .compact(true)
                                            .toggle(area.locked),
                                        )
                                        .clicked()
                                    {
                                        self.toggle_lock(idx);
                                    }
                                    let label = self.area_label(idx, &label);
                                    let arrow =
                                        ActionButton::new(Glyph::Up, "Move up").compact(true);
                                    let width = ui.available_width()
                                        - 2. * (arrow.width(ui) + ui.spacing().item_spacing.x);
                                    if ui
                                        .allocate_ui(vec2(width, 30.), |ui| {
                                            ui.add(
                                                ActionButton::row(icon, &label)
                                                    .toggle(idx == self.active),
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        self.activate(idx);
                                        ui.close();
                                    }
                                    if ui
                                        .add_enabled(self.can_reorder(idx, idx + 1), arrow)
                                        .clicked()
                                    {
                                        self.reorder(idx, idx + 1);
                                    }
                                    if ui
                                        .add_enabled(
                                            idx > 0 && self.can_reorder(idx, idx - 1),
                                            ActionButton::new(Glyph::Down, "Move down")
                                                .compact(true),
                                        )
                                        .clicked()
                                    {
                                        self.reorder(idx, idx - 1);
                                    }
                                })
                            });
                        }
                    });
            });
    }

    pub(crate) fn region_editor(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
        applying: bool,
    ) -> Option<CropAction> {
        if applying {
            return self.area_ui(ctx, texture, size, true);
        }
        self.begin_history();
        self.show_notice(ctx);
        let action = self.area_ui(ctx, texture, size, false);
        self.record_history(ctx);
        action
    }

    fn area_ui(
        &mut self,
        ctx: &egui::Context,
        texture: egui::TextureId,
        size: [u32; 2],
        applying: bool,
    ) -> Option<CropAction> {
        let popup = egui::Popup::is_any_open(ctx);
        let was_drawing = self.drawing.is_some();
        let was_inking = self.ink.is_some();
        let freeze = |ui: &mut egui::Ui| {
            if applying {
                // Keep the current frame at full opacity while blocking input.
                let opacity = ui.opacity();
                ui.disable();
                ui.set_opacity(opacity);
            }
        };
        let mut action = self.area_footer(ctx, texture, size, freeze);
        if self.inventory_panel(ctx, applying) {
            action = Some(CropAction::CropPhoto);
        }
        let canvas = ctx.available_rect();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::canvas(ctx)))
            .show(ctx, |ui| {
                freeze(ui);
                if applying {
                    self.clean = true;
                    self.compare = false;
                    ctx.set_cursor_icon(CursorIcon::Wait);
                }
                let view = self.preview_size(ctx, ui.available_size());
                let tools = self.preview(ui, texture, size, view, &self.frame(size));
                action = action.or(tools);
            });
        if applying {
            return None;
        }
        if action == Some(CropAction::UndoStroke) {
            self.stroke_removed(ctx);
            action = None;
        } else if let Some(CropAction::Select(mode)) = action {
            self.arm_selection(mode);
            action = None;
        } else if matches!(action, Some(CropAction::Polygon | CropAction::Trace)) {
            self.start_selection(
                SelectionMode::New,
                if action == Some(CropAction::Trace) {
                    Tool::Trace
                } else {
                    Tool::Polygon
                },
            );
            action = None;
        } else if action == Some(CropAction::Draw) {
            self.ink = Some(area_draw::Ink::default());
            self.drag = None;
            self.vertex = None;
            action = None;
        }
        if matches!(action, Some(CropAction::CropPaste | CropAction::CropPhoto)) {
            self.start_trim(action == Some(CropAction::CropPaste));
        }
        if self.trim_editor.is_some() {
            self.trim_dialog(ctx, texture, size);
            return None;
        }
        // Keep the editor's close button on the canvas, clear of the
        // adjustment dock's own close button, even while resizing it.
        let close = !self.clean
            && !self.compare
            && egui::Area::new("area-close".into())
                .constrain_to(canvas)
                .anchor(egui::Align2::RIGHT_TOP, vec2(-10., 10.))
                .movable(false)
                .order(egui::Order::Middle)
                .show(ctx, |ui| {
                    theme::floating(ctx)
                        .inner_margin(2)
                        .show(ui, |ui| crate::viewer::panel_ui::close_button(ui).clicked())
                        .inner
                })
                .inner;
        // The corner button belongs to the editor. Escape first dismisses a
        // nested tool (drawing, picking, handles or the adjustments palette).
        if close || self.color.cancel {
            return Some(CropAction::Cancel);
        }
        let escape = !popup && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if was_inking && escape {
            self.ink = None;
            return None;
        }
        if was_drawing && escape {
            self.stop_selection(true);
            return None;
        }
        if escape {
            if self.layer_move.take().is_some() {
                return None;
            }
            if self.modify.enabled {
                self.modify = Default::default();
                return None;
            }
            let active = &mut self.areas[self.active].effect;
            if active.picking() {
                active.stop_picking();
            } else if !self.toolbar.close_panel() {
                action = Some(CropAction::Cancel);
            }
        }
        action
    }

    #[cfg(test)]
    pub(crate) fn open_trim_for_test(&mut self) {
        self.start_trim(false);
    }

    #[cfg(test)]
    pub(crate) fn is_trimming(&self) -> bool {
        self.trim_editor.is_some()
    }

    #[cfg(test)]
    pub(crate) fn show_trim_for_test(&mut self, ctx: &egui::Context) {
        self.trim_dialog(ctx, egui::TextureId::default(), [90, 60]);
    }

    fn start_trim(&mut self, pasted: bool) {
        let mut editor = Box::new(Self::new(if pasted { 0. } else { self.angle() }));
        editor.selection = if pasted {
            self.areas[self.active].effect.crop_source().map(|s| s.2)
        } else {
            self.photo_crop
        };
        self.trim_editor = Some(Trim { pasted, editor });
    }

    fn trim_dialog(&mut self, ctx: &egui::Context, texture: egui::TextureId, size: [u32; 2]) {
        let trim = self.trim_editor.as_mut().unwrap();
        let pasted = trim.pasted;
        let (texture, size, original) = if pasted {
            let Some((id, dims, rect)) = self.areas[self.active].effect.crop_source() else {
                self.trim_editor = None;
                return;
            };
            (id, dims, Some(rect))
        } else {
            (texture, size, self.photo_crop)
        };
        let editor = &mut trim.editor;
        let frame = editor.frame(size);
        let view =
            (ctx.content_rect().size() - vec2(72., 155.)).clamp(vec2(240., 100.), vec2(840., 560.));
        let modal = egui::Modal::new("trim-area".into())
            .frame(theme::floating(ctx).inner_margin(12))
            .show(ctx, |ui| {
                ui.set_width(view.x);
                dialog_title(
                    ui,
                    Glyph::Crop,
                    if pasted {
                        "Crop Pasted Image"
                    } else {
                        "Crop Image"
                    },
                    Some(tr("Drag to select an area.")),
                );
                editor.preview(ui, texture, size, view, &frame);
                ui.horizontal(|ui| {
                    if dialog_button(ui, Glyph::Refresh, "Reset", false).clicked() {
                        editor.selection = None;
                    }
                    if dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                        return Some(false);
                    }
                    let pixels =
                        |r: Option<Rect>| pixel_bounds(r.unwrap_or(frame.limit), frame.size);
                    let changed = pixels(editor.current_selection(&frame)) != pixels(original);
                    if ui
                        .add_enabled(
                            changed,
                            ActionButton::new(Glyph::Check, "Apply Crop").active(true),
                        )
                        .clicked()
                    {
                        return Some(true);
                    }
                    None
                })
                .inner
            });
        if modal.inner == Some(true) {
            let bounds = editor
                .current_selection(&frame)
                .and_then(|r| pixel_bounds(r, frame.size));
            let [w, h] = frame.size.map(|v| v as f32);
            let rect = if let Some(CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = bounds
            {
                Rect::from_min_max(
                    pos2(x as f32 / w, y as f32 / h),
                    pos2((x + width) as f32 / w, (y + height) as f32 / h),
                )
            } else {
                frame.limit
            };
            if pasted {
                self.areas[self.active].effect.set_crop(rect);
            } else {
                self.photo_crop = (rect != frame.limit).then_some(rect);
            }
        }
        if modal.inner.is_some() || modal.should_close() {
            self.trim_editor = None;
        }
    }

    fn snap(&self, rect: Rect, frame: &CropFrame, screen: Vec2) -> (Rect, [Option<f32>; 2]) {
        let bounds = if let Some(active) = self.areas.get(self.active) {
            let mut shifted = active.world_bounds(frame.size);
            shifted = shifted.translate(rect.center() - shifted.center());
            shifted
        } else {
            rect
        };
        let mut delta = Vec2::ZERO;
        let mut guides = [None, None];
        for axis in 0..2 {
            let mut best = 4. / screen[axis];
            let refs = std::iter::once(frame.limit).chain(
                self.areas
                    .iter()
                    .enumerate()
                    .filter(|(idx, area)| {
                        *idx != self.active && area.shown() && !area.effect.unrestricted_healing()
                    })
                    .map(|(_, area)| area.world_bounds(frame.size)),
            );
            for other in refs {
                for target in [other.min[axis], other.center()[axis], other.max[axis]] {
                    for point in [bounds.min[axis], bounds.center()[axis], bounds.max[axis]] {
                        let diff = target - point;
                        if diff.abs() <= best
                            && rect.min[axis] + diff >= 0.
                            && rect.max[axis] + diff <= 1.
                        {
                            best = diff.abs();
                            guides[axis] = Some(target);
                            delta[axis] = diff;
                        }
                    }
                }
            }
        }
        (rect.translate(delta), guides)
    }

    fn healing_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) {
        use egui::PointerButton::Primary;
        let area = &mut self.areas[self.active];
        let accepts =
            |p| area.effect.unrestricted_healing() || area.contains(size, to_image(image, p));
        if response.hover_pos().is_some_and(accepts) {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let continuing = std::mem::take(&mut self.heal_drag);
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        if response.clicked_by(Primary) {
            if accepts(pos) {
                area.effect.stroke_at(to_image(image, pos), true, area.rect);
            }
        } else if response.dragged_by(Primary) || response.drag_stopped_by(Primary) {
            // Only start inside the shape. Keep the path when crossing an edge
            // or a hole and let the mask clip every dab, including its radius.
            if response.drag_started_by(Primary) {
                let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                if !accepts(start) {
                    return;
                }
                area.effect
                    .stroke_at(to_image(image, start), true, area.rect);
            } else if !continuing {
                return;
            }
            area.effect
                .stroke_at(to_image(image, pos), false, area.rect);
            self.heal_drag = !response.drag_stopped_by(Primary);
        }
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: [u32; 2],
        view: Vec2,
        frame: &CropFrame,
    ) -> Option<CropAction> {
        let (stage, response) = ui.allocate_exact_size(view, egui::Sense::hover());
        let oriented = vec2(frame.size[0] as f32, frame.size[1] as f32);
        let scale = ((stage.size() - Vec2::splat(16.)).max(Vec2::splat(1.)) / oriented).min_elem();
        let fit = Rect::from_center_size(stage.center(), oriented * scale);
        if self.is_area_editor() {
            ui.set_clip_rect(ui.clip_rect().intersect(stage));
        }
        let image = self.view.photo(stage, fit);
        if self.layer_move.is_none() {
            self.nudge(ui, frame);
        }
        let mut selection = self.current_selection(frame);
        let interaction = ui.interact(
            image.intersect(stage),
            response.id.with("image"),
            egui::Sense::click_and_drag(),
        );
        interaction.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Image,
                ui.is_enabled(),
                if self.is_area_editor() {
                    tr("Adjust Image")
                } else {
                    "Crop preview"
                },
            )
        });
        let (origin, pointer, down) = ui.input(|input| {
            (
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
                input.pointer.primary_down(),
            )
        });
        let mut line = None;
        let mut guides = [None, None];
        let picking = self
            .areas
            .get(self.active)
            .is_some_and(|a| a.effect.picking());
        let brush = !self.modify.enabled
            && self.drawing.is_none()
            && self
                .areas
                .get(self.active)
                .is_some_and(|a| self.toolbar.painting_heal(a));
        let stamping = !self.modify.enabled
            && self.drawing.is_none()
            && self.ink.is_none()
            && !self.clean
            && !self.compare
            && ui.is_enabled()
            && self.toolbar.settings_open()
            && self
                .areas
                .get(self.active)
                .is_some_and(|a| a.shown() && a.effect.stamping());
        let inspecting = self.color_input(ui, stage);
        let (menu_open, mut action) = if inspecting {
            (true, None)
        } else {
            self.selection_menu(ui, &interaction, image, fit, frame.size)
        };
        let navigating = self.is_area_editor()
            && !menu_open
            && !self.clean
            && !self.compare
            && self.trim_editor.is_none()
            && self.drag.is_none()
            && self.vertex.is_none()
            && !self.modify.dragging()
            && !self.heal_drag
            && !self.stamp_drag
            && self.view.navigate(ui, &interaction, stage, fit);
        let mut stamp_pointer = None;
        if !brush || menu_open || self.clean || self.compare || !ui.is_enabled() {
            self.heal_drag = false;
        }
        if !stamping || menu_open {
            self.stamp_drag = false;
            self.stamp_release = None;
            self.stamp_preview = None;
        }
        if self.multiple() && self.select_crop_at(&interaction, image, size) {
            ui.ctx().request_repaint();
        } else if menu_open || navigating {
            // The menu or view owns the complete gesture, including finger-up.
        } else if self.layer_move.is_some() {
            if ui.is_enabled() && !self.clean && !self.compare {
                self.move_layer_input(ui, &interaction, image);
            }
        } else if self.modify.enabled
            && !self.clean
            && !self.compare
            && self.ink.is_none()
            && !picking
        {
            if let Some(radius) = self.modify.eraser {
                self.erase_motion(ui, &interaction, image, frame.size, radius);
            } else {
                self.modify_input(ui, &interaction, image, frame.size);
            }
        } else if let Some(ink) = self.ink.as_mut() {
            ink.input(ui, &interaction, image);
        } else if stamping {
            stamp_pointer = self.stamp_input(ui, &interaction, image, frame.size);
        } else if brush {
            if !self.clean && !self.compare && ui.is_enabled() {
                self.healing_input(ui, &interaction, image, frame.size);
            }
        } else if picking {
            if interaction.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if interaction.clicked()
                && let Some(pos) = interaction.interact_pointer_pos()
            {
                self.sample = Some(to_image(image, pos));
            }
        } else if self.full_image()
            || self
                .areas
                .get(self.active)
                .is_some_and(|a| a.effect.unrestricted_healing())
        {
            // A full-image adjustment has no draggable border. A deliberate
            // click on a local shape can still reactivate its settings.
            if interaction.clicked()
                && let Some(pos) = interaction.interact_pointer_pos()
                && let Some(idx) = self
                    .areas
                    .iter()
                    .rposition(|a| a.contains(frame.size, to_image(image, pos)))
            {
                self.activate(idx);
            }
        } else if self.is_area_editor()
            && (self.rotation_input(ui, &interaction, image, frame.size)
                || self.selection_input(ui, &interaction, image, frame.size))
        {
            // The point editor owns this gesture until the last vertex is released.
        } else if self.horizon {
            if interaction.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if let (Some(start), Some(end)) = (origin, pointer)
                && image.contains(start)
                && (interaction.dragged() || interaction.drag_stopped())
            {
                let end = end.clamp(image.min, image.max);
                line = Some([start, end]);
                if interaction.drag_stopped() && start.distance(end) > 8. {
                    self.straighten = horizon_angle(self.straighten, end - start);
                    self.horizon = false;
                    if !self.is_path_crop() && !self.multiple() {
                        self.selection = None;
                    }
                    self.drag = None;
                    ui.ctx().request_repaint();
                }
            }
        } else if self.is_path_crop() && self.crop_path_input(ui, &interaction, image, frame) {
            // A path in progress owns its pointer until it closes.
        } else {
            let angle = self
                .areas
                .get(self.active)
                .map_or(0., |a| a.effect.rotation);
            if self.is_area_editor()
                && (interaction.clicked()
                    || interaction.drag_started_by(egui::PointerButton::Primary))
                && let Some(pos) = origin.or(pointer)
                && (self.areas[self.active].fixed()
                    || selection.is_none_or(|r| corner_at(r, image, pos, angle).is_none()))
                && let Some(idx) = self.areas.iter().rposition(|a| {
                    (interaction.clicked() || !a.fixed())
                        && a.contains(frame.size, to_image(image, pos))
                })
                && (interaction.clicked()
                    || self.areas[self.active].fixed()
                    || !self.areas[self.active].contains(frame.size, to_image(image, pos)))
            {
                if self.active != idx {
                    self.activate(idx);
                }
                selection = Some(self.areas[idx].fitted(frame.size));
            }
            if self.is_area_editor()
                && interaction.clicked()
                && let Some(pos) = interaction.interact_pointer_pos()
            {
                self.zoom_click(ui, stage, fit, image, frame.size, pos);
            }
            if interaction.drag_started_by(egui::PointerButton::Primary)
                && !self.areas.get(self.active).is_some_and(|a| a.fixed())
                && frame.limit.is_positive()
                && let Some(origin) = origin
            {
                let normalized = to_image(image, origin).clamp(frame.limit.min, frame.limit.max);
                let angle = self
                    .areas
                    .get(self.active)
                    .map_or(0., |a| a.effect.rotation);
                let corner = selection.and_then(|rect| {
                    corner_at(rect, image, origin, angle).map(|index| {
                        rotate_point(
                            corners(rect)[(index + 2) % 4],
                            rect.center(),
                            image.size(),
                            angle,
                        )
                    })
                });
                self.drag = Some(if let Some(anchor) = corner {
                    if angle == 0. {
                        Drag::Draw { anchor }
                    } else {
                        Drag::Resize { anchor, angle }
                    }
                } else if let Some(rect) = selection.filter(|rect| {
                    rect.contains(rotate_point(
                        normalized,
                        rect.center(),
                        image.size(),
                        -angle,
                    ))
                }) {
                    Drag::Move {
                        origin: normalized,
                        rect,
                    }
                } else {
                    if let Some(area) = self.areas.get_mut(self.active) {
                        area.effect.rotation = 0.;
                    }
                    Drag::Draw { anchor: normalized }
                });
            }
            if let Some(drag) = self.drag {
                if let Some(pos) = pointer {
                    let pos = to_image(image, pos);
                    let frame = self.frame(size);
                    let rect = match drag {
                        Drag::Draw { anchor } => frame.draw(anchor, pos),
                        Drag::Rotate { .. } => return None,
                        Drag::Resize { anchor, angle } => {
                            let local = rotate_point(pos, anchor, image.size(), -angle);
                            let mut delta = local - anchor;
                            if let Some(ratio) = frame.ratio {
                                let size = fit_aspect(delta.abs(), ratio);
                                delta = vec2(size.x.copysign(delta.x), size.y.copysign(delta.y));
                            }
                            let center =
                                rotate_point(anchor + delta * 0.5, anchor, image.size(), angle);
                            frame.fitted(Rect::from_center_size(center, delta.abs()))
                        }
                        Drag::Move { origin, rect } => {
                            let moved = frame.fitted(rect.translate(pos - origin));
                            if self.is_area_editor() && !ui.input(|i| i.modifiers.alt) {
                                let (snapped, lines) = self.snap(moved, &frame, image.size());
                                guides = lines;
                                snapped
                            } else {
                                moved
                            }
                        }
                    };
                    if self.is_area_editor() {
                        if rect.is_positive() {
                            self.areas[self.active].rect = rect;
                        }
                    } else {
                        self.selection = Some(rect);
                    }
                }
                if !down {
                    self.drag = None;
                }
            }

            if !self.areas.get(self.active).is_some_and(|a| a.fixed())
                && let Some(pos) = interaction.hover_pos()
            {
                let cursor = match selection {
                    Some(rect) => match corner_at(rect, image, pos, angle) {
                        Some(0 | 2) => CursorIcon::ResizeNwSe,
                        Some(_) => CursorIcon::ResizeNeSw,
                        None if rect.contains(rotate_point(
                            to_image(image, pos),
                            rect.center(),
                            image.size(),
                            -angle,
                        )) =>
                        {
                            CursorIcon::Move
                        }
                        None => CursorIcon::Crosshair,
                    },
                    None => CursorIcon::Crosshair,
                };
                ui.ctx().set_cursor_icon(cursor);
            }
        }
        let painter = &ui.painter().clone();
        let image = self.view.photo(stage, fit);
        painter.rect_filled(stage, 8, theme::canvas(ui.ctx()));
        let source_size = vec2(size[0] as f32, size[1] as f32) * (scale * self.view.zoom());
        egui::Image::new((texture, source_size))
            .rotate(self.angle().to_radians(), vec2(0.5, 0.5))
            .paint_at(ui, Rect::from_center_size(image.center(), source_size));
        if self.is_area_editor() {
            action = self.area_toolbar(ui, stage, image, frame.size).or(action);
            if self.color_comparing() {
                crate::viewer::light_color::original_hint(ui, stage);
                return action;
            }
            if picking && self.areas[self.active].effect.picking() {
                self.paint_picker_input(ui, image);
                return action;
            }
            self.color.picker = None;
            self.sample = None;
            if self.compare {
                return action;
            }
            if let Some(id) = self.peek_texture(ui.ctx(), false) {
                painter.rect_filled(image, 0, theme::canvas(ui.ctx()));
                painter.image(
                    id,
                    image,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                return action;
            }
            self.paint_areas(
                ui,
                image,
                frame.size,
                interaction.hover_pos(),
                stamp_pointer,
            );
            if self.layer_move.is_some() && !self.clean {
                self.paint_layer_bounds(ui, image, frame.size);
                return action;
            }
            self.hover_outline(ui, image, frame.size, false);
            if !self.clean && self.paint_color_guides(ui, stage, image, texture, source_size) {
                return action;
            }
        }
        if self.clean && self.drawing.is_none() && self.ink.is_none() {
            if let Some(trim) = self.photo_crop {
                let inner = from_image(image, trim);
                for edge in [
                    Rect::from_min_max(image.min, inner.left_bottom()),
                    Rect::from_min_max(inner.right_top(), image.max),
                    Rect::from_min_max(image.min, inner.right_top()),
                    Rect::from_min_max(inner.left_bottom(), image.max),
                ] {
                    painter.rect_filled(edge, 0, theme::canvas(ui.ctx()));
                }
            }
            return action;
        }
        if let Some(ink) = &self.ink {
            ink.paint(ui, image);
            return action;
        }
        if self.drawing.is_some() {
            self.paint_draft(ui, image, interaction.hover_pos());
            return action;
        }
        if let Some(trim) = self.photo_crop {
            draw_selection(painter, image, from_image(image, trim));
        }
        for (axis, guide) in guides.into_iter().enumerate() {
            if let Some(at) = guide {
                let mut points = [image.min, image.max];
                for point in &mut points {
                    point[axis] = image.min[axis] + image.size()[axis] * at;
                }
                painter.line_segment(points, (1.5, ui.visuals().selection.stroke.color));
                if self.areas[self.active].effect.has_insert() {
                    for end in points {
                        painter.circle(
                            end,
                            3.,
                            ui.visuals().selection.stroke.color,
                            (1., Color32::WHITE),
                        );
                    }
                }
            }
        }
        let selection = self
            .current_selection(frame)
            .filter(|_| self.path.is_empty())
            .map(|rect| from_image(image, rect));
        if self.multiple() {
            self.draw_crops(ui, image, size, selection);
        } else if let Some(rect) = selection {
            if self.is_area_editor() {
                if stamping {
                    if !menu_open {
                        self.paint_stamp_cursor(ui, image, frame.size, rect, stamp_pointer);
                    }
                    return action;
                }
                let active = &self.areas[self.active];
                if !active.shown() {
                    return action;
                }
                // Keep the selected shape visible while painting and when
                // returning to its adjustment from the side panel.
                if active.has_selection() {
                    active.draw_outline(
                        painter,
                        rect,
                        Stroke::new(3_f32, Color32::from_black_alpha(155)),
                    );
                    active.draw_outline(painter, rect, Stroke::new(1.25_f32, Color32::WHITE));
                }
                if self.toolbar.painting_heal(active) && !self.modify.enabled {
                    if let Some(pointer) = interaction.hover_pos()
                        && (active.effect.unrestricted_healing()
                            || active.contains(frame.size, to_image(image, pointer)))
                    {
                        let radius = active.effect.brush_radius() * image.size().min_elem();
                        painter.circle_stroke(
                            pointer,
                            radius,
                            (3., Color32::from_black_alpha(130)),
                        );
                        painter.circle_stroke(pointer, radius, (1.25, Color32::WHITE));
                    }
                    return action;
                }
                if !active.has_selection() || active.fixed() {
                    return action;
                }
                if self.modify.enabled {
                    if let Some(radius) = self.modify.eraser {
                        if let Some(pos) = interaction.hover_pos() {
                            let radius = rect.size().min_elem() * f32::from(radius) / 100.;
                            painter.circle_stroke(pos, radius, (3., Color32::BLACK));
                            painter.circle_stroke(pos, radius, (1.5, Color32::WHITE));
                        }
                    } else {
                        self.draw_handles(ui, image, frame.size);
                        self.precision_loupe(ui, image, frame.size, texture, source_size);
                    }
                    return action;
                }
                for p in active.vertices(frame.size) {
                    painter.circle(
                        image.min + p.to_vec2() * image.size(),
                        4.,
                        Color32::WHITE,
                        (1., Color32::BLACK),
                    );
                }
                self.draw_knob(ui, image, frame.size);
                for c in turned(rect, active.effect.rotation) {
                    painter.circle(
                        c,
                        5.,
                        ui.visuals().selection.stroke.color,
                        (1.5, Color32::WHITE),
                    );
                }
            } else if *self.crop_shape != CropShape::Rectangle {
                self.draw_cutout(ui, image, rect);
            } else {
                draw_selection(painter, image, rect);
            }
        }
        if let Some(l) = line {
            painter.line_segment(l, (4., Color32::BLACK));
            painter.line_segment(l, (2., Color32::LIGHT_GREEN));
        }
        if self.grid && !self.is_area_editor() {
            draw_grid(painter, selection.unwrap_or(image));
        }
        if !self.path.is_empty() {
            self.draw_crop_path(ui, image, interaction.hover_pos());
        }
        action
    }
}

fn horizon_angle(current: f32, delta: Vec2) -> f32 {
    let error = (delta.angle().to_degrees() + 45.).rem_euclid(90.) - 45.;
    (current - error).clamp(-45., 45.)
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

fn corner_at(rect: Rect, image: Rect, pos: Pos2, angle: f32) -> Option<usize> {
    turned(from_image(image, rect), angle)
        .into_iter()
        .enumerate()
        .map(|(index, corner)| (index, pos.distance_sq(corner)))
        .filter(|(_, distance)| *distance <= 100.)
        .min_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(index, _)| index)
}

fn to_image(image: Rect, pos: Pos2) -> Pos2 {
    let span = (pos.clamp(image.min, image.max) - image.min) / image.size();
    pos2(span.x, span.y)
}

fn from_image(image: Rect, rect: Rect) -> Rect {
    Rect::from_min_max(
        image.min + rect.min.to_vec2() * image.size(),
        image.min + rect.max.to_vec2() * image.size(),
    )
}

pub(crate) fn pixel_bounds(rect: Rect, [width, height]: [u32; 2]) -> Option<CropAction> {
    if width == 0 || height == 0 || rect.width() <= 0. || rect.height() <= 0. {
        return None;
    }
    let edge = |fraction: f32, span: u32| (f64::from(fraction) * f64::from(span)).round() as u32;
    let x = edge(rect.min.x, width).min(width - 1);
    let y = edge(rect.min.y, height).min(height - 1);
    let right = edge(rect.max.x, width).clamp(x + 1, width);
    let bottom = edge(rect.max.y, height).clamp(y + 1, height);
    Some(CropAction::Apply {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn draw_selection(painter: &egui::Painter, image: Rect, rect: Rect) {
    let painter = painter.with_clip_rect(image);
    shade_exterior(&painter, image, rect);
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(3_f32, Color32::from_black_alpha(190)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(1.25_f32, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    crop_handles(&painter, rect);
}

fn shade_exterior(painter: &egui::Painter, image: Rect, rect: Rect) {
    let shade = Color32::from_black_alpha(125);
    for edge in [
        Rect::from_min_max(image.min, pos2(image.right(), rect.top())),
        Rect::from_min_max(pos2(image.left(), rect.bottom()), image.max),
        Rect::from_min_max(pos2(image.left(), rect.top()), rect.left_bottom()),
        Rect::from_min_max(rect.right_top(), pos2(image.right(), rect.bottom())),
    ] {
        painter.rect_filled(edge, 0, shade);
    }
}

fn crop_handles(painter: &egui::Painter, rect: Rect) {
    for corner in corners(rect) {
        painter.rect(
            Rect::from_center_size(corner, Vec2::splat(8.)),
            2,
            Color32::WHITE,
            Stroke::new(1_f32, Color32::from_black_alpha(155)),
            egui::StrokeKind::Inside,
        );
    }
}

fn draw_grid(painter: &egui::Painter, rect: Rect) {
    for fraction in [1. / 3., 2. / 3.] {
        let x = rect.left() + fraction * rect.width();
        let y = rect.top() + fraction * rect.height();
        for line in [
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            [pos2(rect.left(), y), pos2(rect.right(), y)],
        ] {
            painter.line_segment(line, Stroke::new(2_f32, Color32::from_black_alpha(100)));
            painter.line_segment(line, Stroke::new(0.9_f32, Color32::from_white_alpha(195)));
        }
    }
}

// Locate compact commands by their accessible name, independent of toolbar
// position, translated label width and whether the button also paints text.
#[cfg(test)]
pub(crate) fn command_position(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
    command_position_in(out, label, Rect::EVERYTHING)
}

#[cfg(test)]
pub(crate) fn command_position_in(
    out: &egui::FullOutput,
    label: &str,
    region: Rect,
) -> Option<Pos2> {
    let update = out.platform_output.accesskit_update.as_ref()?;
    update.nodes.iter().find_map(|(_, node)| {
        if node.label() != Some(label) || !node.supports_action(egui::accesskit::Action::Click) {
            return None;
        }
        let b = node.bounds()?;
        let p = pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5);
        region.contains(p).then_some(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recovered_crop_reproduces_the_original_bounds_and_straightening() {
        let mut editor = CropSelection::new(90.);
        editor.selection = Some(Rect::from_min_max(pos2(0.1, 0.2), pos2(0.6, 0.9)));
        editor.straighten = -12.;
        editor.trim = true;
        let mut recovered = CropSelection::new(editor.initial_angle());
        let data = serde_json::to_vec(&editor.draft()).unwrap();
        assert!(recovered.restore_draft(serde_json::from_slice(&data).unwrap()));
        assert_eq!(recovered.angle(), 78.);
        assert_eq!(
            editor.pending_crop([1280, 800]),
            recovered.pending_crop([1280, 800])
        );
        let mut bad = editor.draft();
        bad.selection = Some(Rect::from_min_max(Pos2::ZERO, pos2(2., 1.)));
        assert!(!recovered.restore_draft(bad));
    }

    #[test]
    fn selection_is_bounded_in_full_size_pixels_when_preview_moves() {
        let rect = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
        let rect = CropSelection::new(0.)
            .frame([3200, 2400])
            .fitted(rect.translate(vec2(2., -2.)));
        assert_eq!(
            pixel_bounds(rect, [3200, 2400]),
            Some(CropAction::Apply {
                x: 1600,
                y: 0,
                width: 1600,
                height: 1200
            })
        );
        assert_eq!(
            pixel_bounds(rect, [1, 1]),
            Some(CropAction::Apply {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            })
        );
        assert_eq!(
            pixel_bounds(Rect::from_min_max(Pos2::ZERO, Pos2::ZERO), [1, 1]),
            None
        );
    }

    #[test]
    fn locked_presets_keep_pixel_proportions_when_resized_and_moved() {
        for (preset, rw, rh) in [
            (Preset::Original, 2, 3),
            (Preset::Square, 1, 1),
            (Preset::FourThree, 4, 3),
            (Preset::SixteenNine, 16, 9),
            (Preset::FourFive, 4, 5),
            (Preset::NineSixteen, 9, 16),
        ] {
            let mut crop = CropSelection::new(90.);
            crop.preset = preset;
            let frame = crop.frame([600, 400]);
            let resized = frame.draw(pos2(0.75, 0.8), pos2(0.1, 0.2));
            for manual in [None, Some(resized), Some(resized.translate(vec2(1., -1.)))] {
                crop.selection = manual;
                let rect = crop.current_selection(&frame).unwrap();
                let Some(CropAction::Apply {
                    x,
                    y,
                    width,
                    height,
                }) = pixel_bounds(rect, frame.size)
                else {
                    panic!("no crop");
                };
                assert!(x + width <= 400 && y + height <= 600);
                if preset == Preset::Original {
                    assert!((width as f32 - height as f32 * rw as f32 / rh as f32).abs() <= 1.);
                } else {
                    assert_eq!(width * rh, height * rw);
                }
            }
        }
    }

    #[test]
    fn trimming_removes_only_rotated_corners_and_keeps_quarter_turns_intact() {
        let mut source = image::RgbaImage::from_pixel(101, 75, image::Rgba([1, 2, 3, 255]));
        source.get_pixel_mut(50, 37)[3] = 0;
        for angle in [-90., -16., 0., 8.5, 45., 110.] {
            let mut crop = CropSelection::new(angle);
            crop.trim = true;
            let frame = crop.frame([101, 75]);
            let rect = crop.current_selection(&frame).unwrap();
            let rotated = canvas::oriented_pixels(&source, angle).unwrap();
            let Some(CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = pixel_bounds(rect, frame.size)
            else {
                panic!("no crop");
            };
            if angle % 90. == 0. {
                assert_eq!((width, height), rotated.dimensions());
            } else {
                assert_eq!(rotated.get_pixel(0, 0)[3], 0);
            }
            for (px, py) in [
                (x, y),
                (x + width - 1, y),
                (x, y + height - 1),
                (x + width - 1, y + height - 1),
            ] {
                assert_eq!(rotated.get_pixel(px, py)[3], 255, "corner at angle {angle}");
            }
            assert!(rotated.get_pixel(x + width / 2, y + height / 2)[3] < 255);
        }
    }

    #[test]
    fn edit_area_polygon_cancels_or_commits_and_strip_switches_between_shapes() {
        use crate::viewer::region_effect::{Mode, Shape};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut editor = CropSelection::new(0.);
        let source = image::RgbaImage::new(400, 300);
        let texture = egui::TextureId::Managed(777);
        editor.set_effect(RegionEffect::new(&ctx, &source, 0., Mode::Fill).unwrap());
        let frame = |editor: &mut CropSelection, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 720.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert!(editor.show(ctx, texture, [400, 300]).is_none());
                },
            )
        };
        let click = |editor: &mut CropSelection, pos: Pos2| {
            frame(editor, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    editor,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };
        let label = |editor: &mut CropSelection, text: &str| {
            frame(editor, vec![]);
            let response = frame(editor, vec![]);
            let pos = command_position(&response, text)
                .or_else(|| {
                    response.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == text => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                })
                .unwrap_or_else(|| panic!("not visible: {text}"));
            click(editor, pos);
        };
        let select = |editor: &mut CropSelection, shape: &str| {
            let closed = frame(editor, vec![]);
            // The dock describes the shape even when the picker is closed.
            for choice in ["Rectangle", "Ellipse", "Polygon"] {
                assert!(command_position(&closed, choice).is_none());
            }
            label(editor, "Select Area");
            assert!(command_position(&frame(editor, vec![]), shape).is_some());
            label(editor, shape);
            assert!(!frame(editor, vec![]).shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Feather")
            ));
        };
        select(&mut editor, "Ellipse");
        assert_eq!(editor.areas[0].effect.shape.name(), "Ellipse");
        editor.add_area(true);
        select(&mut editor, "Rectangle");
        assert_eq!(editor.areas[1].effect.shape.name(), "Rectangle");
        select(&mut editor, "Ellipse");
        select(&mut editor, "Polygon");
        assert!(editor.drawing.is_some());
        let before = editor.areas[1].rect;
        for done in [false, true] {
            frame(&mut editor, vec![]);
            for v in [pos2(352., 220.), pos2(703., 250.), pos2(536., 490.)] {
                click(&mut editor, v);
            }
            assert!(matches!(editor.areas[1].effect.shape, Shape::Polygon(_)));
            if done {
                label(&mut editor, "Done");
            } else {
                label(&mut editor, "Cancel");
                assert!(matches!(editor.areas[1].effect.shape, Shape::Ellipse));
                assert_eq!(editor.areas[1].rect, before);
                select(&mut editor, "Polygon");
            }
        }
        assert!(editor.drawing.is_none());
        assert_eq!(editor.areas[1].vertices([400, 300]).len(), 3);
        label(&mut editor, "1  Solid Fill");
        assert_eq!(editor.active, 0);
        assert!(matches!(editor.areas[0].effect.shape, Shape::Ellipse));
        label(&mut editor, "2  Solid Fill");
        assert_eq!(editor.active, 1);
    }

    #[test]
    fn viewer_inventory_crop_only_reopens_the_saved_bounds_without_an_undo_step() {
        let ctx = egui::Context::default();
        let mut editor = CropSelection::new(0.);
        let image = image::RgbaImage::new(120, 80);
        let effect =
            RegionEffect::new(&ctx, &image, 0., crate::viewer::region_effect::Mode::Select)
                .unwrap();
        editor.set_effect(effect);
        assert!(!editor.has_adjustments());
        editor.photo_crop = Some(Rect::from_min_max(pos2(0.1, 0.25), pos2(0.9, 0.75)));
        let mut reopened = editor.editable_copy();
        reopened.reopen_adjustments();
        assert!(reopened.has_adjustments());
        reopened.revisit_inventory(&ctx, InventoryAction::Crop);
        let trim = reopened.trim_editor.as_ref().unwrap();
        assert!(!trim.pasted);
        assert_eq!(trim.editor.selection, editor.photo_crop);
        assert!(!reopened.can_step_area(false));
        assert_eq!(reopened.pending_crop([120, 80]), (false, None));
    }

    #[test]
    fn edit_area_overlap_order_visibility_duplicate_delete_and_final_crop() {
        use crate::viewer::region_effect::Mode;
        use image::{Rgba, RgbaImage};
        let ctx = egui::Context::default();
        let src = RgbaImage::from_pixel(100, 100, Rgba([0, 0, 64, 255]));
        let mut areas = CropSelection::new(0.);
        areas.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Select).unwrap());
        let pixel = |v| Ok(RgbaImage::from_pixel(3, 3, Rgba([v, 0, 0, 255])));
        areas.paste(&ctx, pixel(100));
        areas.add_area(true);
        assert_ne!(areas.areas[0].rect, areas.areas[1].rect);
        areas.paste(&ctx, pixel(200));
        let center = |a: &CropSelection| a.apply_areas(src.clone())[(50, 50)][0];
        assert_eq!(center(&areas), 200);
        areas.reorder(1, 0);
        assert_eq!(center(&areas), 100);
        areas.areas[1].visible = false;
        assert_eq!(center(&areas), 200);
        areas.remove_area();
        assert_eq!(areas.pending_crop([100, 100]), (false, None));
        areas.areas[0].visible = true;
        areas.add_area(false);
        areas.areas[1].effect = RegionEffect::new(&ctx, &src, 0., Mode::Pixelate).unwrap();
        areas.prepare_areas(&ctx, [100, 100]);
        assert_eq!(center(&areas), 100);
        areas.areas[0].visible = false;
        areas.prepare_areas(&ctx, [100, 100]);
        assert_eq!(center(&areas), 0);
        areas.photo_crop = Some(Rect::from_min_max(pos2(0.2, 0.3), pos2(0.9, 0.8)));
        assert_eq!(areas.apply_areas(src).dimensions(), (70, 50));
    }

    #[test]
    fn edit_area_snaps_to_nearby_center_and_edges_only() {
        let area = CropSelection::new(0.);
        let frame = area.frame([500, 500]);
        let (rect, guides) = area.snap(
            Rect::from_center_size(pos2(0.507, 0.205), vec2(0.4, 0.4)),
            &frame,
            vec2(500., 500.),
        );
        assert_eq!(guides, [Some(0.5), Some(0.)]);
        assert!((rect.center().x - 0.5).abs() < 1e-6);
        let (_, guides) = area.snap(rect.translate(vec2(0.05, 0.05)), &frame, vec2(500., 500.));
        assert_eq!(guides, [None, None]);
    }

    #[test]
    fn area_insert_controls_leave_a_visible_canvas_in_compact_windows() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let image = image::RgbaImage::new(64, 64);
        let texture = ctx.load_texture(
            "photo",
            egui::ColorImage::filled([64, 64], Color32::WHITE),
            Default::default(),
        );
        for &language in crate::i18n::Language::ALL {
            language.activate();
            for mode in [
                crate::viewer::region_effect::Mode::Text,
                crate::viewer::region_effect::Mode::Paste,
                crate::viewer::region_effect::Mode::Emoji,
            ] {
                let mut selection = CropSelection::new(0.);
                selection.set_effect(RegionEffect::new(&ctx, &image, 0., mode).unwrap());
                if mode == crate::viewer::region_effect::Mode::Paste {
                    selection.paste(&ctx, Ok(image.clone()));
                }
                let run = |sel: &mut CropSelection| {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            sel.show(ctx, texture.id(), [64, 64]);
                        },
                    )
                };
                run(&mut selection);
                let out = run(&mut selection);
                let height = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Mesh(m) if m.texture_id == texture.id() => {
                            Some(m.calc_bounds().height())
                        }
                        _ => None,
                    })
                    .fold(0., f32::max);
                assert!(
                    height >= 75.,
                    "{language:?} {} preview {height}",
                    mode as u8
                );
            }
        }
        crate::i18n::Language::English.activate();
    }
    #[test]
    fn edit_area_moves_resizes_and_redraws_at_minimum_window_size() {
        use crate::viewer::region_effect::Mode;
        let ctx = egui::Context::default();
        let texture = egui::TextureId::Managed(500);
        let size = [200, 100];
        let mut area = CropSelection::new(0.);
        area.set_effect(
            RegionEffect::new(&ctx, &image::RgbaImage::new(200, 100), 0., Mode::Pixelate).unwrap(),
        );
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        let frame = |area: &mut CropSelection, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert!(area.show(ctx, texture, size).is_none());
                },
            )
        };
        frame(&mut area, vec![]);
        let out = frame(&mut area, vec![]);
        let image = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .unwrap();
        assert!(
            screen.contains_rect(image) && image.height() > 200.,
            "image bounds {image:?}"
        );
        let drag = |area: &mut CropSelection, from: Pos2, to: Pos2| {
            let click = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(area, vec![egui::Event::PointerMoved(from)]);
            frame(area, vec![click(from, true)]);
            frame(area, vec![egui::Event::PointerMoved(to)]);
            frame(area, vec![click(to, false)]);
            assert!(area.drag.is_none());
        };
        let pos = |x, y| image.min + image.size() * vec2(x, y);
        drag(&mut area, pos(0.5, 0.5), pos(0.65, 0.65));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 90,
                y: 45,
                width: 80,
                height: 40
            })
        );
        drag(&mut area, pos(0.85, 0.85), pos(0.95, 0.9));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 90,
                y: 45,
                width: 100,
                height: 45
            })
        );
        drag(&mut area, pos(0.1, 0.1), pos(0.3, 0.3));
        assert_eq!(
            area.pending_crop(size).1,
            Some(CropAction::Apply {
                x: 20,
                y: 10,
                width: 40,
                height: 20
            })
        );
    }

    #[test]
    fn dragging_past_preview_crops_to_image_edges() {
        let ctx = egui::Context::default();
        let mut selection = CropSelection::new(0.);
        let texture = egui::TextureId::Managed(9);
        let size = [960, 640];
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 500.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        selection.preview(
                            ui,
                            texture,
                            size,
                            vec2(430., 300.),
                            &selection.frame(size),
                        );
                    });
                },
            )
        };
        let image = frame(Vec::new())
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
                _ => None,
            })
            .unwrap();
        let start = image.min + image.size() * 0.25;
        let end = image.max + vec2(28., 28.);
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(start)]);
        frame(vec![click(start, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![click(end, false)]);
        assert_eq!(
            selection
                .selection
                .and_then(|rect| pixel_bounds(rect, size)),
            Some(CropAction::Apply {
                x: 240,
                y: 160,
                width: 720,
                height: 480,
            })
        );
        assert!(selection.drag.is_none());
    }
}

#[test]
fn horizon_uses_the_closest_axis_in_either_direction() {
    assert!((horizon_angle(0., Vec2::new(10., 1.)) + 5.71).abs() < 0.01);
    assert!((horizon_angle(0., Vec2::new(-10., -1.)) + 5.71).abs() < 0.01);
    assert!((horizon_angle(0., Vec2::new(1., 10.)) - 5.71).abs() < 0.01);
    assert_eq!(horizon_angle(-43., Vec2::new(10., 1.)), -45.);
}
