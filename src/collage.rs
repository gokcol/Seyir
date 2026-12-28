//! An editable composition. The viewer keeps its current file, picks and edit history.
use super::{
    Latest, PickKind, Picker, PreviewExit, Viewer,
    light_color::{Adjustments, preset_label},
    load_texture,
    panel_ui::{self, ActionButton, Glyph},
};
use crate::{decode, i18n::tr, theme};
use eframe::egui::{
    self, Align2, Color32, FontId, Rect, Sense, StrokeKind, TextureHandle, Ui, Vec2, vec2,
};
use std::{collections::HashMap, path::PathBuf, sync::mpsc};

#[path = "collage_art.rs"]
mod art;
#[path = "collage_background.rs"]
mod background;
#[path = "collage_browser.rs"]
mod browser;
#[path = "collage_design.rs"]
mod design;
#[path = "collage_drop.rs"]
mod drop_files;
#[path = "collage_extras.rs"]
mod extras;
#[path = "collage_finish.rs"]
mod finish;
#[path = "collage_gallery.rs"]
mod gallery;
#[path = "collage_text_handles.rs"]
mod handles;
#[path = "collage_photos.rs"]
mod photos;
#[path = "collage_presets.rs"]
mod presets;
#[path = "collage_project.rs"]
mod project;
#[path = "collage_puzzle.rs"]
mod puzzle;
#[path = "collage_recovery.rs"]
pub(super) mod recovery;
#[path = "collage_render.rs"]
pub(super) mod render;
#[path = "collage_shapes.rs"]
mod shapes;
#[path = "collage_text.rs"]
pub(super) mod text;
use render::{Template, Theme};

pub(super) const DEFAULT_COUNT: usize = 9;
pub(super) const LIMIT: usize = 64;
pub(super) const WALL_LIMIT: usize = 400;
pub(super) const WALL: &str = "Photo Wall";
const RATIOS: [(u32, u32); 8] = [
    (1, 1),
    (4, 5),
    (9, 16),
    (16, 9),
    (3, 2),
    (2, 3),
    (4, 3),
    (3, 4),
];
const OUTPUT_EDGES: [u32; 4] = [1200, 2400, 3600, 6000];
pub(super) const OPEN_PROJECT: &str = "Open Collage Project…";
pub(super) const SAVE_PROJECT: &str = "Save Collage Project…";
pub(super) const CREATE: &str = "Create Collage…";
pub(super) const CHOOSE: &str = "Choose 2–64 photos";
pub(super) const CHOOSE_WALL: &str = "Choose 2–400 photos";

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Photo {
    #[serde(default)]
    style: finish::FrameStyle,
    #[serde(serialize_with = "project::photo_name")]
    path: PathBuf,
    focus: Vec2,
    zoom: f32,
    #[serde(default)]
    text: text::Lettering,
}
impl Photo {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            style: Default::default(),
            focus: Vec2::splat(0.5),
            zoom: 1.,
            text: Default::default(),
        }
    }
}

// Names refer to the built-in palette, never borrowed project data.
type FilterName = &'static str;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Plan {
    #[serde(default)]
    stamp: Option<super::stickers::Stamp>,
    #[serde(default)]
    wall: bool,
    #[serde(default)]
    design: Option<design::Design>,
    photos: Vec<Photo>,
    // A targeted drop can leave gaps. Keep photo order dense for the sidebar,
    // history, and project assets, with only the vacant frame numbers stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    empty_frames: Vec<usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    vacant: std::collections::BTreeMap<usize, presets::Framing>,
    template: Template,
    theme: Theme,
    background: [u8; 3],
    #[serde(default)]
    backdrop: background::Background,
    spacing: u32,
    margin: u32,
    corners: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    canvas: Option<[u32; 2]>,
    ratio: (u32, u32),
    long_edge: u32,
    #[serde(deserialize_with = "project::read_filter")]
    filter: Option<FilterName>,
    strength: i32,
    title: String,
}
impl Default for Plan {
    fn default() -> Self {
        let theme = Theme::White;
        Self {
            stamp: None,
            wall: false,
            design: None,
            photos: vec![],
            empty_frames: vec![],
            vacant: Default::default(),
            template: Template::Grid,
            theme,
            background: theme.palette().0,
            backdrop: Default::default(),
            spacing: theme.palette().2,
            margin: theme.palette().2,
            corners: 0,
            canvas: None,
            ratio: (1, 1),
            long_edge: 2400,
            filter: None,
            strength: 100,
            title: String::new(),
        }
    }
}
impl Plan {
    fn limit(&self) -> usize {
        if self.wall { WALL_LIMIT } else { LIMIT }
    }

    fn edges(&self) -> &'static [u32] {
        if self.wall {
            &OUTPUT_EDGES
        } else {
            &OUTPUT_EDGES[..3]
        }
    }

    fn mode_name(&self) -> &'static str {
        if self.wall { WALL } else { "Collage" }
    }

    fn choose_hint(&self) -> &'static str {
        if self.wall { CHOOSE_WALL } else { CHOOSE }
    }

    fn overflow(&self) -> String {
        tr(if self.wall {
            "Only the first 400 photos were added."
        } else {
            "Only the first 64 photos were added."
        })
        .into()
    }

    fn set_wall(&mut self, wall: bool) {
        if self.wall == wall || (!wall && self.photos.len() > LIMIT) {
            return;
        }
        self.wall = wall;
        if wall {
            self.template = Template::Grid;
            self.long_edge = 6000;
        } else {
            self.long_edge = self.long_edge.min(3600);
            if self.frame_count() > LIMIT {
                self.clear_gaps();
            }
            if self.design.as_ref().is_some_and(|d| !d.fits_collage()) {
                self.design = None;
            }
        }
    }

    fn look(&self) -> Adjustments {
        Adjustments::filters()
            .into_iter()
            .chain(Adjustments::presets())
            .find(|(name, _)| Some(*name) == self.filter)
            .map(|(_, v)| v.at_strength(self.strength))
            .unwrap_or_default()
    }

    fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.backdrop = Default::default();
        (self.background, _, self.spacing) = theme.palette();
        self.margin = self.spacing;
    }
    fn add(&mut self, paths: Vec<PathBuf>) -> bool {
        self.add_at(paths, None)
    }
}

#[derive(PartialEq, Clone)]
struct Request {
    paths: Vec<PathBuf>,
    paper: Option<background::Paper>,
    look: Adjustments,
    caption: Option<(String, Theme, [u8; 3])>,
    lettering: Vec<text::Lettering>,
}
impl From<&Plan> for Request {
    fn from(plan: &Plan) -> Self {
        let mut paths: Vec<_> = plan.photos.iter().map(|p| p.path.clone()).collect();
        // Reordering and reframing are texture-only operations.
        paths.sort();
        let mut lettering = plan
            .photos
            .iter()
            .filter(|p| p.text.visible())
            .map(|p| p.text.raster_key())
            .collect::<Vec<_>>();
        lettering.sort_unstable();
        lettering.dedup();
        Self {
            lettering,
            paths,
            paper: plan.paper(),
            look: plan.look(),
            caption: (!plan.title.trim().is_empty()).then(|| {
                (
                    plan.title.clone(),
                    plan.theme,
                    background::ink(plan.background),
                )
            }),
        }
    }
}

struct Preview {
    request: Request,
    photos: HashMap<PathBuf, TextureHandle>,
    paper: Option<TextureHandle>,
    colors: Vec<[u8; 3]>,
    caption: Option<TextureHandle>,
    lettering: HashMap<text::Lettering, (TextureHandle, Vec2)>,
    error: Option<String>,
    complete: bool,
}

// Keep each set of decoded thumbnails under roughly eight megapixels, even
// for 400 photos. Buckets avoid decoding everything on each addition.
fn preview_edge(count: usize) -> u32 {
    match count {
        0..=DEFAULT_COUNT => 896,
        10..=25 => 560,
        26..=49 => 400,
        50..=100 => 280,
        101..=196 => 200,
        _ => 140,
    }
}

// The worker retains only reduced originals and one active set of textures.
fn previews(ctx: &egui::Context) -> (Latest<Request>, mpsc::Receiver<Preview>) {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    let mut originals = HashMap::new();
    let mut photos = HashMap::new();
    let mut last = None::<Request>;
    let mut paper = None;
    let mut paper_ink = None;
    let mut colors = Vec::new();
    let mut caption = None;
    let mut lettering = HashMap::new();
    let worker = Latest::cancellable(move |request: Request, cancelled| {
        let count = request.paths.len();
        let edge = preview_edge(count);
        if last
            .as_ref()
            .is_some_and(|old| preview_edge(old.paths.len()) != edge)
        {
            originals.clear();
            photos.clear();
        } else {
            originals.retain(|path, _| request.paths.binary_search(path).is_ok());
            photos.retain(|path, _| request.paths.binary_search(path).is_ok());
        }
        let changing_filter = last.as_ref().is_some_and(|old| old.look != request.look);
        if changing_filter {
            photos.clear();
        }
        let mut error = None;
        for path in &request.paths {
            if cancelled() {
                // Discard unfinished filter results. Keep the reduced originals
                // only when their size still matches the last completed batch.
                if last
                    .as_ref()
                    .is_none_or(|old| preview_edge(old.paths.len()) != edge)
                {
                    originals.clear();
                    photos.clear();
                } else if changing_filter {
                    photos.clear();
                }
                return;
            }
            if photos.contains_key(path) {
                continue;
            }
            let result = originals
                .entry(path.clone())
                .or_insert_with(|| decode::thumbnail(path, edge));
            match result {
                Ok(source) => {
                    let filtered;
                    let pixels = if request.look == Adjustments::default() {
                        &*source
                    } else {
                        filtered = request.look.render(source);
                        &filtered
                    };
                    photos.insert(path.clone(), load_texture(&ctx, "Collage photo", pixels));
                    // Fill the grid as files arrive, but switch filters on all
                    // photos together. Partial results never enable Save As.
                    if !changing_filter
                        && photos.len() < count
                        && (photos.len() == 1 || photos.len().is_multiple_of(count.div_ceil(12)))
                    {
                        if tx
                            .send(Preview {
                                request: request.clone(),
                                photos: photos.clone(),
                                paper: None,
                                colors: Vec::new(),
                                caption: caption.clone(),
                                lettering: lettering.clone(),
                                error: None,
                                complete: false,
                            })
                            .is_err()
                        {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
                Err(e) => error = Some(format!("{} · {e}", super::path_name(path))),
            }
        }
        if last.as_ref().is_none_or(|old| old.paths != request.paths) {
            colors = background::palette(originals.values().filter_map(|v| v.as_ref().ok()));
        }
        let paper_changed = last
            .as_ref()
            .is_none_or(|old| old.paper != request.paper || preview_edge(old.paths.len()) != edge);
        if paper_changed {
            paper_ink = None;
            paper = request.paper.as_ref().and_then(|key| {
                let source = key
                    .photo
                    .as_ref()
                    .and_then(|p| originals.get(p)?.as_ref().ok());
                let pixels = key.texture(source)?;
                paper_ink = Some(background::caption_ink(&pixels));
                Some(load_texture(&ctx, "Collage background", &pixels))
            });
        }
        if paper_changed
            || last
                .as_ref()
                .is_none_or(|old| old.caption != request.caption)
            || caption.is_none()
        {
            caption = None;
            if let Some((title, theme, color)) = &request.caption {
                match render::title_image(title, *theme, paper_ink.unwrap_or(*color)) {
                    Ok(pixels) => {
                        let pixels = if pixels.width() > 1024 {
                            super::scaled(&pixels, 1024)
                        } else {
                            pixels
                        };
                        caption = Some(load_texture(&ctx, "Collage title", &pixels));
                    }
                    Err(e) => error = Some(tr(&e).to_owned()),
                }
            }
        }
        lettering.retain(|key, _| request.lettering.binary_search(key).is_ok());
        for key in &request.lettering {
            if lettering.contains_key(key) {
                continue;
            }
            match key.image() {
                Ok(image) => {
                    let extent = vec2(image.width() as f32, image.height() as f32);
                    let edge = preview_edge(request.lettering.len());
                    let reduced = if image.width().max(image.height()) > edge {
                        super::scaled(&image, edge)
                    } else {
                        image
                    };
                    lettering.insert(
                        key.clone(),
                        (load_texture(&ctx, "Frame text", &reduced), extent),
                    );
                }
                Err(e) => error = Some(tr(&e).to_owned()),
            }
        }
        last = Some(request.clone());
        if tx
            .send(Preview {
                request,
                photos: photos.clone(),
                paper: paper.clone(),
                colors: colors.clone(),
                caption: caption.clone(),
                lettering: lettering.clone(),
                error,
                complete: true,
            })
            .is_ok()
        {
            ctx.request_repaint();
        }
    });
    (worker, rx)
}

struct CanvasLayout {
    paper: Rect,
    slots: Vec<Rect>,
    cutout: Option<shapes::Cutout>,
    pieces: Vec<puzzle::Piece>,
    captions: Vec<handles::Caption>,
}

enum Completed {
    Image(PathBuf),
    Snapshot(tempfile::TempDir, PathBuf),
    Saved(project::Document),
    Opened(Box<project::Opened>),
    Recovered(Box<recovery::Restored>),
}

struct SaveNotice {
    text: String,
    until: std::time::Instant,
}

impl SaveNotice {
    fn new(text: String) -> Self {
        Self {
            text,
            until: std::time::Instant::now() + std::time::Duration::from_secs(3),
        }
    }
}

pub(super) struct Editor {
    browser: browser::Panel,
    plan: Plan,
    baseline: Plan,
    history: gallery::History,
    designer: design::Designer,
    extras: extras::Extras,
    journal: recovery::Journal,
    text_open: bool,
    text_drag: Option<handles::Drag>,
    gallery: bool,
    strip_view: Option<(Template, f32)>,
    worker: Latest<Request>,
    pending: Option<Request>,
    replies: mpsc::Receiver<Preview>,
    preview: Option<Preview>,
    selected: usize,
    selection: photos::Selection,
    focused_slider: Option<egui::Id>,
    reframing: bool,
    dragged: Option<usize>,
    drop_point: Option<egui::Pos2>,
    jpeg: bool,
    document: Option<project::Document>,
    completed_project: Option<PathBuf>,
    // Kept for the lifetime of the undo stack, even after removing photos.
    sources: Option<tempfile::TempDir>,
    open_after_close: Option<PathBuf>,
    task: Option<mpsc::Receiver<Result<Completed, String>>>,
    message: Option<Result<SaveNotice, String>>,
}

#[derive(Default)]
enum Action {
    #[default]
    None,
    Add(Option<usize>),
    BrowseFolder,
    Replace,
    DuplicateDesign,
    ReplaceAll,
    Save,
    Project,
    Update,
    Open,
    Close,
}

impl Editor {
    fn new(ctx: &egui::Context, paths: Vec<PathBuf>) -> Self {
        let (worker, replies) = previews(ctx);
        let mut plan = Plan::default();
        plan.set_wall(paths.len() > LIMIT);
        let all = plan.add(paths);
        let message = (!all).then(|| Err(plan.overflow()));
        Self {
            browser: Default::default(),
            baseline: plan.clone(),
            plan,
            history: Default::default(),
            designer: Default::default(),
            extras: extras::Extras::load(),
            journal: Default::default(),
            text_open: false,
            text_drag: None,
            gallery: false,
            strip_view: None,
            worker,
            pending: None,
            replies,
            preview: None,
            selected: 0,
            selection: Default::default(),
            focused_slider: None,
            reframing: false,
            dragged: None,
            drop_point: None,
            jpeg: false,
            document: None,
            completed_project: None,
            sources: None,
            open_after_close: None,
            task: None,
            message,
        }
    }

    fn sync(&mut self) {
        let request = Request::from(&self.plan);
        if self.pending.as_ref() != Some(&request) {
            self.worker.submit(request.clone());
            self.pending = Some(request);
        }
        for ready in self.replies.try_iter() {
            if self.pending.as_ref() == Some(&ready.request) {
                self.preview = Some(ready);
            }
        }
        if let Some(rx) = &self.task {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("Could not save image".into()),
            };
            self.task = None;
            let saved = match result {
                Ok(Completed::Snapshot(sources, path)) => {
                    self.sources = Some(sources);
                    self.add(vec![path], Some(0));
                    return;
                }
                Ok(Completed::Recovered(r)) => {
                    self.restored(*r);
                    return;
                }
                Ok(Completed::Opened(opened)) => {
                    self.journal.saved(&opened.document.path, &opened.plan);
                    self.plan = opened.plan;
                    self.baseline = self.plan.clone();
                    self.jpeg = opened.document.jpeg;
                    self.completed_project = Some(opened.document.path.clone());
                    self.document = Some(opened.document);
                    self.history = Default::default();
                    self.designer = Default::default();
                    self.text_open = false;
                    self.text_drag = None;
                    self.sources = Some(opened.sources);
                    self.select_one(0);
                    self.strip_view = None;
                    self.gallery = false;
                    self.preview = None;
                    self.message = None;
                    self.sync();
                    return;
                }
                Ok(Completed::Image(path)) => {
                    // A flat export cannot stand in for an updated project.
                    if self.document.is_none() {
                        self.baseline = self.plan.clone();
                    }
                    path
                }
                Ok(Completed::Saved(document)) => {
                    self.journal.saved(&document.path, &self.plan);
                    self.baseline = self.plan.clone();
                    let path = document.path.clone();
                    self.completed_project = Some(path.clone());
                    self.document = Some(document);
                    path
                }
                Err(e) => {
                    self.message = Some(Err(tr(&e).to_owned()));
                    return;
                }
            };
            self.message = Some(Ok(SaveNotice::new(format!(
                "{} · {}",
                tr("Saved"),
                super::path_name(&saved)
            ))));
        }
    }
    pub(super) fn saving(&self) -> bool {
        self.task.is_some()
    }

    pub(super) fn busy(&self) -> bool {
        self.task.is_some()
            || self
                .preview
                .as_ref()
                .is_none_or(|p| !p.complete || Some(&p.request) != self.pending.as_ref())
    }
    fn changed(&self) -> bool {
        self.plan != self.baseline || self.document.as_ref().is_some_and(|d| self.jpeg != d.jpeg)
    }

    fn ready(&self) -> bool {
        self.plan.photos.len() >= 2 && self.plan.frames_match() && self.project_ready()
    }

    fn project_ready(&self) -> bool {
        !self.plan.photos.is_empty()
            && !self.busy()
            && self.preview.as_ref().is_some_and(|p| p.error.is_none())
    }

    pub(super) fn add(&mut self, paths: Vec<PathBuf>, frame: Option<usize>) {
        let previous = self.plan.clone();
        self.place_photos(paths, frame);
        if self.plan != previous {
            self.history.push(previous);
        }
        self.reframing = false;
        self.sync();
    }
    pub(super) fn save(&mut self, ctx: &egui::Context, mut path: PathBuf) {
        if !self.ready() {
            return;
        }
        if path.extension().is_none() {
            path.set_extension(if self.jpeg { "jpg" } else { "png" });
        }
        let plan = self.plan.clone();
        self.start(ctx, move || {
            plan.save(&path).map(|()| Completed::Image(path))
        });
    }

    pub(super) fn save_project(&mut self, ctx: &egui::Context, mut path: PathBuf) {
        if !self.project_ready() {
            return;
        }
        if path.extension().is_none() {
            path.set_extension("seyir");
        }
        let expected = self
            .document
            .as_ref()
            .filter(|d| d.path == path)
            .map(|d| d.revision.clone());
        let plan = self.plan.clone();
        let jpeg = self.jpeg;
        self.start(ctx, move || {
            project::save(path, plan, jpeg, expected).map(Completed::Saved)
        });
    }

    fn load_project(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start(ctx, move || {
            project::open(path).map(Box::new).map(Completed::Opened)
        });
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Result<Completed, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        self.message = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn texture(&self, i: usize) -> Option<&TextureHandle> {
        self.preview
            .as_ref()?
            .photos
            .get(&self.plan.photos.get(i)?.path)
    }

    fn paint(&self, ui: &Ui, template: Template, bounds: Rect) -> CanvasLayout {
        let mut scene = self.plan.scene(template);
        let size = self.plan.size();
        let scale = (bounds.size() / size).min_elem();
        let paper = Rect::from_center_size(bounds.center(), size * scale);
        let map =
            |r: Rect| Rect::from_min_size(paper.min + r.min.to_vec2() * scale, r.size() * scale);
        let fill = |rect, color: [u8; 3]| {
            ui.painter()
                .rect_filled(rect, 0, Color32::from_rgb(color[0], color[1], color[2]));
        };
        if let Some(texture) = self.backdrop_texture() {
            egui::Image::new(texture).paint_at(ui, paper);
        } else {
            fill(paper, self.plan.background);
        }
        for oval in &scene.art {
            oval.paint(ui.painter(), paper.min, scale);
        }
        for (r, color) in scene.mats {
            fill(map(r), color);
        }
        let slots: Vec<_> = scene.slots.into_iter().map(map).collect();
        for (i, &rect) in slots.iter().enumerate() {
            let index = self.plan.photo_index(i);
            let photo = index.map(|idx| &self.plan.photos[idx]);
            let loaded = index.and_then(|idx| self.texture(idx).zip(photo));
            let corners = self.rounding(template, rect);
            if let Some(piece) = scene.puzzle.get_mut(i) {
                piece.project(paper.min, scale);
                let texture =
                    loaded.map(|(t, photo)| (t.id(), photo.uv(t.size_vec2(), piece.bounds.size())));
                let shade = if texture.is_some() {
                    Color32::WHITE
                } else {
                    ui.visuals().selection.bg_fill
                };
                let [r, g, b] = self.plan.background;
                piece.paint(ui.painter(), texture, shade, Color32::from_rgb(r, g, b));
                continue;
            }
            let style = photo.map(|p| p.style).unwrap_or_default();
            let painter = ui.painter().with_clip_rect(paper);
            style.paint_shadow(&painter, rect, corners, template.tilted().then_some(i));
            if template.tilted() {
                shapes::paint_print(ui.painter(), rect, i);
                let angle = shapes::tilt(i);
                if let Some((texture, photo)) = loaded {
                    egui::Image::new(texture)
                        .uv(photo.uv(texture.size_vec2(), rect.size()))
                        .rotate(angle, Vec2::splat(0.5))
                        .paint_at(ui, rect);
                } else {
                    ui.painter().add(egui::Shape::convex_polygon(
                        shapes::outline(rect, i, false),
                        ui.visuals().selection.bg_fill,
                        egui::Stroke::NONE,
                    ));
                }
                style.paint_border(&painter, rect, corners, Some(i));
                continue;
            }
            if let Some((texture, photo)) = loaded {
                let uv = photo.uv(texture.size_vec2(), rect.size());
                if corners == egui::CornerRadius::ZERO {
                    ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
                } else {
                    egui::Image::new(texture)
                        .uv(uv)
                        .corner_radius(corners)
                        .paint_at(ui, rect);
                }
            } else {
                let color = ui.visuals().selection.stroke.color;
                ui.painter()
                    .rect_filled(rect, corners, color.gamma_multiply(0.2));
                if rect.size().min_elem() > 42. {
                    let icon = if photo.is_none() {
                        Glyph::Image
                    } else {
                        Glyph::Refresh
                    };
                    panel_ui::glyph(
                        ui,
                        Rect::from_center_size(rect.center(), Vec2::splat(26.)),
                        icon,
                        color,
                    );
                }
            }
            style.paint_border(&painter, rect, corners, None);
        }
        let cutout = scene.cutout.map(|c| shapes::Cutout {
            area: map(c.area),
            ..c
        });
        let mut captions = Vec::new();
        if let Some(preview) = self.preview.as_ref().filter(|p| !p.lettering.is_empty()) {
            for (i, slot) in slots.iter().enumerate() {
                let Some(index) = self.plan.photo_index(i) else {
                    continue;
                };
                let photo = &self.plan.photos[index];
                if !photo.text.visible() {
                    continue;
                }
                let Some((texture, extent)) = preview.lettering.get(&photo.text.raster_key())
                else {
                    continue;
                };
                let area = text::area(*slot, template, self.plan.corners, cutout);
                let tilt = if template.tilted() {
                    shapes::tilt(i)
                } else {
                    0.
                };
                let caption =
                    handles::Caption::new(index, area, *extent, &photo.text, tilt, slot.center());
                caption.paint(ui, texture);
                captions.push(caption);
            }
        }
        for item in &scene.foreground {
            item.paint(ui.painter(), paper.min, scale);
        }
        if let (Some(area), Some(texture)) = (
            scene.footer,
            self.preview.as_ref().and_then(|p| p.caption.as_ref()),
        ) {
            let area = map(area);
            let size = texture.size_vec2();
            let r = Rect::from_center_size(area.center(), size * (area.size() / size).min_elem());
            egui::Image::new(texture).paint_at(ui, r);
        }
        if let Some(stamp) = &self.plan.stamp {
            stamp.paint(ui, paper);
        }
        CanvasLayout {
            paper,
            slots,
            cutout,
            pieces: scene.puzzle,
            captions,
        }
    }

    fn paint_mask(&self, ui: &Ui, paper: Rect, cutout: Option<shapes::Cutout>) {
        if let Some(mask) = cutout {
            let [r, g, b] = self.plan.background;
            mask.paint(
                ui.painter(),
                Color32::from_rgb(r, g, b),
                paper,
                self.backdrop_texture().map(TextureHandle::id),
            );
        }
    }

    fn canvas(&mut self, ui: &mut Ui, bounds: Rect, action: &mut Action) {
        let accent = ui.visuals().selection.stroke.color;
        let (pointer, press, down, mods) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_down(),
                i.modifiers,
            )
        });
        // Update before painting so the selected text and its handles track
        // the pointer in the same frame, including a final move on release.
        if ui.is_enabled()
            && let (Some(drag), Some(pos)) = (self.text_drag, pointer)
            && let Some(photo) = self.plan.photos.get_mut(drag.caption.index)
        {
            drag.update(&mut photo.text, pos, !mods.alt);
        }
        let CanvasLayout {
            paper,
            slots,
            cutout,
            pieces,
            captions,
        } = self.paint(ui, self.plan.template, bounds.shrink(8.));
        let tilted = self.plan.template.tilted();
        let frame_at = |p: egui::Pos2| {
            if cutout.is_some_and(|m| !m.contains(p)) {
                return None;
            }
            if !pieces.is_empty() {
                return pieces.iter().position(|piece| piece.contains(p));
            }
            slots.iter().enumerate().position(|(i, r)| {
                let local = if tilted {
                    r.center() + egui::emath::Rot2::from_angle(-shapes::tilt(i)) * (p - r.center())
                } else {
                    p
                };
                r.contains(local)
            })
        };
        let internal = self.browser.drag.is_some();
        let file_drag = ui.is_enabled()
            && (internal
                || ui
                    .input(|i| !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty()));
        if !file_drag && self.plan.template == Template::Custom && self.designer.editing {
            self.design_canvas(ui, &slots);
            return;
        }
        // Keep the canvas registered even on the drop frame so an immediate
        // second gesture can grab the photo that just landed.
        let response = ui.interact(
            bounds,
            ui.id().with("collage-canvas"),
            Sense::click_and_drag(),
        );
        let drop_target = if file_drag {
            self.drop_point
                .filter(|_| !internal)
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
                .and_then(frame_at)
        } else {
            None
        };
        if let Some(frame) = drop_target
            && ui.ctx().current_pass_index() == 0
            && ui.input(|i| {
                if internal {
                    i.pointer.primary_released()
                } else {
                    !i.raw.dropped_files.is_empty()
                }
            })
        {
            if let Some(paths) = self.browser.drag.take() {
                self.drop_browser_photos(frame, paths);
            } else {
                let files = ui.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect()
                });
                self.drop_photos(frame, files);
            }
            ui.ctx().request_repaint();
            self.paint_mask(ui, paper, cutout);
            return;
        }
        let selected = self.selected;
        let edit_text = self.text_open && !self.reframing && !self.multiple();
        let can_hit_text =
            !self.reframing && !self.multiple() && mods.is_none() && self.dragged.is_none();
        let caption_at = |p| {
            if !can_hit_text {
                return None;
            }
            let hit = |c: &handles::Caption| {
                c.hit(p, bounds, edit_text && c.index == selected)
                    .map(|part| (*c, part))
            };
            // Check the active controls before any neighbouring text.
            captions
                .iter()
                .find(|c| c.index == selected)
                .and_then(hit)
                .or_else(|| captions.iter().find_map(hit))
        };
        let hovered = response.hover_pos();
        let over_caption = hovered.and_then(caption_at);
        let drag_start = response.drag_started_by(egui::PointerButton::Primary);
        if (drag_start || response.clicked())
            && let Some(start) = press.or(pointer)
        {
            if let Some((caption, part)) = caption_at(start) {
                self.select_one(caption.index);
                self.text_open = true;
                if drag_start {
                    let drag = handles::Drag {
                        caption,
                        part,
                        start,
                    };
                    drag.update(
                        &mut self.plan.photos[caption.index].text,
                        pointer.unwrap_or(start),
                        !mods.alt,
                    );
                    self.text_drag = Some(drag);
                }
                ui.ctx().request_repaint();
            } else if let Some(frame) = frame_at(start) {
                match self.plan.photo_index(frame) {
                    None if response.clicked() => *action = Action::Add(Some(frame)),
                    None => (),
                    Some(i) if drag_start => {
                        let pan = self.selected == i && self.reframing;
                        self.select_one(i);
                        self.reframing = pan;
                        self.dragged = Some(i);
                    }
                    Some(i) => self.photo_click(i, &response),
                }
            }
        }
        let target = pointer.and_then(frame_at);
        if let Some(drag) = self.text_drag {
            if !down || !ui.is_enabled() {
                self.text_drag = None;
            }
            ui.ctx().set_cursor_icon(drag.caption.cursor(drag.part));
        } else if let Some(i) = self.dragged {
            if self.reframing
                && response.dragged()
                && let Some(tex) = self.texture(i)
            {
                let size = tex.size_vec2();
                let slot = self.plan.frame_of(i);
                let frame = pieces.get(slot).map_or(slots[slot], |p| p.bounds);
                let mut delta = response.drag_delta();
                if tilted {
                    delta = egui::emath::Rot2::from_angle(-shapes::tilt(slot)) * delta;
                }
                self.plan.photos[i].pan(size, frame.size(), delta);
            }
            if !down {
                if !self.reframing
                    && response.drag_stopped()
                    && let Some(frame) = target
                {
                    self.selected = if let Some(j) = self.plan.photo_index(frame) {
                        self.plan.photos.swap(i, j);
                        j
                    } else {
                        self.plan.move_to_empty(i, frame)
                    };
                }
                self.dragged = None;
            }
        } else if let Some((caption, part)) = over_caption {
            ui.ctx().set_cursor_icon(caption.cursor(part));
        } else if let Some(frame) = hovered.and_then(frame_at) {
            if let Some(i) = self.plan.photo_index(frame) {
                let photo = &self.plan.photos[i];
                response
                    .on_hover_cursor(if self.reframing && self.selected == i {
                        egui::CursorIcon::Move
                    } else {
                        egui::CursorIcon::Grab
                    })
                    .on_hover_text(super::path_name(&photo.path));
            } else {
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tr("Add photos…"));
            }
        }
        let hover = if file_drag {
            drop_target
        } else if let Some(drag) = self.text_drag {
            Some(self.plan.frame_of(drag.caption.index))
        } else if let Some((caption, _)) = over_caption {
            Some(self.plan.frame_of(caption.index))
        } else if self.dragged.is_some() {
            target
        } else {
            hovered.and_then(frame_at)
        };
        for (i, rect) in slots.iter().copied().enumerate() {
            if hover != Some(i)
                && (file_drag || !self.plan.photo_index(i).is_some_and(|idx| self.marked(idx)))
            {
                continue;
            }
            if let Some(piece) = pieces.get(i) {
                ui.painter().add(egui::Shape::closed_line(
                    piece.points.clone(),
                    egui::Stroke::new(2_f32, accent),
                ));
            } else if tilted {
                ui.painter().add(egui::Shape::closed_line(
                    shapes::outline(rect, i, false),
                    egui::Stroke::new(2_f32, accent),
                ));
            } else {
                let corners = self.rounding(self.plan.template, rect);
                ui.painter()
                    .rect_stroke(rect, corners, (3., Color32::WHITE), StrokeKind::Inside);
                ui.painter().rect_stroke(
                    rect.shrink(1.),
                    corners,
                    (2., accent),
                    StrokeKind::Inside,
                );
            }
        }
        self.paint_mask(ui, paper, cutout);
        if self.dragged.is_none() && !self.reframing && !self.multiple() {
            for caption in captions {
                let active = self.text_open && self.selected == caption.index;
                if active || over_caption.is_some_and(|(c, _)| c.index == caption.index) {
                    if active {
                        if let Some(delta) = self.extras.nudge.take() {
                            caption.nudge(&mut self.plan.photos[self.selected].text, delta);
                            ui.ctx().request_repaint();
                        }
                        if matches!(
                            self.text_drag,
                            Some(handles::Drag {
                                part: handles::Part::Move,
                                ..
                            })
                        ) && !mods.alt
                        {
                            caption.guides(ui);
                        }
                    }
                    caption.outline(ui, bounds, active);
                }
            }
        }
        if !self.reframing
            && let (Some(i), Some(pos)) = (self.dragged, pointer)
            && let Some(tex) = self.texture(i)
        {
            let size = tex.size_vec2();
            let rect = Rect::from_center_size(pos, size * (80. / size.max_elem()));
            ui.painter().rect_filled(rect.expand(3.), 6, Color32::WHITE);
            egui::Image::new(tex).corner_radius(4).paint_at(ui, rect);
        }
    }
    fn settings(&mut self, ui: &mut Ui, was_reframing: bool, action: &mut Action) {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        self.focused_slider = None;
        if self.plan.template == Template::Custom {
            self.design_controls(ui);
            if self.designer.editing {
                return;
            }
        }
        self.personal_designs(ui);
        self.photo_controls(ui, action);
        if self.reframing {
            let photo = &mut self.plan.photos[self.selected];
            let zoom = ui.horizontal(|ui| {
                ui.label(tr("Zoom"));
                let width = (ui.available_width() - 44.).max(40.);
                let slider = theme::adjustment_slider(
                    ui,
                    egui::Slider::new(&mut photo.zoom, 1.0..=4.0).show_value(false),
                    width,
                );
                if theme::repeat_click(ui, &slider) {
                    photo.zoom = 1.;
                    photo.focus = Vec2::splat(0.5);
                }
                if slider.has_focus() {
                    self.focused_slider = Some(slider.id);
                }
                if ui
                    .add(ActionButton::new(Glyph::Refresh, "Reset").compact(true))
                    .on_hover_text(tr("Reset"))
                    .clicked()
                {
                    photo.zoom = 1.;
                    photo.focus = Vec2::splat(0.5);
                }
            });
            if !was_reframing {
                zoom.response.scroll_to_me(Some(egui::Align::BOTTOM));
            }
        }
        if !self.plan.photos.is_empty() {
            self.arrangement_controls(ui, action);
            self.text_controls(ui);
            if self.plan.template != Template::Puzzle && self.selected < self.plan.photos.len() {
                ui.collapsing(tr("Frame style"), |ui| self.frame_controls(ui));
            }
            ui.collapsing(tr("Watermark"), |ui| {
                super::stickers::controls(ui, &mut self.plan.stamp)
            });
            ui.separator();
        }
        ui.horizontal(|ui| {
            ui.strong(tr("Aspect ratio"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (w, h) = self.plan.ratio;
                egui::ComboBox::from_id_salt("collage-ratio")
                    .width(74.)
                    .selected_text(if self.plan.canvas.is_some() {
                        tr("Custom").to_string()
                    } else {
                        format!("{w}:{h}")
                    })
                    .show_ui(ui, |ui| {
                        for (w, h) in RATIOS {
                            if ui
                                .selectable_value(&mut self.plan.ratio, (w, h), format!("{w}:{h}"))
                                .clicked()
                            {
                                self.plan.canvas = None;
                            }
                        }
                    });
            });
        });
        self.custom_size(ui);
        ui.add(
            egui::TextEdit::singleline(&mut self.plan.title)
                .hint_text(tr("Title"))
                .char_limit(48)
                .desired_width(f32::INFINITY),
        );
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(tr("Theme"));
            ui.weak(tr(self.plan.theme.label()));
        });
        for row in Theme::ALL.chunks(3) {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
                for &t in row {
                    let (rect, r) = ui.allocate_exact_size(vec2(width, 26.), Sense::click());
                    let (base, accent, _) = t.palette();
                    let swatch = rect.shrink(3.);
                    ui.painter().rect_filled(
                        swatch,
                        6,
                        Color32::from_rgb(base[0], base[1], base[2]),
                    );
                    ui.painter().circle_filled(
                        swatch.center() + vec2(7., 0.),
                        5.,
                        Color32::from_rgb(accent[0], accent[1], accent[2]),
                    );
                    if t == Theme::Space {
                        ui.painter().line_segment(
                            [
                                swatch.center() + vec2(-2., 3.),
                                swatch.center() + vec2(16., -3.),
                            ],
                            (1.4, Color32::LIGHT_YELLOW),
                        );
                        for offset in [vec2(-14., -3.), vec2(-9., 4.)] {
                            ui.painter().circle_filled(
                                swatch.center() + offset,
                                1.2,
                                Color32::WHITE,
                            );
                        }
                    }
                    let selected = t == self.plan.theme;
                    if selected || r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(
                            rect,
                            8,
                            (1.5, ui.visuals().selection.stroke.color),
                            StrokeKind::Inside,
                        );
                    } else {
                        ui.painter().rect_stroke(
                            swatch,
                            6,
                            ui.visuals().window_stroke,
                            StrokeKind::Inside,
                        );
                    }
                    let label = tr(t.label());
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            label,
                        )
                    });
                    if r.on_hover_text(label).clicked() {
                        self.plan.set_theme(t);
                    }
                }
            });
        }
        self.background_controls(ui);
        for (label, value, max) in [
            ("Spacing", &mut self.plan.spacing, 42),
            ("Margin", &mut self.plan.margin, 80),
            ("Corners", &mut self.plan.corners, 50),
        ] {
            if label == "Corners"
                && matches!(
                    self.plan.template,
                    Template::Circles
                        | Template::Scattered
                        | Template::Daisy
                        | Template::Galaxy
                        | Template::Clothesline
                        | Template::Magnets
                        | Template::Puzzle
                )
            {
                continue;
            }
            ui.horizontal(|ui| {
                let text = tr(label);
                let label = ui
                    .add_sized(vec2(68., 18.), egui::Label::new(text).truncate())
                    .on_hover_text(text);
                let width = (ui.available_width() - 6.).max(45.);
                let slider = theme::adjustment_slider(
                    ui,
                    egui::Slider::new(value, 0..=max).show_value(false),
                    width,
                )
                .labelled_by(label.id);
                if theme::repeat_click(ui, &slider) {
                    *value = if max == 50 {
                        0
                    } else {
                        self.plan.theme.palette().2
                    };
                }
                if slider.has_focus() {
                    self.focused_slider = Some(slider.id);
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(tr("Filter"));
            egui::ComboBox::from_id_salt("collage-look")
                .selected_text(preset_label(self.plan.filter.unwrap_or("Original")))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.plan.filter, None, tr("Original"));
                    for (name, _) in Adjustments::filters()
                        .into_iter()
                        .chain(Adjustments::presets())
                    {
                        ui.selectable_value(&mut self.plan.filter, Some(name), preset_label(name));
                    }
                });
        });
        if self.plan.filter.is_some() {
            ui.label(tr("Strength"));
            let slider = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut self.plan.strength, 0..=100).suffix("%"),
                ui.available_width() - 62.,
            );
            if theme::repeat_click(ui, &slider) {
                self.plan.strength = 100;
            }
            if slider.has_focus() {
                self.focused_slider = Some(slider.id);
            }
        }
        ui.separator();
        if ui
            .add_enabled(
                !self.plan.photos.is_empty(),
                ActionButton::row(Glyph::Copy, tr("Duplicate design…")),
            )
            .clicked()
        {
            *action = Action::DuplicateDesign;
        }
    }

    #[cfg(test)]
    fn show(&mut self, ctx: &egui::Context, picker: bool, confirming: bool) -> Action {
        self.show_with_browser(ctx, picker, confirming, None)
    }

    fn show_with_browser(
        &mut self,
        ctx: &egui::Context,
        picker: bool,
        confirming: bool,
        viewer: Option<&mut Viewer>,
    ) -> Action {
        self.sync();
        let room = ctx.content_rect().size() - Vec2::splat(54.);
        let browse = viewer.is_some() && self.browser.open;
        let split = browse && room.x >= 950.;
        let size = room.min(vec2(if split { 1235. } else { 990. }, 690.));
        let controls = if size.x < 735. { 208. } else { 235. };
        let height = size.y - 98.;
        let mut action = Action::None;
        let locked = picker || self.task.is_some() || confirming;
        if locked || !browse || !ctx.input(|i| i.focused) {
            self.browser.drag = None;
        }
        let before = self.plan.clone();
        let mut replay = false;
        let keyboard =
            !locked && !egui::Popup::is_any_open(ctx) && !super::native_menu::text_focused(ctx);
        if keyboard {
            if !self.browser.handles_keys(ctx) && !self.queue_nudge(ctx) {
                self.photo_keys(ctx);
            }
            ctx.input_mut(|i| {
                let cmd = egui::Modifiers::COMMAND;
                if i.consume_key(cmd, egui::Key::O) {
                    action = Action::Open;
                } else if self.project_ready() {
                    if i.consume_key(cmd | egui::Modifiers::SHIFT, egui::Key::S) {
                        action = Action::Project;
                    } else if i.consume_key(cmd, egui::Key::S) {
                        action = Action::Update;
                    }
                }
            });
        }
        let escape =
            keyboard && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape {
            if self.browser.drag.take().is_some() {
                ctx.request_repaint();
            } else if self.gallery {
                self.gallery = false;
            } else if self.plan.template == Template::Custom && self.designer.editing {
                self.designer.editing = false;
            } else if self.text_open {
                self.text_open = false;
            } else if self.reframing {
                self.reframing = false;
            } else if self.multiple() {
                self.select_one(self.selected);
            } else {
                action = Action::Close;
            }
        }
        egui::Modal::new("create-collage".into())
            .frame(theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.spacing_mut().item_spacing = vec2(8., 6.);
                if locked {
                    ui.disable();
                }
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(24.), Sense::hover());
                    panel_ui::glyph(
                        ui,
                        icon,
                        Glyph::Collage,
                        ui.visuals().selection.stroke.color,
                    );
                    let heading = egui::ComboBox::from_id_salt("collage-mode")
                        .selected_text(egui::RichText::new(tr(self.plan.mode_name())).strong())
                        .width(112.)
                        .show_ui(ui, |ui| {
                            for (wall, label, limit) in
                                [(false, "Collage", LIMIT), (true, WALL, WALL_LIMIT)]
                            {
                                let option = egui::Button::selectable(
                                    self.plan.wall == wall,
                                    format!("{} · {limit}", tr(label)),
                                );
                                if ui
                                    .add_enabled(self.plan.photos.len() <= limit, option)
                                    .clicked()
                                {
                                    self.plan.set_wall(wall);
                                    self.message = None;
                                    ui.close();
                                }
                            }
                        })
                        .response;
                    if let Some(doc) = &self.document {
                        heading.on_hover_text(doc.path.display().to_string());
                        if self.changed() {
                            ui.colored_label(ui.visuals().selection.stroke.color, "●")
                                .on_hover_text(tr("Unsaved changes"));
                        }
                    }
                    ui.weak(format!(
                        "{} / {}",
                        self.plan.photos.len(),
                        self.plan.limit()
                    ));
                    ui.separator();
                    replay = self.history_controls(ui, locked);
                    // Keep the header hit targets fixed while previews finish.
                    ui.add_visible(self.busy(), egui::Spinner::new());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Close, "Close").compact(true))
                            .on_hover_text(tr("Close"))
                            .clicked()
                        {
                            action = Action::Close;
                        }
                        let save = ActionButton::new(Glyph::Save, SAVE_PROJECT);
                        let open = ActionButton::new(Glyph::Folder, OPEN_PROJECT);
                        let add = ActionButton::new(Glyph::Image, "Add photos…")
                            .active(self.plan.photos.is_empty());
                        let browser =
                            ActionButton::new(Glyph::List, "Folder browser").toggle(browse);
                        let browser = browser.compact(
                            ui.available_width() < browser.width(ui) + add.width(ui) + 105.,
                        );
                        let width = ui.available_width()
                            - 16.
                            - if viewer.is_some() {
                                browser.width(ui) + 8.
                            } else {
                                0.
                            };
                        let save = save.compact(width < save.width(ui) + add.width(ui) + 32.);
                        let add = add.compact(width < save.width(ui) + add.width(ui) + 32.);
                        let open =
                            open.compact(width < save.width(ui) + add.width(ui) + open.width(ui));
                        if ui
                            .add_enabled(self.project_ready(), save)
                            .on_hover_text(tr(
                                "Includes full-resolution photos and their metadata.",
                            ))
                            .clicked()
                        {
                            action = Action::Project;
                        }
                        if ui.add(open).clicked() {
                            action = Action::Open;
                        }
                        if ui
                            .add_enabled(self.plan.photos.len() < self.plan.limit(), add)
                            .clicked()
                        {
                            action = Action::Add(None);
                        }
                        if viewer.is_some()
                            && ui
                                .add(browser)
                                .on_hover_text(tr(if browse {
                                    "Hide Folder Browser"
                                } else {
                                    "Show Folder Browser"
                                }))
                                .clicked()
                        {
                            self.browser.open = !browse;
                            self.gallery = false;
                            ctx.request_repaint();
                        }
                    });
                });
                ui.separator();
                let (area, _) = ui.allocate_exact_size(vec2(size.x, height), Sense::hover());
                let mut left = area;
                left.max.x -= controls + 16.;
                let rail = Rect::from_min_size(
                    area.right_top() - vec2(controls, 0.),
                    vec2(controls, height),
                );
                if browse && let Some(viewer) = viewer {
                    let source = if split {
                        let width = 229.;
                        left.min.x += width + 16.;
                        Rect::from_min_size(area.min, vec2(width, height))
                    } else {
                        rail
                    };
                    if let Some(paths) = self.browser.show(
                        ui,
                        source,
                        viewer,
                        &mut action,
                        self.plan.photos.len() < self.plan.limit(),
                    ) {
                        let target = (self.plan.photos.is_empty() && paths.len() == 1).then_some(0);
                        self.place_photos(paths, target);
                        self.gallery = false;
                    }
                    if self.browser.drag.is_some() {
                        self.gallery = false;
                    }
                }
                let was_reframing = self.reframing;
                if self.gallery {
                    self.templates(ui, left);
                } else {
                    let mut canvas = left;
                    canvas.max.y -= 85.;
                    let surface = ui
                        .visuals()
                        .window_fill
                        .lerp_to_gamma(ui.visuals().text_color(), 0.09);
                    ui.painter().rect_filled(canvas, 10, surface);
                    self.canvas(ui, canvas, &mut action);
                    left.min.y = canvas.bottom() + 9.;
                    self.templates(ui, left);
                }
                if !browse || split {
                    let mut sidebar = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("collage-options")
                            .max_rect(rail),
                    );
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(&mut sidebar, |ui| {
                            ui.set_width(controls - 12.);
                            self.settings(ui, was_reframing, &mut action);
                        });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 340.).max(100.);
                    let error = self
                        .preview
                        .as_ref()
                        .and_then(|p| p.error.as_deref())
                        .or_else(|| self.message.as_ref()?.as_ref().err().map(String::as_str));
                    let hint = if browse && !self.gallery && !self.reframing && !self.text_open {
                        "Drag photos to a frame or select photos and choose Add to Collage."
                    } else if self.plan.photos.len() < 2 {
                        self.plan.choose_hint()
                    } else if !self.plan.frames_match() {
                        "Match frames to photos before export."
                    } else if self.gallery {
                        "Choose a template"
                    } else if self.reframing {
                        "Drag to reposition."
                    } else if self.text_open && !self.multiple() {
                        "Drag text to move. Drag a corner to resize or the round handle to rotate."
                    } else {
                        "Drag to swap. Double-click to reframe."
                    };
                    let label = if let Some(e) = error {
                        egui::RichText::new(e).color(ui.visuals().error_fg_color)
                    } else if let Some(Ok(notice)) = &self.message
                        && let Some(left) = notice
                            .until
                            .checked_duration_since(std::time::Instant::now())
                    {
                        ui.ctx().request_repaint_after(left);
                        egui::RichText::new(&notice.text)
                    } else {
                        egui::RichText::new(tr(hint)).weak()
                    };
                    let tip = label.text().to_owned();
                    ui.allocate_ui(vec2(w, 30.), |ui| {
                        ui.add(egui::Label::new(label).truncate())
                            .on_hover_text(tip);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                self.ready(),
                                ActionButton::new(Glyph::Export, "Save As…").active(true),
                            )
                            .clicked()
                        {
                            action = Action::Save;
                        }
                        egui::ComboBox::from_id_salt("collage-format")
                            .width(65.)
                            .selected_text(if self.jpeg { "JPEG" } else { "PNG" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.jpeg, false, "PNG");
                                ui.selectable_value(&mut self.jpeg, true, "JPEG");
                            });
                        let (w, h) = self.plan.ratio;
                        let dimensions = |edge: u32| {
                            let scale = edge / w.max(h);
                            format!("{} × {}", w * scale, h * scale)
                        };
                        egui::ComboBox::from_id_salt("collage-size")
                            .width(120.)
                            .selected_text(self.plan.canvas.map_or_else(
                                || dimensions(self.plan.long_edge),
                                |[w, h]| format!("{w} × {h}"),
                            ))
                            .show_ui(ui, |ui| {
                                self.output_presets(ui);
                                ui.separator();
                                for &edge in self.plan.edges() {
                                    if ui
                                        .selectable_label(
                                            self.plan.canvas.is_none()
                                                && self.plan.long_edge == edge,
                                            dimensions(edge),
                                        )
                                        .clicked()
                                    {
                                        self.plan.canvas = None;
                                        self.plan.long_edge = edge;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(tr("Output size"));
                    });
                });
            });
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.browser.drag = None;
        }
        if !replay {
            if before != self.plan && matches!(self.message, Some(Ok(_))) {
                self.message = None;
            }
            self.history.record(ctx, before, &self.plan);
        }
        self.sync();
        action
    }
}

impl Viewer {
    // A checked set in Picks takes precedence over a multi-file open.
    // Use the current list so removed or filtered files stay out of the project.
    fn collage_selection(&self) -> Vec<PathBuf> {
        if !self.browse.scope.all_picks
            && self.browse.scope.selection.is_none()
            && !self.browse.panel_selection.indices.is_empty()
        {
            super::browser_rows::photos(&self.entries, &self.browse.panel_selection, None)
        } else if self.browse.scope.all_picks {
            self.browse
                .panel_selection
                .indices
                .iter()
                .filter_map(|&i| self.entries.get(i))
                .filter(|e| !e.directory && self.browse.picks.contains(&e.path))
                .map(|e| e.path.clone())
                .collect()
        } else if self.browse.scope.selection.is_some() {
            self.entries
                .iter()
                .filter(|e| !e.directory)
                .map(|e| e.path.clone())
                .collect()
        } else {
            Vec::new()
        }
    }

    pub(super) fn collage_menu(&mut self, ui: &mut Ui) {
        use crate::chrome::{Icon, menu_item, submenu_enabled};
        let available = self.slideshow.is_none() && !self.image_dialog_open();
        submenu_enabled(ui, Icon::Collage, "Collage", available, |ui| {
            ui.set_min_width(200.);
            if menu_item(ui, Icon::Collage, CREATE, true, "") {
                self.collage_from(ui.ctx(), Vec::new());
            }
            if menu_item(
                ui,
                Icon::Picks,
                "Create from Picks…",
                self.browse.has_picks,
                "",
            ) {
                self.collage_from_picks(ui.ctx());
            }
            let count = if !self.browse.scope.all_picks && self.browse.scope.selection.is_some() {
                self.entries.len()
            } else {
                self.browse.panel_selection.indices.len()
            };
            let selected = (2..=WALL_LIMIT).contains(&count);
            if menu_item(ui, Icon::OpenImage, "Create from Selection…", selected, "") {
                self.collage_from(ui.ctx(), self.collage_selection());
            }
            if menu_item(ui, Icon::Collage, WALL, true, "") {
                let paths = if selected {
                    self.collage_selection()
                } else {
                    Vec::new()
                };
                self.start_collage(ui.ctx(), paths, true);
            }
            ui.separator();
            if menu_item(ui, Icon::File, OPEN_PROJECT, true, "") {
                self.pick(PickKind::CollageOpen);
            }
            if !self.browse.private {
                self.recent_projects_menu(ui);
            }
            if self.extras.draft.is_some()
                && !self.browse.private
                && menu_item(
                    ui,
                    Icon::Undo,
                    "Recover collage",
                    self.slideshow.is_none(),
                    "",
                )
            {
                self.recover_collage(ui.ctx());
            }
        });
    }

    fn clear_recent_projects(&mut self) {
        if let Err(error) = self.recent_projects.clear() {
            self.report(Err(error.to_string()));
        }
        #[cfg(mac_app_store)]
        self.prune_access();
    }

    fn remember_project(&mut self, path: &std::path::Path) {
        if let Err(error) = self.recent_projects.record(path) {
            eprintln!("Could not remember the collage project: {error}");
        }
        #[cfg(mac_app_store)]
        {
            if let Err(error) = self.store.access.remember(path, false) {
                eprintln!("Could not remember project access: {error}");
            }
            self.prune_access();
        }
    }

    fn recent_projects_menu(&mut self, ui: &mut Ui) {
        use crate::chrome::{Icon, menu_item, submenu_enabled};
        let path = submenu_enabled(
            ui,
            Icon::OpenFolder,
            "Recent Projects",
            !self.recent_projects.paths().is_empty(),
            |ui| {
                ui.set_width(228.);
                let chosen = egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 102.).max(64.))
                    .show(ui, |ui| {
                        for path in self.recent_projects.available(ui.ctx()) {
                            if ui
                                .add(ActionButton::row(Glyph::Collage, &super::path_name(path)))
                                .on_hover_text(crate::work::display_name(path.as_os_str()))
                                .clicked()
                            {
                                return Some(path.to_owned());
                            }
                        }
                        None
                    })
                    .inner;
                ui.separator();
                if menu_item(ui, Icon::Trash, "Clear Recent Projects", true, "") {
                    self.clear_recent_projects();
                }
                chosen
            },
        );
        if let Some(path) = path.flatten() {
            egui::Popup::close_all(ui.ctx());
            #[cfg(mac_app_store)]
            self.store.access.restore(&path);
            self.open_project(ui.ctx(), path);
        }
    }

    pub(super) fn collage_from_picks(&mut self, ctx: &egui::Context) {
        if self.image_dialog_open() || self.slideshow.is_some() {
            return;
        }
        let mut paths = self.picked_files();
        if paths.len() > DEFAULT_COUNT {
            self.choose_collage_picks();
            return;
        }
        if paths.is_empty()
            && let Some(selected) = self.browse.scope.selection.as_ref()
        {
            paths = selected.as_ref().clone();
        }
        self.collage_from(ctx, paths);
    }

    pub(super) fn collage_from(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.start_collage(ctx, paths, false);
    }

    fn start_collage(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, wall: bool) {
        let mut editor = Editor::new(ctx, paths);
        editor.browser.open = self.browser && !self.entries.is_empty();
        editor.browser.focus = self.current_index();
        if wall {
            editor.plan.set_wall(true);
            editor.baseline = editor.plan.clone();
        }
        self.collage = Some(editor);
    }

    pub(super) fn open_project(&mut self, ctx: &egui::Context, path: PathBuf) {
        // Existing collages and portable Adjust Image projects share the suffix.
        #[cfg(mac_app_store)]
        self.store.access.restore(&path);
        if self.collage.is_none() && crate::crop::editable::is_edit_project(&path) {
            self.open_edit_project(ctx, path);
            return;
        }
        let editor = self.collage.get_or_insert_with(|| Editor::new(ctx, vec![]));
        if editor.changed() {
            editor.open_after_close = Some(path);
            self.preview_exit = Some(PreviewExit::Confirm { quit: false });
        } else {
            editor.load_project(ctx, path);
        }
    }

    pub(super) fn continue_project_open(&mut self, ctx: &egui::Context) -> bool {
        if let Some(editor) = &mut self.collage
            && let Some(path) = editor.open_after_close.take()
        {
            editor.load_project(ctx, path);
            return true;
        }
        false
    }

    pub(super) fn show_collage(&mut self, ctx: &egui::Context) {
        let confirming = self.confirming_preview();
        let Some(mut editor) = self.collage.take() else {
            return;
        };
        if self.preview_exit.is_none() {
            editor.open_after_close = None;
        }
        let mut action =
            editor.show_with_browser(ctx, self.picker.is_some(), confirming, Some(self));
        if editor.resolve_failed_recovery(ctx) {
            self.extras.draft = recovery::latest();
            self.preview_exit = None;
            return;
        }
        if self.browse.private {
            editor.journal.clear();
        } else if !editor.saving() {
            editor.autosave(ctx);
        }
        let completed = editor.completed_project.take();
        self.collage = Some(editor);
        if let Some(path) = completed
            && !self.browse.private
        {
            self.remember_project(&path);
        }
        let Some(editor) = self.collage.as_ref() else {
            return;
        };
        if let Some(PreviewExit::Exporting { quit }) = self.preview_exit {
            if self.picker.is_none() && !editor.saving() {
                self.preview_exit = None;
                if !editor.changed() && matches!(editor.message, Some(Ok(_))) {
                    self.finish_preview_exit(ctx, quit);
                }
            }
            return;
        }
        if confirming || matches!(action, Action::Close) {
            let changed = editor.changed();
            let can_save = editor.project_ready();
            let name = editor.plan.mode_name();
            if !self.confirm_preview_exit(ctx, name, changed, can_save) {
                return;
            }
            action = Action::Project;
        }
        match action {
            Action::Add(frame) => self.pick(PickKind::CollagePhotos(frame)),
            Action::BrowseFolder => self.pick(PickKind::CollageFolder),
            Action::Replace => self.pick(PickKind::CollageReplace),
            Action::ReplaceAll => self.pick(PickKind::ReplaceAll),
            Action::DuplicateDesign => self.pick(PickKind::DesignPhotos),
            Action::Open => self.pick(PickKind::CollageOpen),
            Action::Save | Action::Project | Action::Update => {
                let Some(editor) = &mut self.collage else {
                    return;
                };
                let doc = editor.document.as_ref();
                if matches!(action, Action::Update)
                    && let Some(d) = doc
                {
                    editor.save_project(ctx, d.path.clone());
                    return;
                }
                let (kind, title, format, extensions, name) = if !matches!(action, Action::Save) {
                    let name = doc
                        .and_then(|d| d.path.file_name()?.to_str())
                        .unwrap_or("Collage.seyir");
                    (
                        PickKind::CollageProject,
                        SAVE_PROJECT,
                        "Seyir",
                        &["seyir"][..],
                        name,
                    )
                } else if editor.jpeg {
                    (
                        PickKind::CollageSave,
                        "Save image as",
                        "JPEG",
                        &["jpg", "jpeg"][..],
                        "Collage.jpg",
                    )
                } else {
                    (
                        PickKind::CollageSave,
                        "Save image as",
                        "PNG",
                        &["png"][..],
                        "Collage.png",
                    )
                };
                let mut dialog = rfd::AsyncFileDialog::new()
                    .set_title(crate::i18n::native(title))
                    .set_file_name(name)
                    .add_filter(format, extensions);
                let source = doc.map(|d| d.path.as_path()).or_else(|| {
                    editor
                        .plan
                        .photos
                        .iter()
                        .find(|p| {
                            editor
                                .sources
                                .as_ref()
                                .is_none_or(|dir| !p.path.starts_with(dir.path()))
                        })
                        .map(|p| crate::archive::source(&p.path))
                        .or_else(|| self.file.as_deref().map(crate::archive::source))
                });
                if let Some(parent) = source.and_then(|p| p.parent()) {
                    dialog = dialog.set_directory(parent);
                }
                let file = Box::pin(async move {
                    dialog
                        .save_file()
                        .await
                        .map(|file| vec![file.path().to_owned()])
                });
                self.picker = Some(Picker { kind, file });
            }
            Action::None | Action::Close => {}
        }
    }
}

#[cfg(test)]
#[path = "collage_tests.rs"]
mod tests;
