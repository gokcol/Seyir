//! Persist just the floating panels' geometry. Positions are relative to the
//! available space so a right-aligned panel stays on screen on smaller displays.
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Geometry {
    fraction: [f32; 2],
    size: [f32; 2],
}

impl Geometry {
    fn capture(bounds: Rect, rect: Rect) -> Self {
        let room = (bounds.size() - rect.size()).max(Vec2::splat(1.));
        let fraction = ((rect.min - bounds.min) / room).clamp(Vec2::ZERO, Vec2::splat(1.));
        Self {
            fraction: fraction.into(),
            size: rect.size().into(),
        }
    }
    fn restore(self, bounds: Rect) -> Rect {
        let size = Vec2::from(self.size).clamp(Vec2::ZERO, bounds.size().max(Vec2::ZERO));
        let fraction = Vec2::from(self.fraction).clamp(Vec2::ZERO, Vec2::splat(1.));
        Rect::from_min_size(bounds.min + fraction * (bounds.size() - size), size)
    }
    fn save(self, path: &Path) -> io::Result<()> {
        let Some(dir) = path.parent() else {
            return Ok(());
        };
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut temp, &self)?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[derive(Clone, Default)]
struct State {
    saved: Option<Geometry>,
    last: Option<Rect>,
    bounds: Option<Rect>,
    moved: bool,
}

pub(super) struct Panel {
    name: &'static str,
    bounds: Rect,
    pub(super) rect: Rect,
}

impl Panel {
    pub(super) fn new(
        ctx: &egui::Context,
        name: &'static str,
        bounds: Rect,
        pos: Pos2,
        size: Vec2,
    ) -> Self {
        let saved = ctx.data_mut(|data| {
            data.get_temp_mut_or_insert_with(egui::Id::new(name), || {
                let saved = crate::path_list::config_path(name)
                    .and_then(|p| fs::read(p).ok())
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                State {
                    saved,
                    ..Default::default()
                }
            })
            .saved
        });
        let rect = saved.map_or(Rect::from_min_size(pos, size), |s| s.restore(bounds));
        Self { name, bounds, rect }
    }

    pub(super) fn remember(&self, ctx: &egui::Context, rect: Rect) {
        if !rect.is_positive() || !rect.is_finite() {
            return;
        }
        let (down, up) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_released()));
        let save = ctx.data_mut(|data| {
            let state = data.get_temp_mut_or_default::<State>(egui::Id::new(self.name));
            // Window resizes and content changes also move the top left.
            // Persist only a deliberate move or resize inside a stable viewport.
            let stable = state.bounds.replace(self.bounds) == Some(self.bounds);
            let changed = state.last.replace(rect).is_some_and(|old| old != rect);
            if !stable {
                state.moved = false;
            }
            state.moved |= stable && changed && (down || up);
            if !down && std::mem::take(&mut state.moved) {
                state.saved = Some(Geometry::capture(self.bounds, rect));
                state.saved
            } else {
                None
            }
        });
        if let Some(saved) = save
            && let Some(path) = crate::path_list::config_path(self.name)
            && let Err(e) = saved.save(&path)
        {
            eprintln!("Could not remember floating panel position: {e}");
        }
    }
}

#[test]
fn geometry_roundtrips_and_follows_a_smaller_window() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("panel");
    let bounds = Rect::from_min_size(egui::pos2(10., 30.), egui::vec2(1100., 750.));
    let rect = Rect::from_min_size(egui::pos2(780., 100.), egui::vec2(330., 430.));
    Geometry::capture(bounds, rect).save(&file).unwrap();
    let saved: Geometry = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(saved.restore(bounds), rect);
    let small = Rect::from_min_size(Pos2::ZERO, egui::vec2(660., 360.));
    assert!(small.contains_rect(saved.restore(small)));
    assert_eq!(saved.restore(small).right(), small.right());
}

/// Keep each dialog modal, but make the title a handle. Store a centre offset
/// during the gesture and normalise the actual clamped frame on release.
pub(super) struct Movable {
    placement: Panel,
    offset: Vec2,
    key: egui::Id,
}
impl Movable {
    pub(super) fn new(ctx: &egui::Context, name: &'static str) -> Self {
        let bounds = ctx.content_rect();
        let placement = Panel::new(ctx, name, bounds, bounds.center(), Vec2::ZERO);
        let key = egui::Id::new(("drag-panel", name));
        let offset = ctx
            .data(|d| d.get_temp::<Vec2>(key))
            .unwrap_or(placement.rect.center() - bounds.center());
        Self {
            placement,
            offset,
            key,
        }
    }
    pub(super) fn area(&self, id: &'static str) -> egui::Area {
        egui::Modal::default_area(id.into())
            .anchor(egui::Align2::CENTER_CENTER, self.offset)
            .constrain_to(self.placement.bounds)
    }
    pub(super) fn handle(&self, ui: &mut egui::Ui) {
        // Register after title labels so dragging text also moves the panel.
        let header = ui.min_rect();
        // Do not let the drag handle cover the header close button.
        let reserved = if crate::theme::touch(ui.ctx()) {
            40.
        } else {
            32.
        };
        let rect = Rect::from_min_size(
            header.min,
            Vec2::new(
                (header.width() - reserved - ui.spacing().item_spacing.x).max(0.),
                26.,
            ),
        );
        let drag = ui
            .interact(rect, self.key, egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        if drag.dragged() {
            let new = self.offset + drag.drag_delta();
            ui.data_mut(|d| d.insert_temp(self.key, new));
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn remember(&self, ctx: &egui::Context, rect: Rect) {
        if !ctx.input(|i| i.pointer.primary_down()) {
            ctx.data_mut(|d| d.remove::<Vec2>(self.key));
        }
        self.placement.remember(ctx, rect);
    }
}

#[test]
fn dragging_one_dialog_leaves_the_other_centered_and_restores_on_reopen() {
    let ctx = egui::Context::default();
    let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(910., 640.));
    let frame = |name: &'static str, events| {
        let mut rect = Rect::NOTHING;
        let input = egui::RawInput {
            screen_rect: Some(bounds),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let panel = Movable::new(ctx, name);
            let response = egui::Modal::new("test-export".into())
                .area(panel.area("test-export"))
                .show(ctx, |ui| {
                    ui.set_width(280.);
                    ui.heading("Resize Image");
                    ui.add_space(90.);
                    panel.handle(ui);
                });
            rect = response.response.rect;
            panel.remember(ctx, rect);
        });
        rect
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let resize = "test-resize";
    frame(resize, vec![]);
    let start = frame(resize, vec![]);
    let origin = start.center_top() + egui::vec2(-74., 20.);
    let delta = egui::vec2(-106., 45.);
    frame(
        resize,
        vec![egui::Event::PointerMoved(origin), button(origin, true)],
    );
    frame(resize, vec![egui::Event::PointerMoved(origin + delta)]);
    frame(resize, vec![button(origin + delta, false)]);
    let moved = frame(resize, vec![]);
    assert!(
        (moved.center() - start.center() - delta).length() < 2.,
        "{start:?} -> {moved:?}"
    );
    assert_eq!(frame("test-copy", vec![]), start);
    assert_eq!(frame(resize, vec![]), moved);
}

#[test]
fn viewport_resize_preserves_docked_position_while_pointer_is_pressed() {
    let ctx = egui::Context::default();
    let name = "test-panel-resize";
    let initial = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200., 820.));
    let rect = Rect::from_min_size(egui::pos2(860., 80.), egui::vec2(340., 600.));
    let saved = Geometry::capture(initial, rect);
    let key = egui::Id::new(name);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            State {
                saved: Some(saved),
                bounds: Some(initial),
                last: Some(rect),
                ..Default::default()
            },
        )
    });
    let small = Rect::from_min_size(Pos2::ZERO, egui::vec2(560., 328.));
    let at = small.right_bottom();
    let events = vec![
        egui::Event::PointerMoved(at),
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
    ];
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(small),
            events,
            ..Default::default()
        },
        |ctx| {
            let panel = Panel::new(ctx, name, small, Pos2::ZERO, Vec2::ZERO);
            assert!(small.contains_rect(panel.rect));
            panel.remember(ctx, panel.rect);
        },
    );
    assert!(!ctx.data(|d| d.get_temp::<State>(key).unwrap().moved));
    assert_eq!(
        Panel::new(&ctx, name, initial, Pos2::ZERO, Vec2::ZERO).rect,
        rect
    );
}
