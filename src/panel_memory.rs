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
            let changed = state.last.replace(rect).is_some_and(|old| old != rect);
            state.moved |= changed && (down || up);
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
