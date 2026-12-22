//! Per-folder display choices. Virtual selections, Picks, searches and private
//! sessions never contribute to the library.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
const FILE: &str = "folder-views.json";
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy)]
pub(super) struct GridView {
    pub scale: f32,
    pub period: u8,
    pub stacks: bool,
}
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy)]
struct View {
    sort: work::Sort,
    thumbnails: layout::ThumbnailSize,
    covers: bool,
    grid: Option<GridView>,
}
#[derive(Default)]
pub(super) struct Memory {
    folders: Vec<(PathBuf, View)>,
    pub best: HashSet<PathBuf>,
}
impl Memory {
    pub(super) fn load() -> Self {
        let mut data = Self {
            folders: remember::load(FILE).unwrap_or_default(),
            best: remember::load("best-shots.json").unwrap_or_default(),
        };
        data.folders.truncate(128);
        data.folders.retain(|(_, view)| {
            view.grid
                .is_none_or(|g| (0.9..=2.5).contains(&g.scale) && g.period <= 3)
        });
        data
    }
    fn view(&self, path: &Path) -> Option<View> {
        self.folders
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, v)| *v)
    }
    pub(super) fn grid(&self, path: Option<&Path>) -> Option<GridView> {
        self.view(path?)?.grid
    }
    fn update(&mut self, path: &Path, view: View) -> bool {
        if self.view(path) == Some(view) {
            return false;
        }
        self.folders.retain(|(p, _)| p != path);
        self.folders.insert(0, (path.into(), view));
        self.folders.truncate(128);
        true
    }
}
impl Viewer {
    pub(super) fn restore_folder_view(&mut self, path: &Path) {
        if !self.browse.private
            && let Some(view) = self.extras.folders.view(path)
        {
            self.sort = view.sort;
            self.thumbnail_size = view.thumbnails;
            self.favourites.covers = view.covers;
        }
    }
    pub(super) fn remember_folder_view(&mut self) {
        let Some(path) = self.folder.as_deref() else {
            return;
        };
        if self.browse.private || self.browse.scope.active() || !path.is_absolute() {
            return;
        }
        let grid = self
            .tools
            .grid
            .as_ref()
            .map(|g| GridView {
                scale: g.scale,
                period: g.groups.period,
                stacks: g.groups.stacks,
            })
            .or_else(|| self.extras.folders.grid(Some(path)));
        let view = View {
            sort: self.sort,
            thumbnails: self.thumbnail_size,
            covers: self.favourites.covers,
            grid,
        };
        if self.extras.folders.update(path, view)
            && let Err(e) = remember::save(FILE, &self.extras.folders.folders)
        {
            self.report(Err(e.to_string()));
        }
    }
}

#[test]
fn folder_display_round_trip_and_private_isolation() {
    let ctx = egui::Context::default();
    let mut viewer = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx),
        Default::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("A");
    let b = dir.path().join("B");
    viewer.folder = Some(a.clone());
    viewer.sort = work::Sort::Taken;
    viewer.favourites.covers = true;
    viewer.thumbnail_size = layout::ThumbnailSize::Large;
    viewer.toggle_grid();
    let grid = viewer.tools.grid.as_mut().unwrap();
    grid.scale = 1.9;
    grid.groups.stacks = true;
    grid.groups.period = 2;
    viewer.remember_folder_view();
    viewer.tools.grid = None;
    viewer.folder = Some(b.clone());
    viewer.browse.private = true;
    viewer.sort = work::Sort::Name;
    viewer.favourites.covers = false;
    viewer.thumbnail_size = layout::ThumbnailSize::Small;
    viewer.remember_folder_view();
    assert!(viewer.extras.folders.view(&b).is_none());
    viewer.restore_folder_view(&a);
    assert!(viewer.sort == work::Sort::Name);
    viewer.browse.private = false;
    viewer.folder = Some(a.clone());
    let f = dir.path().join(FILE);
    remember::write(&f, &viewer.extras.folders.folders).unwrap();
    viewer.extras.folders.folders = remember::read(&f).unwrap();
    viewer.restore_folder_view(&a);
    assert!(viewer.sort == work::Sort::Taken && viewer.favourites.covers);
    assert_eq!(viewer.thumbnail_size, layout::ThumbnailSize::Large);
    viewer.toggle_grid();
    let g = viewer.tools.grid.unwrap();
    assert_eq!(g.scale, 1.9);
    assert!(g.groups.stacks && g.groups.period == 2);
}
