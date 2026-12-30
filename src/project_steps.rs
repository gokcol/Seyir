//! Portable, ordered edits are independent of the bounded undo stack. Keep
//! one immutable source, normalised geometry and shared inserted bitmaps.
use super::{
    Arc, CropSelection, CropSession, Decoded, EditHistory, Loaded, Operation, Recipe, Reply,
    Viewer, canvas, egui, post, replay,
};
use crate::{
    crop::editable::{self, Snapshot, Step},
    i18n::tr,
    viewer::{
        load_texture,
        region_effect::{Mode, RegionEffect},
    },
};

#[derive(Clone)]
pub(in crate::viewer) struct Chain {
    pub source: Arc<Decoded>,
    pub steps: Arc<Vec<Step>>,
}
pub(in crate::viewer) struct Revision {
    chain: Chain,
    index: usize,
}
impl Revision {
    pub(in crate::viewer) fn replace(mut self, steps: Vec<Step>) -> Chain {
        Arc::make_mut(&mut self.chain.steps).splice(self.index..=self.index, steps);
        self.chain
    }
}

pub(super) fn adjustment(selection: &CropSelection) -> Step {
    Step::Adjust(Arc::new(Snapshot::capture(selection, true)))
}

pub(in crate::viewer) struct Rendered {
    pub chain: Chain,
    pub image: Arc<Decoded>,
    pub editor: Option<Box<CropSession>>,
    pub recipe: Recipe,
    revise: Option<usize>,
}
fn session(
    ctx: &egui::Context,
    photo: Arc<Decoded>,
    selection: CropSelection,
    side: u32,
    recipe: Recipe,
) -> Box<CropSession> {
    let preview = Loaded::new(photo.clone(), side);
    let texture = load_texture(
        ctx,
        "Project step",
        preview.preview.as_ref().unwrap_or(&photo.pixels),
    );
    let mut editor = Box::new(CropSession::restored(photo, texture, selection));
    editor.base_recipe = recipe;
    editor
}
impl Chain {
    pub(super) fn insert_bytes(&self) -> usize {
        self.steps
            .iter()
            .map(|step| match step {
                Step::Adjust(s) => s.bytes(),
                _ => 0,
            })
            .sum()
    }
    pub(in crate::viewer) fn render(
        self,
        ctx: &egui::Context,
        side: u32,
        revise: Option<usize>,
    ) -> Result<Rendered, String> {
        let count = revise.unwrap_or(self.steps.len());
        if self.steps.len() > 256 || revise.is_some_and(|i| i >= self.steps.len()) {
            return Err(tr("Too many edits").into());
        }
        let mut image = self.source.clone();
        let mut recipe = Recipe::default();
        let mut editor = None;
        for (i, step) in self.steps.iter().take(count).enumerate() {
            if !step.valid() {
                return Err("Invalid editable version".into());
            }
            let pixels = match step {
                Step::Transform(op) => {
                    Arc::make_mut(&mut recipe).push(op.as_ref().clone());
                    replay(&image.pixels, std::slice::from_ref(op))?
                }
                Step::Adjust(snapshot) => {
                    let mut selection = snapshot
                        .restore(ctx, &image.pixels)
                        .map_err(|e| e.to_string())?;
                    editable::lock_project_areas(&mut selection);
                    let before = recipe.clone();
                    let angle = selection.angle();
                    recipe = EditHistory::with_angle(&recipe, angle);
                    if let Some((values, filter)) = selection.global_color() {
                        Arc::make_mut(&mut recipe)
                            .push(filter.map_or(Operation::Color(values), |look| {
                                Operation::Filter { look, values }
                            }));
                    }
                    let pixels =
                        selection.apply_areas(canvas::oriented_pixels(&image.pixels, angle)?);
                    if i + 1 == count && revise.is_none() {
                        selection.release_preview();
                        editor = Some(session(ctx, image.clone(), selection, side, before));
                    }
                    pixels
                }
            };
            image = Arc::new(Decoded {
                pixels,
                format: self.source.format.clone(),
            });
        }
        if let Some(index) = revise {
            let mut selection = match &self.steps[index] {
                Step::Adjust(snapshot) => {
                    let mut s = snapshot
                        .restore(ctx, &image.pixels)
                        .map_err(|e| e.to_string())?;
                    editable::lock_project_areas(&mut s);
                    s.reopen_adjustments();
                    s
                }
                Step::Transform(op) => match op.as_ref() {
                    Operation::Crop(bounds, mask) => mask.reopen(*bounds),
                    Operation::Color(values) | Operation::Filter { values, .. } => {
                        let mut s = CropSelection::new(0.);
                        s.set_effect(RegionEffect::new(ctx, &image.pixels, 0., Mode::Color)?);
                        s.start_full(true);
                        s.recover_color(ctx, *values);
                        s
                    }
                    Operation::Perspective(_) => CropSelection::new(0.),
                    _ => return Err("Invalid project step".into()),
                },
            };
            selection.inventory_open = Some(true);
            editor = Some(session(ctx, image.clone(), selection, side, recipe.clone()));
        }
        Ok(Rendered {
            chain: self,
            image,
            editor,
            recipe,
            revise,
        })
    }
}

impl Viewer {
    // A legacy project or restored local edit may predate the first transform.
    fn recorded(&self) -> Option<Chain> {
        if let Some(p) = &self.edit_history.project {
            return Some(p.clone());
        }
        let (picture, _) = self.picture.as_ref()?;
        if let Some((id, edit)) = &self.edit_history.editable
            && id.ptr_eq(&Arc::downgrade(picture))
        {
            return Some(Chain {
                source: edit.preview.clone(),
                steps: Arc::new(vec![adjustment(&edit.selection)]),
            });
        }
        Some(Chain {
            source: picture.clone(),
            steps: Arc::default(),
        })
    }

    pub(in crate::viewer) fn project_sequence(&self) -> Option<Chain> {
        let mut p = self.recorded()?;
        if self.canvas.angle != 0. {
            Arc::make_mut(&mut p.steps).push(Step::transform(Operation::Rotate(self.canvas.angle)))
        }
        Some(p)
    }
    pub(super) fn next_project(
        &mut self,
        area: &Option<Box<CropSession>>,
        label: &str,
        next: &Recipe,
    ) -> Option<Chain> {
        if let Some(chain) = self.edit_history.replacing.take() {
            return Some(chain);
        }
        if label == "Revert to Original" {
            return None;
        }
        if let Some(edit) = area {
            // The last live editor already owns a one-group project. Only
            // snapshot it when another step needs to follow it.
            let mut p = self.recorded()?;
            if self
                .picture
                .as_ref()
                .is_some_and(|(photo, _)| !Arc::ptr_eq(photo, &edit.preview))
            {
                if matches!(p.steps.last(), Some(Step::Adjust(_))) {
                    Arc::make_mut(&mut p.steps).pop();
                } else {
                    return None;
                }
            }
            if p.steps.is_empty() {
                return None;
            }
            Arc::make_mut(&mut p.steps).push(adjustment(&edit.selection));
            Some(p)
        } else {
            let mut p = self.recorded()?;
            Arc::make_mut(&mut p.steps).extend(
                next.iter()
                    .skip(self.edit_history.recipe.len())
                    .cloned()
                    .map(Step::transform),
            );
            Some(p)
        }
    }

    pub(super) fn render_steps(&mut self, ctx: &egui::Context, chain: Chain, index: Option<usize>) {
        self.edit_history.history_open = false;
        self.edit_history.revise = None;
        self.editing_image = true;
        let post = post(self.sender.clone(), ctx.clone());
        let id = self.image_request;
        let side = self.max_texture_side;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = chain.render(&ctx, side, index).map(Box::new);
            post(Reply::ProjectRendered(id, result));
        });
    }
    pub(in crate::viewer) fn revise_project(&mut self, ctx: &egui::Context, chain: Chain) {
        self.render_steps(ctx, chain, None)
    }
    pub(in crate::viewer) fn finish_project_render(
        &mut self,
        ctx: &egui::Context,
        result: Result<Box<Rendered>, String>,
    ) {
        let rendered = match result {
            Ok(r) => *r,
            Err(error) => {
                self.editing_image = false;
                self.preview_exit = None;
                self.report(Err(error));
                return;
            }
        };
        let Rendered {
            chain,
            image,
            editor,
            recipe,
            revise,
        } = rendered;
        if let Some(index) = revise {
            let mut session = editor.expect("prepared editor");
            let revision = Revision { chain, index };
            if let Some(Operation::Perspective(c)) = revision.chain.steps[index].operation() {
                let c = *c;
                self.revise_perspective(revision, (image, session.texture), c);
            } else {
                session.revision = Some(revision);
                self.crop = Some(*session);
            }
        } else {
            self.edit_history.replacing = Some(chain);
            self.edit_history.applying = editor;
            self.edit_history.pending = Some(("Project steps", recipe));
            self.receive_image_edit(ctx, Ok(Loaded::new(image, self.max_texture_side)), false);
        }
    }
}
