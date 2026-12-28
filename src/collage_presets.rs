//! Personal designs contain only layout and framing. No paths, captions,
//! watermarks, thumbnails or photo data belong in the local template library.
use super::*;
use background::Background;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Framing {
    focus: Vec2,
    zoom: f32,
    style: finish::FrameStyle,
}

impl Framing {
    pub(super) fn valid(self) -> bool {
        self.style.valid()
            && (1.0..=4.0).contains(&self.zoom)
            && (0.0..=1.0).contains(&self.focus.x)
            && (0.0..=1.0).contains(&self.focus.y)
    }
    pub(super) fn apply(self, photo: &mut Photo) {
        photo.focus = self.focus;
        photo.zoom = self.zoom;
        photo.style = self.style;
    }
}

impl From<&Photo> for Framing {
    fn from(photo: &Photo) -> Self {
        Self {
            focus: photo.focus,
            zoom: photo.zoom,
            style: photo.style,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedDesign {
    name: String,
    template: Template,
    design: Option<design::Design>,
    wall: bool,
    ratio: (u32, u32),
    canvas: Option<[u32; 2]>,
    long_edge: u32,
    theme: Theme,
    background: [u8; 3],
    backdrop: Background,
    spacing: u32,
    margin: u32,
    corners: u32,
    frames: Vec<Framing>,
}

impl SavedDesign {
    pub(super) fn capture(plan: &Plan, name: &str) -> Self {
        let custom = plan.template == Template::Custom;
        let n = if custom {
            plan.custom_count()
        } else {
            plan.frame_count()
        };
        let frames = (0..n)
            .map(|i| {
                plan.photo_index(i)
                    .map(|idx| Framing::from(&plan.photos[idx]))
                    .or_else(|| plan.vacant.get(&i).copied())
                    .unwrap_or_else(|| Framing::from(&Photo::new(PathBuf::new())))
            })
            .collect();
        Self {
            name: name.trim().to_owned(),
            template: plan.template,
            design: custom.then(|| plan.design()),
            wall: plan.wall,
            ratio: plan.ratio,
            canvas: plan.canvas,
            long_edge: plan.long_edge,
            theme: plan.theme,
            background: plan.background,
            backdrop: plan.backdrop,
            spacing: plan.spacing,
            margin: plan.margin,
            corners: plan.corners,
            frames,
        }
    }

    pub(super) fn valid(&self) -> bool {
        let count = self.frames.len();
        if self.name.trim().is_empty()
            || self.name.chars().count() > 40
            || !(2..=if self.wall { WALL_LIMIT } else { LIMIT }).contains(&count)
        {
            return false;
        }
        let mut plan = Plan::default();
        plan.photos.push(Photo::new(PathBuf::new()));
        self.apply(&mut plan)
            && project::valid(&plan)
            && (self.template != Template::Custom || plan.custom_count() == count)
    }

    pub(super) fn apply(&self, plan: &mut Plan) -> bool {
        // A smaller set can fill the remaining frames by drag and drop.
        // Never drop or replace an existing photo to fit a template.
        if plan.photos.len() > self.frames.len() {
            return false;
        }
        plan.template = self.template;
        plan.design.clone_from(&self.design);
        plan.wall = self.wall;
        plan.ratio = self.ratio;
        plan.canvas = self.canvas;
        plan.long_edge = self.long_edge;
        plan.theme = self.theme;
        plan.background = self.background;
        plan.backdrop = self.backdrop;
        plan.spacing = self.spacing;
        plan.margin = self.margin;
        plan.corners = self.corners;
        if plan.photos.is_empty() || plan.frame_count() != self.frames.len() {
            plan.empty_frames = (plan.photos.len()..self.frames.len()).collect();
        }
        plan.vacant.clear();
        for (i, &frame) in self.frames.iter().enumerate() {
            if let Some(idx) = plan.photo_index(i) {
                frame.apply(&mut plan.photos[idx]);
            } else {
                plan.vacant.insert(i, frame);
            }
        }
        true
    }
}

impl Editor {
    pub(super) fn personal_designs(&mut self, ui: &mut Ui) {
        ui.collapsing(tr("Saved designs"), |ui| {
            let list = &mut self.extras.library.designs;
            let mut remove = None;
            for (i, item) in list.iter().enumerate() {
                let n = item.frames.len();
                let label = format!("{} · {n}", item.name);
                let hint = format!("{} · {} {n}", tr(item.template.label()), tr("Frames"));
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let can_use = self.plan.photos.len() <= n;
                        let width =
                            (ui.available_width() - ui.spacing().item_spacing.x - 36.).max(36.);
                        let select = ui
                            .add_enabled_ui(can_use, |ui| {
                                ui.add_sized(vec2(width, 30.), egui::Button::new(label).truncate())
                            })
                            .inner;
                        if select
                            .on_hover_text(hint)
                            .on_disabled_hover_text(tr("Too many photos for this design."))
                            .clicked()
                            && item.apply(&mut self.plan)
                        {
                            self.reframing = false;
                            self.gallery = false;
                            self.strip_view = None;
                            self.designer.editing = false;
                            self.extras.dimensions = None;
                            self.message = None;
                            ui.ctx().request_repaint();
                        }
                        if ui
                            .add(ActionButton::new(Glyph::Trash, "Remove").compact(true))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    })
                });
            }
            let name = &mut self.extras.design_name;
            ui.add(
                egui::TextEdit::singleline(name)
                    .char_limit(40)
                    .desired_width(ui.available_width())
                    .hint_text(tr("Name")),
            );
            let unique = !list.iter().any(|d| d.name == name.trim());
            let save = ui.add_enabled(
                unique
                    && !name.trim().is_empty()
                    && self.plan.frame_count() >= 2
                    && (self.plan.template != Template::Custom
                        || self.plan.photos.len() <= self.plan.custom_count()),
                ActionButton::row(Glyph::Save, tr("Save design")),
            );
            if !unique {
                ui.weak(tr("Choose a different name."));
            }
            if save.clicked() {
                list.insert(0, SavedDesign::capture(&self.plan, name));
                name.clear();
                self.save_library();
            } else if let Some(index) = remove {
                list.remove(index);
                self.save_library();
            }
        });
    }
}
