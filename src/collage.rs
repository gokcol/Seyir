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

#[path = "collage_gallery.rs"]
mod gallery;
#[path = "collage_photos.rs"]
mod photos;
#[path = "collage_project.rs"]
mod project;
#[path = "collage_render.rs"]
mod render;
use render::{Template, Theme};

pub(super) const LIMIT: usize = 9;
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
const OUTPUT_EDGES: [u32; 3] = [1200, 2400, 3600];
pub(super) const OPEN_PROJECT: &str = "Open Collage Project…";
pub(super) const SAVE_PROJECT: &str = "Save Collage Project…";
pub(super) const CREATE: &str = "Create Collage…";
pub(super) const CHOOSE: &str = "Choose 2–9 photos";

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Photo {
    #[serde(serialize_with = "project::photo_name")]
    path: PathBuf,
    focus: Vec2,
    zoom: f32,
}
impl Photo {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            focus: Vec2::splat(0.5),
            zoom: 1.,
        }
    }
}

// Names refer to the built-in palette, never borrowed project data.
type FilterName = &'static str;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Plan {
    photos: Vec<Photo>,
    template: Template,
    theme: Theme,
    background: [u8; 3],
    spacing: u32,
    margin: u32,
    corners: u32,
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
            photos: vec![],
            template: Template::Grid,
            theme,
            background: theme.palette().0,
            spacing: theme.palette().2,
            margin: theme.palette().2,
            corners: 0,
            ratio: (1, 1),
            long_edge: 2400,
            filter: None,
            strength: 100,
            title: String::new(),
        }
    }
}
impl Plan {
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
        (self.background, _, self.spacing) = theme.palette();
        self.margin = self.spacing;
    }
    fn add(&mut self, paths: Vec<PathBuf>) -> bool {
        for path in paths {
            if self.photos.iter().any(|p| p.path == path) {
                continue;
            }
            if self.photos.len() == LIMIT {
                return false;
            }
            self.photos.push(Photo::new(path));
        }
        true
    }
}

#[derive(PartialEq, Clone)]
struct Request {
    paths: Vec<PathBuf>,
    look: Adjustments,
    caption: Option<(String, Theme, [u8; 3])>,
}
impl From<&Plan> for Request {
    fn from(plan: &Plan) -> Self {
        let mut paths: Vec<_> = plan.photos.iter().map(|p| p.path.clone()).collect();
        // Reordering and reframing are texture-only operations.
        paths.sort();
        Self {
            paths,
            look: plan.look(),
            caption: (!plan.title.trim().is_empty())
                .then(|| (plan.title.clone(), plan.theme, plan.title_color())),
        }
    }
}

struct Preview {
    request: Request,
    photos: HashMap<PathBuf, TextureHandle>,
    caption: Option<TextureHandle>,
    error: Option<String>,
    complete: bool,
}

// The worker retains only reduced originals and one active set of textures.
fn previews(ctx: &egui::Context) -> (Latest<Request>, mpsc::Receiver<Preview>) {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    let mut originals = HashMap::new();
    let mut photos = HashMap::new();
    let mut last = None::<Request>;
    let mut caption = None;
    let worker = Latest::start(move |request: Request| {
        originals.retain(|path, _| request.paths.contains(path));
        photos.retain(|path, _| request.paths.contains(path));
        let changing_filter = last.as_ref().is_some_and(|old| old.look != request.look);
        if changing_filter {
            photos.clear();
        }
        let mut error = None;
        for path in &request.paths {
            if photos.contains_key(path) {
                continue;
            }
            let result = originals
                .entry(path.clone())
                .or_insert_with(|| decode::thumbnail(path, 896));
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
                    if !changing_filter && photos.len() < request.paths.len() {
                        if tx
                            .send(Preview {
                                request: request.clone(),
                                photos: photos.clone(),
                                caption: caption.clone(),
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
        if last
            .as_ref()
            .is_none_or(|old| old.caption != request.caption)
            || caption.is_none()
        {
            caption = None;
            if let Some((title, theme, color)) = &request.caption {
                match render::title_image(title, *theme, *color) {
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
        last = Some(request.clone());
        if tx
            .send(Preview {
                request,
                photos: photos.clone(),
                caption: caption.clone(),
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

enum Completed {
    Image(PathBuf),
    Saved(project::Document),
    Opened(project::Opened),
}

pub(super) struct Editor {
    plan: Plan,
    baseline: Plan,
    history: gallery::History,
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
    jpeg: bool,
    document: Option<project::Document>,
    // Kept for the lifetime of the undo stack, even after removing photos.
    sources: Option<tempfile::TempDir>,
    open_after_close: Option<PathBuf>,
    task: Option<mpsc::Receiver<Result<Completed, String>>>,
    message: Option<Result<String, String>>,
}

#[derive(Default)]
enum Action {
    #[default]
    None,
    Add,
    Replace,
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
        let all = plan.add(paths);
        Self {
            baseline: plan.clone(),
            plan,
            history: Default::default(),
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
            jpeg: false,
            document: None,
            sources: None,
            open_after_close: None,
            task: None,
            message: (!all).then(|| Err(tr("Only the first 9 photos were added.").into())),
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
                Ok(Completed::Opened(opened)) => {
                    self.plan = opened.plan;
                    self.baseline = self.plan.clone();
                    self.jpeg = opened.document.jpeg;
                    self.document = Some(opened.document);
                    self.history = Default::default();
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
                    self.baseline = self.plan.clone();
                    let path = document.path.clone();
                    self.document = Some(document);
                    path
                }
                Err(e) => {
                    self.message = Some(Err(tr(&e).to_owned()));
                    return;
                }
            };
            self.message = Some(Ok(format!(
                "{} · {}",
                tr("Saved"),
                super::path_name(&saved)
            )));
        }
    }
    pub(super) fn saving(&self) -> bool {
        self.task.is_some()
    }

    fn busy(&self) -> bool {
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
        self.plan.photos.len() >= 2 && self.project_ready()
    }

    fn project_ready(&self) -> bool {
        !self.plan.photos.is_empty()
            && !self.busy()
            && self.preview.as_ref().is_some_and(|p| p.error.is_none())
    }

    pub(super) fn add(&mut self, paths: Vec<PathBuf>) {
        let previous = self.plan.clone();
        self.message =
            (!self.plan.add(paths)).then(|| Err(tr("Only the first 9 photos were added.").into()));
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
        self.start(ctx, move || project::open(path).map(Completed::Opened));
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

    fn paint(&self, ui: &Ui, template: Template, bounds: Rect) -> Vec<Rect> {
        let scene = self.plan.scene(template);
        let size = self.plan.size();
        let scale = (bounds.size() / size).min_elem();
        let paper = Rect::from_center_size(bounds.center(), size * scale);
        let map =
            |r: Rect| Rect::from_min_size(paper.min + r.min.to_vec2() * scale, r.size() * scale);
        let fill = |rect, color: [u8; 3]| {
            ui.painter()
                .rect_filled(rect, 0, Color32::from_rgb(color[0], color[1], color[2]));
        };
        fill(paper, self.plan.background);
        for (r, color) in scene.mats {
            fill(map(r), color);
        }
        let slots: Vec<_> = scene.slots.into_iter().map(map).collect();
        for (i, &rect) in slots.iter().enumerate() {
            let corners = self.rounding(template, rect);
            if let Some(texture) = self.texture(i) {
                let uv = self.plan.photos[i].uv(texture.size_vec2(), rect.size());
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
                    let icon = if i >= self.plan.photos.len() {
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
        slots
    }

    fn canvas(&mut self, ui: &mut Ui, bounds: Rect, action: &mut Action) {
        let accent = ui.visuals().selection.stroke.color;
        let slots = self.paint(ui, self.plan.template, bounds.shrink(8.));
        let pos = ui.input(|i| i.pointer.interact_pos());
        let target = pos.and_then(|p| slots.iter().position(|r| r.contains(p)));
        for (i, rect) in slots.iter().copied().enumerate() {
            let response = ui.interact(
                rect,
                ui.id().with(("collage-photo", i)),
                Sense::click_and_drag(),
            );
            if i >= self.plan.photos.len() {
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *action = Action::Add
                }
                continue;
            }
            if response.clicked() {
                self.photo_click(i, &response);
            }
            if response.drag_started() {
                let pan = self.selected == i && self.reframing;
                self.select_one(i);
                self.reframing = pan;
                self.dragged = Some(i);
            }
            if response.dragged()
                && self.reframing
                && let Some(tex) = self.texture(i)
            {
                let size = tex.size_vec2();
                self.plan.photos[i].pan(size, rect.size(), response.drag_delta());
            }
            if response.drag_stopped() {
                if !self.reframing
                    && let Some(j) = target
                    && j < self.plan.photos.len()
                {
                    self.plan.photos.swap(i, j);
                    self.selected = j;
                }
                self.dragged = None;
            }
            let over = target == Some(i) && self.dragged.is_some();
            if over || response.hovered() || self.marked(i) {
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
            response
                .on_hover_cursor(if self.reframing && self.selected == i {
                    egui::CursorIcon::Move
                } else {
                    egui::CursorIcon::Grab
                })
                .on_hover_text(super::path_name(&self.plan.photos[i].path));
        }
        if !self.reframing
            && let (Some(i), Some(pos)) = (self.dragged, pos)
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
            ui.separator();
        }
        ui.horizontal(|ui| {
            ui.strong(tr("Aspect ratio"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (w, h) = self.plan.ratio;
                egui::ComboBox::from_id_salt("collage-ratio")
                    .width(74.)
                    .selected_text(format!("{w}:{h}"))
                    .show_ui(ui, |ui| {
                        for (w, h) in RATIOS {
                            ui.selectable_value(&mut self.plan.ratio, (w, h), format!("{w}:{h}"));
                        }
                    });
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(tr("Theme"));
            ui.weak(tr(self.plan.theme.label()));
        });
        for row in Theme::ALL.as_chunks::<4>().0 {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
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
        ui.horizontal(|ui| {
            let color = ui.color_edit_button_srgb(&mut self.plan.background);
            ui.painter().rect_stroke(
                color.rect,
                3,
                ui.visuals().window_stroke,
                StrokeKind::Inside,
            );
            ui.label(tr("Background"));
        });
        for (label, value, max) in [
            ("Spacing", &mut self.plan.spacing, 42),
            ("Margin", &mut self.plan.margin, 80),
            ("Corners", &mut self.plan.corners, 50),
        ] {
            if label == "Corners" && self.plan.template == Template::Circles {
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
                if slider.has_focus() {
                    self.focused_slider = Some(slider.id);
                }
            });
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.plan.title)
                .hint_text(tr("Title"))
                .char_limit(48)
                .desired_width(f32::INFINITY),
        );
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
            if slider.has_focus() {
                self.focused_slider = Some(slider.id);
            }
        }
    }

    fn show(&mut self, ctx: &egui::Context, picker: bool, confirming: bool) -> Action {
        self.sync();
        let size = (ctx.content_rect().size() - Vec2::splat(54.)).min(vec2(990., 690.));
        let controls = if size.x < 735. { 208. } else { 235. };
        let height = size.y - 98.;
        let mut action = Action::None;
        let locked = picker || self.task.is_some() || confirming;
        let before = self.plan.clone();
        let mut replay = false;
        let keyboard =
            !locked && !egui::Popup::is_any_open(ctx) && !super::native_menu::text_focused(ctx);
        if keyboard {
            self.photo_keys(ctx);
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
            if self.gallery {
                self.gallery = false;
            } else if self.reframing {
                self.reframing = false;
            } else if self.multiple() {
                self.select_one(self.selected);
            } else {
                action = Action::Close;
            }
        }
        egui::Modal::new("create-collage".into())
            .frame(theme::floating(ctx).corner_radius(16).inner_margin(14))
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
                    let heading = ui.heading(tr("Collage"));
                    if let Some(doc) = &self.document {
                        heading.on_hover_text(doc.path.display().to_string());
                        if self.changed() {
                            ui.colored_label(ui.visuals().selection.stroke.color, "●")
                                .on_hover_text(tr("Unsaved changes"));
                        }
                    }
                    ui.weak(format!("{} / {LIMIT}", self.plan.photos.len()));
                    ui.separator();
                    replay = self.history_controls(ui, locked);
                    if self.busy() {
                        ui.spinner();
                    }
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
                        let add = ActionButton::new(Glyph::Image, "Add photos…");
                        let width = ui.available_width() - 16.;
                        let save = save.compact(width < save.width(ui) + 64.);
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
                            .add_enabled(self.plan.photos.len() < LIMIT, add)
                            .clicked()
                        {
                            action = Action::Add;
                        }
                    });
                });
                ui.separator();
                let (area, _) = ui.allocate_exact_size(vec2(size.x, height), Sense::hover());
                let mut left = area;
                left.max.x -= controls + 16.;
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
                let rail = Rect::from_min_size(
                    area.right_top() - vec2(controls, 0.),
                    vec2(controls, height),
                );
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
                ui.separator();
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 340.).max(100.);
                    let error = self
                        .preview
                        .as_ref()
                        .and_then(|p| p.error.as_deref())
                        .or_else(|| self.message.as_ref()?.as_ref().err().map(String::as_str));
                    let hint = if self.plan.photos.len() < 2 {
                        CHOOSE
                    } else if self.gallery {
                        "Choose a template"
                    } else if self.reframing {
                        "Drag to reposition."
                    } else {
                        "Drag to swap. Double-click to reframe."
                    };
                    let label = if let Some(e) = error {
                        egui::RichText::new(e).color(ui.visuals().error_fg_color)
                    } else if let Some(Ok(message)) = &self.message {
                        egui::RichText::new(message)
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
                            .selected_text(dimensions(self.plan.long_edge))
                            .show_ui(ui, |ui| {
                                for edge in OUTPUT_EDGES {
                                    ui.selectable_value(
                                        &mut self.plan.long_edge,
                                        edge,
                                        dimensions(edge),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(tr("Output size"));
                    });
                });
            });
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
    pub(super) fn open_collage(&mut self, ctx: &egui::Context) {
        if self.image_dialog_open() || self.slideshow.is_some() {
            return;
        }
        let mut paths = self.picked_files();
        if paths.is_empty()
            && let Some(selected) = self.browse.scope.selection.as_ref()
        {
            paths = selected.as_ref().clone();
        }
        self.collage_from(ctx, paths);
    }

    pub(super) fn collage_from(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let choose = paths.is_empty();
        self.collage = Some(Editor::new(ctx, paths));
        if choose {
            self.pick(PickKind::CollagePhotos);
        }
    }

    pub(super) fn open_input(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.stop_slideshow(ctx);
        if let [path] = paths.as_slice()
            && project::is_project(path)
            && !path.is_dir()
        {
            self.open_project(ctx, path.clone());
        } else {
            self.open_paths(paths);
        }
    }

    pub(super) fn open_project(&mut self, ctx: &egui::Context, path: PathBuf) {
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
        let Some(editor) = self.collage.as_mut() else {
            return;
        };
        if self.preview_exit.is_none() {
            editor.open_after_close = None;
        }
        let mut action = editor.show(ctx, self.picker.is_some(), confirming);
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
            if !self.confirm_preview_exit(ctx, "Collage", changed, can_save) {
                return;
            }
            action = Action::Project;
        }
        match action {
            Action::Add => self.pick(PickKind::CollagePhotos),
            Action::Replace => self.pick(PickKind::CollageReplace),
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
                        .first()
                        .map(|p| crate::archive::source(&p.path))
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
